#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "${1:?usage: run.sh /path/to/endo /path/to/trace-directory}" && pwd -P)
traces=${2:?usage: run.sh /path/to/endo /path/to/trace-directory}
mkdir -p "$traces"
traces=$(cd "$traces" && pwd -P)
evidence=$(cd "$(dirname "$0")" && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-aligned-append.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
revision=61e0af39035a4cde982681ddf1b9821002e55703
git -C "$repo" archive "$revision" rust/engine | tar -x -C "$scratch"

# Both builds start from the identical pinned source.
value=rust/engine/ironhorse-vm/src/value.rs
fixture=rust/engine/ironhorse-vm/src/value/chunk_free_summary_tests.rs
cd "$scratch"
cp "$value" value.input
printf '%s\n' "$revision" > "$traces/base.txt"
shasum -a 256 "$value" "$fixture" > "$traces/source.sha256"
python3 -B "$evidence/fixture.py" "$evidence/../probe.rs"
for build in before after; do
  cp value.input "$value"
  python3 -B "$evidence/instrument.py" observed "$build"
  RUST_MIN_STACK=33554432 cargo +1.91.1 test --manifest-path rust/engine/Cargo.toml \
    --offline --locked -p ironhorse-vm --features consensus --lib chunk_history_probe \
    -- --nocapture >"$traces/$build.log" 2>&1
done
