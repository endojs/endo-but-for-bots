#!/usr/bin/env bash
# Rebuild the disposable M4R1 collector and fixture from the recorded source.
set -euo pipefail

if [[ $# != 1 ]]; then
  echo "usage: bash run.sh NEW_OUTPUT_DIRECTORY" >&2
  exit 2
fi
here=$(cd "$(dirname "$0")" && pwd)
root=$(git -C "$here" rev-parse --show-toplevel)
base=a3c9c2f56b026964a9afc05f5d9e85f45976e509
mkdir "$1"
out=$(cd "$1" && pwd)
checkout="$out/source"
mkdir "$checkout"
git -C "$root" archive "$base" Cargo.toml Cargo.lock rust | tar -x -C "$checkout"
moddable=$(git -C "$root/c/moddable" rev-parse HEAD)
[[ "$moddable" == "$(git -C "$root" rev-parse "$base:c/moddable")" ]]
[[ -z "$(git -C "$root/c/moddable" status --porcelain)" ]]
mkdir "$checkout/c"
ln -s "$root/c/moddable" "$checkout/c/moddable"
for bundle in ses_boot worker_bootstrap archive_text_endowments daemon_bootstrap; do
  cp "$root/rust/endo/xsnap/src/$bundle.js" "$checkout/rust/endo/xsnap/src/"
done
cd "$checkout"
GIT_CEILING_DIRECTORIES="$out" git apply --whitespace=error-all "$here/observer.patch"
export CARGO_TARGET_DIR="$out/target" RUST_MIN_STACK=33554432
cargo +1.91.1 test --offline --locked --release -p endo --features native-delivery \
  --test ironhorse_clean_mark --no-run --message-format=json \
  > "$out/build.jsonl" 2> "$out/build.log"
python3 -B "$here/executable.py" "$out/build.jsonl" "$checkout" > "$out/executable.txt"
IFS= read -r executable < "$out/executable.txt"
{
  printf 'Engine %s\nModdable %s\n' "$base" "$moddable"
  rustc +1.91.1 -vV
  cargo +1.91.1 -vV
  shasum -a 256 Cargo.lock rust/engine/Cargo.lock "$executable" "$here/observer.patch" \
    "$here/check.py" "$here/executable.py" "$here/run.sh" rust/endo/xsnap/src/{ses_boot,worker_bootstrap,archive_text_endowments,daemon_bootstrap}.js
} > "$out/provenance.txt"
"$executable" --nocapture --test-threads=1 > "$out/raw.log" 2>&1
python3 -B "$here/check.py" --raw-log "$out/raw.log" > "$out/summary.txt"
