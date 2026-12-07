#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "$1" && pwd)
crate=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
bundles=$(cd "$3" && pwd)
mkdir "$4"
scratch=$(cd "$4" && pwd)
packet=$(cd "$(dirname "$0")" && pwd)
pm=$packet/../hardening-allocations
pin=7bd9f54fa98b62ba07dc65d2c75b1662012e5a7f

cd "$scratch"
git -C "$repo" archive "$pin" Cargo.lock Cargo.toml rust-toolchain.toml rust | tar -x
mkdir c
ln -s "$repo/c/moddable" c/moddable
for name in archive_text_endowments ses_boot worker_bootstrap daemon_bootstrap; do
    cp "$bundles/$name.js" rust/endo/xsnap/src/
done
cargo +1.91.1 test --offline --locked --release -p endo --features native-delivery \
    --test ironhorse_delivery harden_with_prefix -- --exact --show-output > baseline.log 2>&1

echo "1b61e0cb3385e17df7db29c565b40fd0350dfe8a076c7eea83d416e30cfd0581  $crate" | shasum -a 256 -c -
tar -xf "$crate"
(
    cd "$pm"
    shasum -a 256 -c <<'HASHES'
d8fc604ee5ddddf889e38298d48fd85771c3ef6c949cc7ec9c9e9e8c32067bd0  probe.rs
74a8b81963e306008a4551e84cf29b00f1a3011756776b1efd54e8fdaf9486c5  instrument.py
HASHES
)
python3 "$packet/instrument_history.py" "$scratch" "$pm"
cargo +1.91.1 test --offline --release -p endo --features native-delivery \
    --test ironhorse_delivery --no-run > instrumented-build.log 2>&1
echo '26fcc8751a3d90804d04ee4fe26817b6503aff2d86137834e02f185f1d289b72  Cargo.lock' | shasum -a 256 -c -
for trial in first repeat; do
    cargo +1.91.1 test --offline --locked --release -p endo --features native-delivery \
        --test ironhorse_delivery harden_with_prefix -- --exact --show-output > "$trial.log" 2>&1
    python3 "$packet/check.py" "$trial.log" baseline.log > "$trial.tsv"
done
cmp first.tsv repeat.tsv
