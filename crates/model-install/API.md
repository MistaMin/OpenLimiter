# model-install: what the stems page uses

A crate of its own (`crates/model-install`, no SDK dependency). It fetches, checks and installs the
stem model; the page shows its state and calls it on the user's clicks. Every check and install
runs on a thread of its own and `state()` is read without waiting; two calls touch the disk on the
caller's thread: `accept_terms` (see its row) and dropping the `Installer` (at most 100 ms).

## The model and where it lives

- `STEM_MODEL: Model`: 157,214,601 bytes, SHA-256 `bb44d308…8de4`. On disk it is
  `stem-model-bb44d308.onnx` (`Model::file_name`), in the models folder. The model's origin and
  licence are named in the terms the page shows, not in a file name or the address.
- `models_dir() -> Option<PathBuf>`: the models folder for this user, shared by every format, instance
  and host:
  - macOS: `~/Library/Application Support/OpenGrid/OpenLimiter/models`
  - Windows: `%LOCALAPPDATA%\OpenGrid\OpenLimiter\models`
  - Linux: `$XDG_DATA_HOME` (or `~/.local/share`) `/OpenGrid/OpenLimiter/models`
- `MODEL_ADDRESS`: the download address, in one place: a neutral file name on OpenGrid's server
  (`…/stem-model-bb44d308.onnx`). It is a placeholder until the owner names the server.
- `address_host(address)`: the host, for "Could not reach <host>".
- **Test and developer settings, never for users:** `OPENLIMITER_MODEL_DIR` (an absolute path)
  replaces the models folder, and `OPENLIMITER_MODEL_URL` replaces the address. The address must be
  `https`; plain `http` is accepted only to 127.0.0.1, and only in this crate's own test build.

## Loading (the stem worker, before every load)

- `load_installed(&STEM_MODEL) -> Result<Vec<u8>, LoadError>`: reads the installed model once, checks
  its size and SHA-256 (about 0.3 s) and returns those very bytes. Give them to the loader as they are
  (`tract_onnx::onnx().model_for_read(&mut &bytes[..])`): what was checked is what is loaded, and
  nothing can change the file in between. The file is opened in the models folder without following
  a link, and it must be a plain file with one name, owned by the user. `LoadError::Damaged` means
  show "The stem model file is damaged" [Install again]; `NotInstalled` means the first-run screen.
  Never on the audio thread.
- `load_file(&model, &path)`: the same for the `InPlace` file below (`Installer::model_path()`).
- `OPENLIMITER_STEM_MODEL` keeps winning in the stems loader, as today: with it set, no first-run
  screen.

## The installer

`Installer::new(STEM_MODEL)` makes one; one per page is right.

- It sends nothing and writes nothing.
- Its first state is found on its own thread; until then it is `Checking`. That check opens the
  folder, checks an installed model by size and SHA-256 (not by its size alone), finds a partial
  download, reads the terms, removes temporaries left by a crash, and, if another OpenLimiter is
  installing, follows that install (local files only) and reports `OtherInstalling`.
- From the first installer on, the plug-in's binary stays loaded until the host quits (see "Closing
  and unloading").

| Call | When the page calls it | What it does |
|---|---|---|
| `state() -> State` | every frame or timer tick while the page shows | atomics only, never waits |
| `terms_accepted() -> bool` | building the page | no file access: the opening check read the terms |
| `accept_terms() -> Result<(), Failure>` | the user ticks "I accept these terms", **off the UI thread** | writes `stem-model-bb44d308.terms` (a few bytes) beside the model on the caller's thread: creates, writes and syncs a temporary, renames it over (Windows: tried again up to 20 times 5 ms apart while another tick renames, then flushed) and syncs the folder. Usually a few ms on a local disk; a slow or stalled disk (a network folder, a disk waking) holds the caller as long. Call it from a thread of the page's own, not the UI thread |
| `download() -> Result<(), Refused>` | click on Download, Resume, Try again or Install again | starts the install thread; the only call that sends a request |
| `install_from_file(&path) -> Result<(), Refused>` | the path from `take_file_dialog` | checks and copies on the install thread |
| `cancel()` | click on Cancel | returns at once; the state follows at once while bytes come or a file is checked, else when the system call in progress returns (see "Closing the editor"); a download keeps its partial file for Resume |
| `model_path() -> Option<PathBuf>` | after `Installed` or `InPlace` | the file, for the texts and for `load_file` |
| `address() / folder()` | the texts | the address in full (copyable) and the models folder |

`Refused` means nothing started:
- `TermsNotAccepted`: Download without the tick. Keep Download dimmed until it is ticked.
- `NoBackend`: Linux. Show only "Install from file…".
- `Busy`: the opening check, an install or a watch is running in this installer.
- `NoFolder`, `BadAddress`, `BadModel`: a build or environment fault; show the generic failure.

Install from file needs no tick. The terms are about the download; the button is always there.

## States and what the page shows

| `State` | Text (from the design, section a) | Buttons |
|---|---|---|
| `NoModel` | the first-run text, 157 MB, the address, the terms | tick, Download, Install from file… |
| `Downloading { done, total }` | "Downloading the stem model: 34 of 157 MB", bar (never goes back) | Cancel |
| `OtherInstalling { done, total }` | "Another OpenLimiter is downloading the model", bar | (none) |
| `Checking` | "Checking the file…" | Cancel during Install from file, else none |
| `Installed` | "Stem model installed", then the place question | (none) |
| `InPlace` | "The models folder cannot be written; the picked file is used where it is, for this session" | Install from file… |
| `Failed(NoNetwork)` | "Could not reach <host>. Check the connection, or download the file in a browser and use Install from file." | Try again, Install from file… |
| `Failed(Server { status })` | "The server did not give the model (error <status>)." | Try again |
| `Failed(Insecure)` | "The server sent the download elsewhere, to an address that is not secure; it was not followed." | Try again |
| `Failed(Redirects)` | "The server sent the download elsewhere too many times; it was not followed." | Try again |
| `Failed(NotTheModel)` after a download | "The downloaded file is not the expected model (damaged or replaced); it was removed." (The removal is tried; a file it could not remove is checked again by the next download, never trusted.) | Try again |
| `Failed(NotTheModel)` after Install from file | "The picked file is not the expected model. Nothing was installed; the file was left where it was." | Install from file… |
| `Failed(DiskFull)` | "Not enough room: the model needs 157 MB in <folder>." | Try again |
| `Failed(NoPermission)` | "OpenLimiter may not write to <folder>." | Install from file… |
| `Failed(Sandbox)` | "This host does not let plug-ins download or write files. Install the model once from another host (all hosts share it), or use Install from file." | Install from file… |
| `Failed(Interrupted { done, total })` | "The download stopped at 34 of 157 MB." | Resume (= `download()`) |
| `Failed(Damaged)` | "The stem model file is damaged." | Install again (= `download()`) |
| `Failed(Other { code })` | "The model could not be installed (error <code>)." | Try again |
| `Failed(NotPinned)` | "The model cannot be installed from this host. Install it from another host, or restart this one." | Install from file… (it fails the same way; the text above is the help) |

The page knows which of its two buttons started the install, and picks the `NotTheModel` text by it.
A partial download left from an earlier session shows as `Failed(Interrupted)` when the page opens,
so the first button is Resume.

## On a tab switch, closing the editor, and unloading

- **Tab switch:** nothing. Keep the `Installer`; poll `state()` only while the page is visible. The
  install goes on.
- **Closing the editor:** dropping the `Installer` cancels what runs and waits for its thread to end,
  at most `DROP_WAIT` (100 ms), then returns; a thread still running is left to end on its own (it
  only exists once the binary is pinned, see below). How soon it ends after Cancel: a check or a copy
  stops between two 1 MiB pieces; the macOS task is cancelled at once; on Windows the worker owns
  its WinHTTP handles alone and sees Cancel between calls, at once while bytes come, else when the
  call it is in returns: each step (resolve, connect, send, receive) times out after 30 s, so a
  stalled server holds it at most 30 s per step of that call (in practice one step stalls; at most
  90 s). Meanwhile a new `Installer` sees the old one's lock as `OtherInstalling`. A download keeps its partial
  file, so the next opening shows Resume. To let a download go on with the editor closed, keep the
  `Installer` in the plugin's editor-independent state (not on the audio thread) instead of in the
  page. That choice is the page author's.
- **Unloading the plug-in (the host removes the last instance):** the same drop, before the unload.
  Should a thread or a system callback still run after the drop's wait, it runs in code that stays
  mapped: before its first thread starts, an `Installer` pins the plug-in's binary in memory until
  the process ends (macOS and Linux: `dlopen` of its own image with `RTLD_NODELETE`; Windows:
  `GetModuleHandleEx` with the pin flag). If the pin fails, no thread is started at all and the
  state is `Failed(NotPinned)`: show "The model cannot be installed from this host; install it from
  another host or restart it." A reload finds the same binary, with its delegate class still
  registered, and nothing outlives a module it depends on. The cost: the binary is not unmapped when
  the host unloads it.

## Guarantees the page can rely on

- **One installer on the machine:** the lock `models/.install.lock`. A second one follows the first
  and makes no request. One model file results. (The lock is the file system's: on a network volume
  that has no locks, two machines are not kept apart.)
- **Nothing half-finished under the model's name:** the download goes to `….onnx.part`, an import to
  a staging file of its own. The file is checked by size and SHA-256 through the handle that wrote it,
  synced, renamed into place within the folder, and the file now under the model's name is checked to
  be that very file. The rename moves the file that was checked: on Windows the open handle itself is
  renamed (then flushed); on Unix the name is first checked to still be that file (in the user's
  `0700` folder only the user's own processes could change it between that check and the rename),
  and the folder is synced after the rename.
- **A private folder:** macOS and Linux: the models folder is made `0700` (folders above it made by
  the installer too), every file `0600`, each owned by the user; a folder the user made read-only
  stays read-only. Windows: the files keep the access of the user's `%LOCALAPPDATA%` (the user,
  SYSTEM and Administrators).
- **No links:** the folder is opened once without following a link at it, and every file is opened
  through that folder handle (Unix: `openat`, `O_NOFOLLOW`; Windows: `NtCreateFile` relative to the
  handle, a reparse point opened as itself and refused). On Windows the handle is held without delete
  sharing, so neither the folder nor a folder above it can be renamed or replaced meanwhile. The
  folders above the models folder are not checked for links: the folder is reached through them once,
  by its path. A file with a second name (a hard link) or another owner (Unix) is refused. An existing
  file opened to be written is made `0600` again (Unix). A picked file is
  opened so that a pipe or a device cannot block, and refused unless it is a plain file of the model's
  size; it is copied, never moved or changed, and is read without the install lock held.
- **Bounded requests:**
  - `https` only, redirects too; at most five redirects, the same rule on both systems (relative
    locations resolved as a browser does).
  - A generic `User-Agent: OpenLimiter`, no cookies, no cache, no identifier, no credentials (no
    automatic authentication or logon).
  - Every timeout 30 s (resolve, connect, send, receive; macOS: 30 s without data, 6 hours in all).
  - The response is cut off at the model's size. A Resume asks for the rest only if the server named
    this version of the file (a strong `ETag`, else `Last-Modified`) and sends it back as `If-Range`;
    the answer is checked whole (first byte, last byte, total, length) before a byte is appended.

## What a failure leaves

Whatever step fails, or the process dies there, leaves nothing, or a partial file the next Download
resumes safely or checks again from its start:

| Step | Left after a failure or a crash |
|---|---|
| The opening check | nothing written |
| Making the folder | the folder, private; the lock file `.install.lock` (empty, kept on purpose) |
| Downloading into `.part` | `.part` with what arrived and its validator (`.part.validator`): Resume. A refused file or a refused write deletes both; a refused answer (an HTTP status, a partial answer that does not fit) leaves both as they were. Without a validator, the next Download starts from the start. |
| Checking a whole `.part` (Cancel included) | `.part`, whole: the next Download checks it again without a request |
| Sync and rename | `.part` whole, or the model in place (the rename is atomic) |
| Install from file | its staging file, removed on any failure or Cancel; after a crash, at the next opening |
| The terms tick, the validator | a temporary, removed on failure; after a crash, at the next opening |

Temporaries are named `<model>.tmp-…`; the opening check removes those over a minute old that no
writer holds locked.
