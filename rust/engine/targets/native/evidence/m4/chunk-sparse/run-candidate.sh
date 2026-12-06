#!/usr/bin/env bash
set -euo pipefail

packet=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo=$(git -C "$packet" rev-parse --show-toplevel)
revision=${1:?usage: run-candidate.sh pinned-candidate-revision}
fixture="$packet/../chunk-residency"
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT

git -C "$repo" archive "$revision" Cargo.lock rust/endo/ironhorse-store-sqlite \
  rust/engine/{Cargo.toml,Cargo.lock,rust-toolchain.toml} \
  rust/engine/{ironhorse-meter,ironhorse-text,ironhorse-unicode,ironhorse-vm,ironhorse-runtime} \
  rust/engine/{xs-oracle,ironhorse-262,ironhorse-fuzz,ironhorse-regexp,ironhorse-compile,ironhorse-snapshot} \
  | tar -x -C "$scratch"
cd "$scratch"
mkdir -p probe/src
cp Cargo.lock probe/Cargo.lock
python3 -B "$packet/prepare-candidate.py" "$fixture"
cat >probe/Cargo.toml <<'TOML'
[package]
name = "ironhorse-chunk-residency-probe"
version = "0.0.0"
edition = "2021"

[dependencies]
ironhorse-compile = { path = "../rust/engine/ironhorse-compile" }
ironhorse-snapshot = { path = "../rust/engine/ironhorse-snapshot" }
ironhorse-store-sqlite = { path = "../rust/endo/ironhorse-store-sqlite" }
ironhorse-vm = { path = "../rust/engine/ironhorse-vm", features = ["consensus"] }
TOML
cargo +1.91.1 build --release --offline --manifest-path probe/Cargo.toml >&2
clang -dynamiclib -std=c11 -O2 -Wall -Wextra "$scratch/allocator.c" -o "$scratch/allocator.dylib"
python3 -B "$scratch/measure.py" probe/target/release/ironhorse-chunk-residency-probe \
  "$scratch/allocator.dylib" "$scratch"
