#!/usr/bin/env bash
set -euo pipefail
packet=$(cd "$(dirname "$0")" && pwd -P)
repo=$(git -C "${1:-.}" rev-parse --show-toplevel)
corpus=$(cd "${2:?usage: run.sh REPO TEST262_CORPUS [RESULT_DIRECTORY]}" && pwd -P)
out=${3:-$packet}
mkdir -p "$out"
out=$(cd "$out" && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-strict-keys.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
mkdir "$scratch/c"
ln -s "$repo/c/moddable" "$scratch/c/moddable"
corpus_pin=be13516fb6441b950ba8a3df97eb34062c186972
git -C "$corpus" cat-file -e "$corpus_pin^{commit}"
for item in old=10f697a8bdfde04abbb584f0045f4282ae1258f0 new=56b88a88ce1a02035f2a5c4f56fc1f611c349022; do
    label=${item%%=*}
    pin=${item#*=}
    git -C "$repo" archive "$pin" rust/engine rust/endo/xsnap | tar -x -C "$scratch"
    cwd="$scratch/rust/engine"
    mkdir -p "$cwd/ironhorse-262/examples"
    cp "$packet/probe.rs" "$cwd/ironhorse-262/examples/strict_keys_probe.rs"
    (
      cd "$cwd"
      cargo +1.91.1 build --offline --locked --target-dir "$scratch/target-$label" \
        -p ironhorse-262 --features ironhorse-vm/deterministic-math --example strict_keys_probe
    ) >"$out/$label-build.log" 2>&1
    binary="$scratch/target-$label/debug/examples/strict_keys_probe"
    shasum -a 256 "$binary" | awk -v pin="$pin" '{print pin "\t" $1}' >"$out/$label-binary.tsv"
    "$binary" "$corpus" "$corpus_pin" >"$out/$label.tsv" 2>"$out/$label.log"
done
python3 -B "$packet/compare.py" "$out"
