#!/bin/zsh
# Controls: each takes one check out of the source, runs the test that covers it, and restores the
# file. Every test named must FAIL with the check taken out (it passes with the check in place); a
# control that does not apply, or whose test still passes, makes this script fail (exit 1).
# Interrupted (Ctrl-C, a signal) or not, every file is restored before it exits.
# Usage: zsh controls.sh, on macOS (the download controls need its backend; the WinHTTP backend is
# exercised by the Windows run of the tests in CI). Temporary files and parallel jobs come from the
# environment (TMPDIR, CARGO_BUILD_JOBS; 2 jobs by default). The tests write only under this
# crate's target folder.
cd "${0:A:h}" || exit 1
[[ $OSTYPE == darwin* ]] || { echo "controls run on macOS"; exit 2; }
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}

# A copy left by an interrupted run of an older version of this script.
for keep in src/*.keep(N); do mv "$keep" "${keep%.keep}"; touch "${keep%.keep}"; done

typeset -a kept missed
typeset -i count=0
restore() {
  local file
  for file in $kept; do
    [[ -f $file.keep ]] && mv $file.keep $file && touch $file
  done
  kept=()
}
trap 'restore; exit 130' INT TERM HUP
trap restore EXIT

run() {
  local name=$1 file=$2 edit=$3 test=$4 out
  count+=1
  echo "=== control: $name"
  cp $file $file.keep
  kept=($file)
  perl -0pi -e "$edit" $file
  if cmp -s $file $file.keep; then
    echo "    DID NOT APPLY"
    missed+=("$name (did not apply)")
    restore
    return
  fi
  out=$(cargo test --offline -q --lib "$test" 2>&1)
  restore
  if print -r -- "$out" | grep -qE '^test result: FAILED\. [0-9]+ passed; [1-9][0-9]* failed'; then
    print -r -- "$out" | grep -E 'panicked at|^  left|^ right' | head -3 | sed 's/^/    /'
    echo "    caught"
  else
    print -r -- "$out" | grep -E '^test result|^error' | head -3 | sed 's/^/    /'
    echo "    NOT CAUGHT"
    missed+=("$name")
  fi
}

run "the hash is not checked" src/install.rs \
  's/        Some\(hash\) if hash == model\.sha256 => Check::Model,/        Some(_) => Check::Model,/' \
  tests::f1_a_wrong_hash
run "a longer response is not cut off" src/install.rs \
  's/        if end > self\.size \{\n            return self\.fail\(Failure::NotTheModel\);\n        \}\n//; s/                if head\.length\.is_some_and\(\|length\| length != self\.size\) \{/                if false {/' \
  tests::f1_a_response_longer
run "Resume does not ask a range (starts over)" src/install.rs \
  's/    if offset > model\.size \|\| \(offset > 0 && offset < model\.size && validator\.is_none\(\)\) \{/    if true {/' \
  tests::f2_interrupted_at_half
run "Resume does not say which file it continues (no If-Range)" src/macos.rs \
  's/            header\(value, "If-Range"\);\n//' \
  tests::f2_interrupted_at_half
run "a 200 after a range request is appended, not restarted" src/install.rs \
  's/                if self\.offset > 0 \{\n                    let restart/                if false {\n                    let restart/' \
  tests::f2_resume_from_the_start
run "the bar goes back on a restart" src/install.rs \
  's/        self\.shown = self\.shown\.max\(end\);/        self.shown = end;/' \
  tests::f2_resume_from_the_start
run "a partial answer is checked at its first byte only" src/install.rs \
  's/let fits = head\.range\.is_some_and\(\|r\| r\.first == self\.offset && r\.last\.checked_add\(1\) == Some\(self\.size\) && r\.total == Some\(self\.size\)\);/let fits = head.range.is_some_and(|r| r.first == self.offset);/' \
  tests::a_partial_answer_that_does_not_fit
run "a partial without a validator is resumed" src/install.rs \
  's/    if offset > model\.size \|\| \(offset > 0 && offset < model\.size && validator\.is_none\(\)\) \{/    if offset > model.size {/' \
  tests::a_partial_without_a_validator
run "Cancel is not passed to the task" src/macos.rs \
  's/        if cancelled_at\.is_none\(\) && cancel\.load\(Ordering::Acquire\) \{/        if false {/' \
  tests::cancel_keeps
run "the drop does not cancel its thread" src/lib.rs \
  's/        self\.cancel\(\);\n        self\.finish\(DROP_WAIT\);/        self.finish(DROP_WAIT);/' \
  tests::dropping_the_installer_during_a_stalled_request
run "the check does not look at Cancel" src/lib.rs \
  's/        if cancel\.is_some_and\(\|c\| c\.load\(Ordering::Acquire\)\) \{\n            return Ok\(None\);/        if false {\n            return Ok(None);/; s/while Instant::now\(\) < until && !cancel\.is_some_and\(\|c\| c\.load\(Ordering::Acquire\)\)/while Instant::now() < until/' \
  tests::dropping_the_installer_during_its_check
run "no install lock" src/install.rs \
  's/        match file\.try_lock\(\) \{\n            Ok\(\(\)\) => return Taken::Lock\(file\),/        match Ok::<(), std::fs::TryLockError>(()) {\n            Ok(()) => return Taken::Lock(file),/' \
  tests::f3_a_download_clicked
run "a second installer does not see the lock" src/install.rs \
  's/    matches!\(file\.try_lock_shared\(\), Err\(std::fs::TryLockError::WouldBlock\)\)/    let _ = file; false/' \
  tests::f3_two_installers
run "install from file shares the download's partial file" src/install.rs \
  's/    let staging_name = names\.temporary\("import"\);/    let staging_name = names.part.clone();/' \
  tests::install_from_file_has_its_own_staging_file
run "a picked pipe is opened blocking" src/install.rs \
  's/custom_flags\(&mut options, libc::O_NONBLOCK \| libc::O_CLOEXEC\);/custom_flags(\&mut options, libc::O_CLOEXEC);/' \
  tests::a_picked_pipe
run "the load check does not hash" src/lib.rs \
  's/ \|\| hex\(&Sha256::digest\(&bytes\)\) != model\.sha256//' \
  tests::f4_a_damaged
run "the opening trusts the size" src/install.rs \
  's/        Ok\(Some\(_\)\) => \{\n            shared\.publish\(State::Checking\);/        Ok(Some(entry)) if entry.len == model.size => State::Installed,\n        Ok(Some(_)) => {\n            shared.publish(State::Checking);/' \
  tests::f4_a_damaged
run "links are followed in the folder" src/dir.rs \
  's/let flags = access \| libc::O_NOFOLLOW \| libc::O_CLOEXEC \| libc::O_NONBLOCK;/let flags = access | libc::O_CLOEXEC | libc::O_NONBLOCK;/' \
  tests::a_link_at_the_partial_file
run "a link as the models folder is followed" src/dir.rs \
  's/libc::O_RDONLY \| libc::O_DIRECTORY \| libc::O_NOFOLLOW \| libc::O_CLOEXEC/libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC/' \
  tests::a_link_is_never_the_model_nor_the_folder
run "a hard link is taken as the model" src/dir.rs \
  's/if !is\(&st, libc::S_IFREG\) \|\| st\.st_nlink != 1 \|\| !mine\(&st\) \{/if !is(\&st, libc::S_IFREG) || !mine(\&st) {/' \
  tests::a_link_is_never_the_model_nor_the_folder
run "files are made readable by others" src/dir.rs \
  's/flags, 0o600 as libc::c_uint\)/flags, 0o644 as libc::c_uint)/; s/            if mode != Mode::Read \{\n                check\(unsafe \{ libc::fchmod\(fd, 0o600\) \}\)\?;\n            \}\n//' \
  tests::the_folder_and_its_files_are_private
run "the folder is left open to others" src/dir.rs \
  's/            if create && mode & 0o077 != 0 \{/            if false {/' \
  tests::the_folder_and_its_files_are_private
run "a crash's temporaries are never removed" src/install.rs \
  's/    clean_temporaries\(&dir, names\);\n//' \
  tests::temporaries_left_by_a_crash
run "a refused write leaves its partial file" src/install.rs \
  's/                if !matches!\(failure, Failure::Server \{ \.\. \}\) \{/                if false {/' \
  tests::f5_a_full_disk
run "a full disk is not told apart" src/install.rs \
  's/io::ErrorKind::StorageFull \| io::ErrorKind::QuotaExceeded => Failure::DiskFull,/io::ErrorKind::QuotaExceeded => Failure::DiskFull,/' \
  tests::f5_a_full_disk
run "a sandbox refusal is not told apart" src/install.rs \
  's/    if e\.raw_os_error\(\) == Some\(libc::EPERM\) \{/    if false {/' \
  tests::f5_a_sandbox
run "no use in place when the folder refuses" src/install.rs \
  's/    if !matches!\(failure, Failure::NoPermission \| Failure::Sandbox\) \{/    if true {/' \
  tests::f5_a_read_only
run "Download without the tick" src/lib.rs \
  's/        if !self\.terms_accepted\(\) \{\n            return Err\(Refused::TermsNotAccepted\);/        if false {\n            return Err(Refused::TermsNotAccepted);/' \
  tests::f6_no_request
run "terms are not per model" src/install.rs \
  's/    text\.trim\(\) == model\.sha256/    !text.is_empty()/' \
  tests::f6_no_request
run "redirects followed anywhere" src/macos.rs \
  's/        \} else if address\.as_deref\(\)\.and_then\(check_address\)\.is_none\(\) \{/        } else if address.is_none() {/' \
  tests::redirects_are_followed
run "redirects without a count" src/macos.rs \
  's/if ctx\.redirects\.fetch_add\(1, Ordering::AcqRel\) \+ 1 > MAX_REDIRECTS \{/if false {/' \
  tests::a_relative_redirect
run "a relative location resolves to the root" src/fetch.rs \
  's/    let folder = &path\[\.\.path\.rfind\(.\/.\)\.map_or\(0, \|at\| at \+ 1\)\];/    let folder = "\/";/' \
  tests::redirect_locations_resolve
run "plain http allowed" src/fetch.rs \
  's/    if !secure && !\(cfg!\(test\) && host == "127\.0\.0\.1"\) \{/    if false {/' \
  tests::a_plain_http_address
run "the system's default agent string" src/macos.rs \
  's/    header\(USER_AGENT, "User-Agent"\);\n//' \
  tests::a_good_download
run "the state's word drops high bits of the byte count" src/lib.rs \
  's/const PAYLOAD: u64 = \(1 << 56\) - 1;/const PAYLOAD: u64 = (1 << 24) - 1;/' \
  tests::every_state_survives
run "a model too large for the progress word is accepted" src/lib.rs \
  's/let size_ok = self\.size > 0 && self\.size <= PAYLOAD;/let size_ok = true;/' \
  tests::the_stem_models_are_named
run "one lock for every model" src/install.rs \
  's/            lock: format!\("\.\{stem\}\.lock"\),/            lock: ".install.lock".into(),/' \
  tests::two_models_install
run "an installed model is not taken into use" src/install.rs \
  's/        let _ = note_in_use\(model, path\);//' \
  tests::two_models_install
run "a model that is gone stays in use" src/lib.rs \
  's/\.find\(there\)\.or_else/.next().or_else/' \
  tests::two_models_install
run "an install starts though the pin failed" src/lib.rs \
  's/        if !pinned \{/        if false {/' \
  tests::an_install_never_starts_unless
run "a picked partial file is deleted after its import" src/install.rs \
  's/if dir\.same\(&input, &names\.part\)\.is_ok_and\(\|same\| !same\) \{/if true {/' \
  tests::a_whole_partial_download_picked
run "a whole answer to a Resume changes .part before the validator goes" src/install.rs \
  's/let restart = \(self\.dir\.remove\(self\.validator\)\)\n\s*\.and_then\(\|\(\)\| self\.dir\.sync\(\)\)\n\s*\.and_then\(\|\(\)\| self\.part\.set_len\(0\)\)/let restart = (self.part.set_len(0))/' \
  tests::f2_resume_from_the_start
run "a rename by a name that changed since the check" src/dir.rs \
  's/            if !self\.same\(file, from\)\? \{/            if false {/' \
  tests::a_name_replaced_before_the_rename
run "an existing file opened to be written keeps its mode" src/dir.rs \
  's/            if mode != Mode::Read \{\n                check\(unsafe \{ libc::fchmod\(fd, 0o600\) \}\)\?;\n            \}\n//' \
  tests::the_folder_and_its_files_are_private
run "a query-only redirect resolved against the folder" src/fetch.rs \
  's/    if location\.starts_with\(\x27\?\x27\) \{/    if false {/' \
  tests::redirect_locations

git -C ../.. status --short -- crates/model-install/src
if (( ${#missed} )); then
  echo "controls not caught: ${#missed} of $count"
  printf '  %s\n' $missed
  exit 1
fi
echo "all $count controls caught"
