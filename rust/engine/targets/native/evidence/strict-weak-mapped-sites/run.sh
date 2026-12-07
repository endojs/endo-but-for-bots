#!/usr/bin/env bash
set -euo pipefail
repo=$(cd "$1" && pwd)
corpus=$(cd "$2" && pwd)
mkdir "$3"
out=$(cd "$3" && pwd)
packet=$(cd "$(dirname "$0")" && pwd)
pin=541abc303d96f09ea3c7446183e76305d7b62ae9
git -C "$repo" archive "$pin" rust/engine rust/endo/xsnap | tar -x -C "$out"
python3 "$packet/locate.py" "$out"
cd "$out/rust/engine"
cargo +1.91.1 build --release --offline --locked -p ironhorse-runtime --bin ih_aot_rooted_compile
python3 "$packet/measure.py" targets/native/evidence/strict-weak-mapped-admission/subjects.tsv \
    "$corpus" "$PWD/target/release/ih_aot_rooted_compile" "$out/first-sites.tsv"
cmp "$packet/first-sites.tsv" "$out/first-sites.tsv"
