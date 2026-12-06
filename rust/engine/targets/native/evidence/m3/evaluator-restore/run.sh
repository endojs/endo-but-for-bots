#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd -P)
repo=$(git -C "$here" rev-parse --show-toplevel)
revision=${1:?supply an exact test revision}
output=${2:?supply a fresh results directory}
mkdir "$output"
output=$(cd "$output" && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-evaluator-restore.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
git -C "$repo" archive "$revision" Cargo.toml Cargo.lock rust | tar -x -C "$scratch"
mkdir "$scratch/c"
ln -s "$repo/c/moddable" "$scratch/c/moddable"
for bundle in archive_text_endowments.js ses_boot.js worker_bootstrap.js daemon_bootstrap.js; do
  ln -s "$repo/rust/endo/xsnap/src/$bundle" "$scratch/rust/endo/xsnap/src/$bundle"
done
cd "$scratch"
python3 -B "$here/observe.py"
git -C "$repo" rev-parse --verify "$revision^{commit}" > "$output/revision.txt"
export RUST_MIN_STACK=33554432
cargo +1.91.1 test --offline --locked -p endo --features native-delivery \
  --test ironhorse_chunk_allocation -- empty_chunk_summary_survives_reference_publication_replay \
  --exact --nocapture --test-threads=1 >"$output/standalone.log" 2>&1
for case in evaluators_bound_wrappers_and_accessors_restore_before_their_users \
            malformed_contexts_and_cyclic_queued_callables_refuse_restore; do
  cargo +1.91.1 test --offline --locked --manifest-path rust/engine/Cargo.toml \
    -p ironhorse-snapshot --test shared_machine -- "$case" --exact --nocapture \
    --test-threads=1 >"$output/$case.log" 2>&1
done
