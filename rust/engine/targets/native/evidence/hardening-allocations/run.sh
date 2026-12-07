#!/usr/bin/env bash
set -euo pipefail

# Arguments are a repository containing the pin, the downloaded profiler crate
# and a new output directory. All source instrumentation stays in that directory.
repo=$(cd "$1" && pwd)
crate=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
mkdir "$3"
out=$(cd "$3" && pwd)
packet=$(cd "$(dirname "$0")" && pwd)
pin=541abc303d96f09ea3c7446183e76305d7b62ae9
cd "$out"
echo "1b61e0cb3385e17df7db29c565b40fd0350dfe8a076c7eea83d416e30cfd0581  $crate" | shasum -a 256 -c -
git -C "$repo" archive "$pin" rust/engine rust/endo/ironhorse-store-sqlite rust/endo/xsnap Cargo.lock | tar -x
tar -xf "$crate"
python3 "$packet/instrument.py" "$out"
export RUST_MIN_STACK=33554432
cargo +1.91.1 test --offline --release -p ironhorse-store-sqlite --features ironhorse-vm/consensus,ironhorse-vm/native-view-harden --test native_view --no-run > build.log 2>&1
echo '070c50e25dee2f6f778276af1410f7976e91b583980ac3e90c50fc67ac2079f2  Cargo.lock' | shasum -a 256 -c -
for suite in large small; do
    cargo +1.91.1 test --locked --offline --release -p ironhorse-store-sqlite \
        --features ironhorse-vm/consensus,ironhorse-vm/native-view-harden \
        --test native_view -- "native_view_${suite}" --exact --ignored --nocapture --test-threads=1 > "$suite.log" 2>&1
done
cargo +1.91.1 test --locked --offline --release -p ironhorse-store-sqlite \
    --features ironhorse-vm/consensus --test native_view -- \
    alloc_stock_eight --exact --ignored --nocapture --test-threads=1 > stock.log 2>&1
python3 "$packet/check.py" large.log small.log stock.log > measured.tsv
