#!/bin/zsh
# Makes pfix-before (ad39e97, src-h5) and pfix-after (3769584, src-h6) from this folder and builds both.
cd "$(dirname "$0")" || exit 1
for pair in "before:src-h5" "after:src-h6"; do
  label=${pair%%:*}; src=${pair##*:}
  mkdir -p ../pfix-$label/src
  rsync -a --delete src/ ../pfix-$label/src/
  sed "s#@SRC@#$src#g" Cargo.toml.tmpl > ../pfix-$label/Cargo.toml
  [ -f ../pfix-$label/Cargo.lock ] || cp ../../$src/crates/stem-master/Cargo.lock ../pfix-$label/Cargo.lock
  (cd ../pfix-$label && cargo build --release --offline 2>&1 | grep -E "^error|Finished|-->" -A4 | head -30)
done
