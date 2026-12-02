#!/bin/sh
set -eu

# Point at the private copy containing pigiron/ and the materialized m-Sxx/ trees.
sources=${1:?Pass the directory containing the unchanged and mutant sources}
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
build=$(mktemp -d)
trap 'rm -r -- "$build"' EXIT

rustc --version
node --version
for variant in baseline S12 S13 S14 S15 S16 S43; do
    source=$sources/pigiron/gen/switch-plan/src/lib.rs
    if [ "$variant" != baseline ]; then
        source=$sources/m-"$variant"/gen/switch-plan/src/lib.rs
    fi
    rustc --edition 2021 --target wasm32-unknown-unknown \
        --crate-name pigiron_switch_plan --crate-type rlib "$source" \
        -o "$build/libpigiron_switch_plan.rlib"
    rustc --edition 2021 --target wasm32-unknown-unknown \
        --crate-name contract_driver -C link-dead-code=yes \
        -C link-arg=--export-all -C link-arg=--import-memory \
        -C symbol-mangling-version=v0 \
        --extern "pigiron_switch_plan=$build/libpigiron_switch_plan.rlib" \
        "$here/probe.rs" -o "$build/$variant.wasm"
done

node "$here/assert.cjs" "$build"
