#!/bin/sh
# From any directory, give an existing scratch directory containing the verified
# upstream e_pow.c, e_sqrt.c and s_scalbn.c listed in the qualification receipt.
set -eu

replay=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
pigiron=$(CDPATH='' cd -- "$replay/../../../../.." && pwd)
kernel="$pigiron/gen/number-power/src/lib.rs"
cd "$1"
scratch=$PWD

cp "$replay/words.h" "$replay/pow.wc" "$replay/probe.rs" "$replay/browser.html" .
python3 "$replay/patch.py"
clang -std=c11 -O2 -ffp-contract=off -fno-fast-math -fno-builtin \
  -fsanitize=undefined -fno-sanitize-recover=undefined \
  -I. "$replay/main.c" patched_e_pow.c patched_s_scalbn.c -lm -o reference
python3 "$replay/generate.py" > tables.rs
cmp vectors.txt "$replay/vectors.txt"
python3 "$replay/build-corpus.py"

rustc +1.91.1 --edition=2024 -O --crate-name pigiron_number_power --crate-type rlib "$kernel"
rustc +1.91.1 --edition=2024 -O probe.rs --extern \
  pigiron_number_power=libpigiron_number_power.rlib -o probe
./probe | tee native-cross.json
cmp native-cross.json "$replay/../native-cross.json"

mkdir -p independent/upstream
cp e_pow.c e_sqrt.c s_scalbn.c independent/upstream
cd independent
cp "$replay/independent/main.c" "$replay/independent/fdlibm.h" "$replay/independent/reference.py" .
python3 reference.py
clang -std=c11 -O2 -ffp-contract=off -fno-fast-math -fno-builtin -fwrapv \
  -I. main.c e_pow.c s_scalbn.c -lm -o reference
python3 reference.py --literal
clang -std=c11 -O2 -ffp-contract=off -fno-fast-math -fno-builtin -fwrapv \
  -I. main.c e_pow.c s_scalbn.c -lm -o reference-literal
python3 "$replay/independent/inputs.py" > inputs
./reference < inputs > corpus.annotated
./reference-literal < inputs > corpus.literal
cmp corpus.annotated corpus.literal
shasum -a 256 inputs corpus.annotated corpus.literal

sed 's/0x3e66_3769_72be_a4d0/0x3e66_3769_4b72_bea4/' "$kernel" > before-p5.rs
rustc +1.91.1 --edition=2024 -O --crate-name pigiron_number_power --crate-type rlib before-p5.rs
rustc +1.91.1 --edition=2024 -O --test "$replay/independent/probe.rs" \
  --extern pigiron_number_power=libpigiron_number_power.rlib -o before
if POWER_REVIEW_CORPUS=corpus.annotated ./before --nocapture > before.log 2>&1; then
  echo 'Expected the original P5 probe to fail' >&2
  exit 1
fi
sed -n '/^power-probe /p; /^probe mismatches /p' before.log > before.txt
sed 's/^[0-9]*://' "$replay/../initial-mismatches.txt" > expected-before.txt
cmp before.txt expected-before.txt
cat before.txt
rustc +1.91.1 --edition=2024 -O --test "$replay/independent/probe.rs" \
  --extern pigiron_number_power=../libpigiron_number_power.rlib -o after
POWER_REVIEW_CORPUS=corpus.annotated ./after --nocapture

cd "$scratch"
rustc +1.91.1 --edition=2024 -O --target wasm32-wasip1 \
  --crate-name pigiron_number_power --crate-type rlib "$kernel" \
  -o libpigiron_number_power_wasi.rlib
rustc +1.91.1 --edition=2024 -O --target wasm32-wasip1 probe.rs --extern \
  pigiron_number_power=libpigiron_number_power_wasi.rlib -o probe.wasm
