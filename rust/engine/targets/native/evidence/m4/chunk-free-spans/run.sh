#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "${1:?usage: run.sh /path/to/endo /path/to/trace.log}" && pwd -P)
trace=${2:?usage: run.sh /path/to/endo /path/to/trace.log}
trace=$(cd "$(dirname "$trace")" && pwd -P)/$(basename "$trace")
evidence=$(cd "$(dirname "$0")" && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-chunk-free-spans.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
revision=61e0af39035a4cde982681ddf1b9821002e55703
git -C "$repo" archive "$revision" rust/engine | tar -x -C "$scratch"

cd "$scratch"
cp "$evidence/probe.rs" rust/engine/ironhorse-vm/src/value/chunk_free_spans_probe.rs
python3 -B "$evidence/instrument.py"
RUST_MIN_STACK=33554432 cargo +1.91.1 test --manifest-path rust/engine/Cargo.toml \
  --offline --locked -p ironhorse-vm --features consensus --lib nonempty_chunk_free_spans_probe \
  -- --nocapture >"$trace" 2>&1
