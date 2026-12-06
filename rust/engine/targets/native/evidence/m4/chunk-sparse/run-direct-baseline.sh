#!/usr/bin/env bash
set -euo pipefail

packet=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo=$(git -C "$packet" rev-parse --show-toplevel)
trace=${1:?usage: run-direct-baseline.sh /path/to/trace.log}
trace=$(cd "$(dirname "$trace")" && pwd -P)/$(basename "$trace")
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-dense-chunk-guard.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT

git -C "$repo" archive 1dee1e7e6 rust/engine | tar -x -C "$scratch"
source=rust/engine/ironhorse-vm/src/value/sparse_chunk_ranges_tests.rs
cp "$repo/$source" "$scratch/$source"
cat >> "$scratch/rust/engine/ironhorse-vm/src/value.rs" <<'RS'

#[cfg(test)]
mod sparse_chunk_ranges_tests;
RS

cd "$scratch"
if RUST_MIN_STACK=33554432 cargo +1.91.1 test --manifest-path rust/engine/Cargo.toml \
  --offline --locked -p ironhorse-vm --features consensus --lib sparse_chunk_ranges_tests \
  >"$trace" 2>&1; then
  echo "Dense lazy storage unexpectedly passed the overlap guard" >&2
  exit 1
fi
rg '^test value::sparse_chunk_ranges_tests::simultaneous_sparse_ranges_survive_overlap_and_a_disjoint_cold_fault ... FAILED$' "$trace"
rg '^RefCell already borrowed$' "$trace"
rg '^test result: FAILED\. 3 passed; 1 failed' "$trace"
