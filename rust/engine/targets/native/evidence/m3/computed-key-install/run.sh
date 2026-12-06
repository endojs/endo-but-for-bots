#!/usr/bin/env bash
set -euo pipefail
packet=$(cd "$(dirname "$0")" && pwd -P)
mode=${2:-baseline}
case "$mode" in baseline|skip) ;; *) exit 2 ;; esac
repo_dir=${1:-}
if [[ -z "$repo_dir" ]]; then
  if git -C "$packet" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    repo_dir=$packet
  else
    repo_dir=.
  fi
fi
repo=$(git -C "$repo_dir" rev-parse --show-toplevel)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-key-lookup.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
git -C "$repo" archive 29a8e179f Cargo.toml Cargo.lock rust | tar -x -C "$scratch"
mkdir "$scratch/c"
ln -s "$repo/c/moddable" "$scratch/c/moddable"
for bundle in archive_text_endowments.js ses_boot.js worker_bootstrap.js daemon_bootstrap.js; do
  ln -s "$repo/rust/endo/xsnap/src/$bundle" "$scratch/rust/endo/xsnap/src/$bundle"
done
cd "$scratch"
python3 -B rust/engine/targets/native/evidence/m3/ready-qualification/instrument_vm.py candidate
python3 -B "$packet/instrument_keys.py" "$mode"
cp "$packet/probe.rs" rust/endo/tests/key_lookup_baseline.rs
filter=()
if [[ "$mode" == skip ]]; then
  sed 's/let byte = if computed { 31 } else { 7 };/let byte = 7;/' \
    "$packet/probe.rs" >rust/endo/tests/key_lookup_baseline.rs
  filter=(unlocked_relevant_name_control)
fi
RUST_MIN_STACK=33554432 cargo +1.91.1 test --offline --locked -p endo \
    --target-dir "${IH_KEY_TARGET_DIR:-$scratch/target}" --features native-delivery \
    --test key_lookup_baseline -- --nocapture --test-threads=1 "${filter[@]}"
