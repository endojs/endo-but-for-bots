#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "${1:?usage: run.sh /path/to/endo /path/to/trace-directory}" && pwd -P)
traces=${2:?usage: run.sh /path/to/endo /path/to/trace-directory}
mkdir -p "$traces"
traces=$(cd "$traces" && pwd -P)
evidence=$(cd "$(dirname "$0")" && pwd -P)
revision=bbc04928f8271b8e0a13c5c6f9b418f09249ba2a
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-chunk-history.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
git -C "$repo" archive "$revision" rust/engine | tar -x -C "$scratch"

cd "$scratch"
mkdir -p rust/engine/ironhorse-vm/src/value
install -m 644 "$evidence/probe.rs" rust/engine/ironhorse-vm/src/value/chunk_history_probe.rs
for build in baseline observed; do
  python3 -B "$evidence/instrument.py" "$build"
  RUST_MIN_STACK=33554432 cargo +1.91.1 test --manifest-path rust/engine/Cargo.toml \
    --offline --locked -p ironhorse-vm --features consensus --lib chunk_history_probe \
    -- --nocapture >"$traces/$build.log" 2>&1
done
