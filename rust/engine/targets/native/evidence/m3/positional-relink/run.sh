#!/usr/bin/env bash
set -euo pipefail
packet=$(cd "$(dirname "$0")" && pwd -P)
repo=${1:?usage: run.sh /path/to/endo baseline-or-candidate [source-revision] [debug-or-release]}
label=${2:?provide baseline or candidate label}
revision=${3:-d319452f9}
build=${4:-debug}
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-relink-product.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
git -C "$repo" archive "$revision" Cargo.toml Cargo.lock rust | tar -x -C "$scratch"
mkdir "$scratch/c"
ln -s "$repo/c/moddable" "$scratch/c/moddable"
for bundle in archive_text_endowments.js ses_boot.js worker_bootstrap.js daemon_bootstrap.js; do
  ln -s "$repo/rust/endo/xsnap/src/$bundle" "$scratch/rust/endo/xsnap/src/$bundle"
done
cd "$scratch"
if [[ -n "${5:-}" ]]; then git apply "$5"; fi
python3 -B "$packet/instrument.py" "$label"
cp "$packet/probe.rs" rust/endo/tests/relink_history_probe.rs
flags=()
if [[ "$build" == release ]]; then flags=(--release); fi
RUST_MIN_STACK=33554432 cargo +1.91.1 test --offline --locked -p endo \
  --target-dir "${IH_RELINK_TARGET_DIR:-$packet/target-$label}" --features native-delivery \
  --test relink_history_probe "${flags[@]}" -- --nocapture --test-threads=1
