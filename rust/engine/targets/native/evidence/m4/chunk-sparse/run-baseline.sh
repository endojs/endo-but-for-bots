#!/usr/bin/env bash
set -euo pipefail

packet=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo=$(git -C "$packet" rev-parse --show-toplevel)
revision=1dee1e7e6
fixture="$packet/../chunk-residency"
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT

git -C "$repo" archive "$revision" Cargo.lock rust/endo/ironhorse-store-sqlite \
  rust/engine/{Cargo.toml,Cargo.lock,rust-toolchain.toml} \
  rust/engine/{ironhorse-meter,ironhorse-text,ironhorse-unicode,ironhorse-vm,ironhorse-runtime} \
  rust/engine/{xs-oracle,ironhorse-262,ironhorse-fuzz,ironhorse-regexp,ironhorse-compile,ironhorse-snapshot} \
  | tar -x -C "$scratch"
cd "$scratch"
cat >>rust/engine/ironhorse-vm/src/value.rs <<'RS'

// Disposable evidence hook. Observe capacity and pointer without faulting.
impl ChunkArena {
    pub fn observe_chunk_storage(&self) -> (usize, usize) {
        match &self.bytes {
            ChunkBytes::Plain(bytes) => (bytes.capacity(), bytes.as_ptr() as usize),
            ChunkBytes::Lazy { cell, .. } => {
                let bytes = cell.borrow();
                (bytes.capacity(), bytes.as_ptr() as usize)
            }
        }
    }
}
RS
mkdir -p probe/src
cp Cargo.lock probe/Cargo.lock
cp "$fixture/probe.rs" probe/src/main.rs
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
clang -dynamiclib -std=c11 -O2 -Wall -Wextra "$fixture/allocator.c" -o "$scratch/allocator.dylib"
python3 -B "$fixture/measure.py" probe/target/release/ironhorse-chunk-residency-probe \
  "$scratch/allocator.dylib" "$scratch"
