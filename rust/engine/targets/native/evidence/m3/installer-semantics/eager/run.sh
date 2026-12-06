#!/usr/bin/env bash
set -euo pipefail

packet=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo=$(git -C "$packet" rev-parse --show-toplevel)
revision=bbc04928f8271b8e0a13c5c6f9b418f09249ba2a
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT

git -C "$repo" archive "$revision" rust/engine/{Cargo.toml,Cargo.lock,rust-toolchain.toml} \
  rust/engine/{ironhorse-meter,ironhorse-text,ironhorse-unicode,ironhorse-vm,ironhorse-runtime} \
  rust/engine/{xs-oracle,ironhorse-262,ironhorse-fuzz,ironhorse-regexp,ironhorse-compile,ironhorse-snapshot} \
  | tar -x -C "$scratch"
cd "$scratch/rust/engine"
printf '\n' >>ironhorse-vm/src/interp/link.rs
cat "$packet/vm-probe.rs" >>ironhorse-vm/src/interp/link.rs
cp "$packet/probe.rs" ironhorse-snapshot/tests/inspect_eager_vocabulary.rs

cargo test --offline -p ironhorse-snapshot --features ironhorse-vm/deterministic-math \
  --test inspect_eager_vocabulary -- --nocapture >"$scratch/run.log"
sed -n '/^=== fresh/,/^test inspect/{ /^test inspect/!p; }' "$scratch/run.log"
