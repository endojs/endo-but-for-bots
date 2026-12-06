#!/usr/bin/env bash
set -euo pipefail
packet=$(cd "$(dirname "$0")" && pwd -P)
repo=$(git -C "${1:-.}" rev-parse --show-toplevel)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-cancel-observer.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
git -C "$repo" archive 3a46b34102770fee91902db231894f123f44849b Cargo.toml Cargo.lock rust | tar -x -C "$scratch"
mkdir "$scratch/c"
ln -s "$repo/c/moddable" "$scratch/c/moddable"
for bundle in archive_text_endowments.js ses_boot.js worker_bootstrap.js daemon_bootstrap.js; do
  ln -s "$repo/rust/endo/xsnap/src/$bundle" "$scratch/rust/endo/xsnap/src/$bundle"
done
cd "$scratch"
python3 -B "$packet/instrument.py"
cp "$packet/probe.rs" rust/endo/tests/prelink_cancellation.rs
RUST_MIN_STACK=33554432 cargo +1.91.1 test --locked --offline -p endo \
    --target-dir "$scratch/target" --features native-delivery --test prelink_cancellation --no-run \
    >"$packet/build.log" 2>&1
binary=$(find "$scratch/target/debug/deps" -maxdepth 1 -type f -perm -100 -name 'prelink_cancellation-*')
test -x "$binary"
RUST_MIN_STACK=33554432 "$binary" --nocapture --test-threads=1 >"$packet/baseline.log" 2>&1
IH_PRELINK_CANCEL_EARLY=1 RUST_MIN_STACK=33554432 "$binary" --nocapture --test-threads=1 >"$packet/early-control.log" 2>&1
