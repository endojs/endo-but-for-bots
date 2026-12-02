#!/bin/sh
set -eu

if [ "$#" -ne 2 ]; then
  echo "Usage: $0 UNIT_DIRECTORY CHROME_EXECUTABLE" >&2
  exit 2
fi

unit=$(cd "$1" && pwd -P)
chrome=$2
project=$(CDPATH='' cd -- "$(dirname -- "$0")/../../../.." && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/pigiron-v6-browser.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT

# The bridge check embeds the command source as its first Rust raw string.
awk '/^[[:space:]]*r#"$/ { source = 1; next }
     source && /^"#,$/ { exit }
     source { print }' "$unit/check/adv-wasi-identity-bridge.rs" > "$scratch/main.rs"
test -s "$scratch/main.rs"

UNIT_PATH="$unit" node --input-type=module <<'JS' > "$scratch/Cargo.toml"
console.log(`[package]
name = "identity-probe"
version = "0.0.0"
edition = "2024"

[[bin]]
name = "identity-probe"
path = "main.rs"

[dependencies]
pigiron-intrinsic-manifest-v6 = { path = ${JSON.stringify(process.env.UNIT_PATH)} }
`);
JS

CARGO_TARGET_DIR="$scratch/target" cargo build --offline --target wasm32-wasip1 \
  --manifest-path "$scratch/Cargo.toml"
wasm="$scratch/target/wasm32-wasip1/debug/identity-probe.wasm"
node --input-type=module - "$wasm" <<'JS'
import { readFileSync } from 'node:fs';

const wasm = new WebAssembly.Module(readFileSync(process.argv[2]));
console.log(JSON.stringify({ imports: WebAssembly.Module.imports(wasm) }));
JS
node "$project/conformance/browser-adapter.mjs" "$chrome" "$wasm" </dev/null
printf '\n'
