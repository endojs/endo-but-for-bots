#!/usr/bin/env bash
set -euo pipefail

pin=541abc303d96f09ea3c7446183e76305d7b62ae9
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
corpus=$(cd "$1" && pwd)
out="$2"
mkdir "$out"
out=$(cd "$out" && pwd)
baseline="$here/../strict-weak-mapped-execution"
admission="$here/../strict-weak-mapped-admission/subjects.tsv"
first="$here/../strict-weak-mapped-sites/first-sites.tsv"

git -C "$repo" archive "$pin" rust/engine rust/endo/xsnap | tar -xf - -C "$out"
cd "$out/rust/engine"
python3 -B "$here/instrument.py" "$PWD"
mkdir -p ironhorse-runtime/examples
python3 -B "$here/extend_probe.py" "$baseline/mapped_weak_test262.rs" \
  ironhorse-runtime/examples/mapped_weak_test262.rs
cp "$here/consumer.rs" ironhorse-vm/src/bin/ih_boolean_type_trial.rs

cargo +1.91.1 build --release --offline --locked -p ironhorse-runtime \
  --features ironhorse-vm/deterministic-math \
  --example mapped_weak_test262 --bin ih_aot_rooted_compile
cargo +1.91.1 build --release --offline --locked -p ironhorse-vm \
  --features deterministic-math --bin ih_boolean_type_trial
cargo +1.91.1 tree --offline --locked -p ironhorse-vm --features deterministic-math \
  --edges normal > "$out/consumer-tree.raw"
if rg 'ironhorse-(compile|runtime)|xsnap' "$out/consumer-tree.raw"; then
  exit 1
fi
sed "s|$out/rust/engine|<archive>/rust/engine|g" "$out/consumer-tree.raw" \
  > "$out/consumer-tree.txt"
python3 -B "$here/check_legacy_wires.py" "$admission" "$corpus" \
  target/release/ih_aot_rooted_compile > "$out/legacy-wire-verdict.tsv"
python3 -B "$here/measure.py" "$baseline" targets/native/evidence/strict-weak-builtins/runs.tar.xz \
  "$corpus" target/release/examples/mapped_weak_test262 target/release/ih_boolean_type_trial \
  "$first" "$out/results"
for ledger in growth.tsv growth-controls.tsv growth-throws.tsv harness.tsv; do
  cmp "$out/results/$ledger" "$here/$ledger"
done
cmp "$out/legacy-wire-verdict.tsv" "$here/legacy-wire-verdict.tsv"
cmp "$out/consumer-tree.txt" "$here/consumer-tree.txt"
