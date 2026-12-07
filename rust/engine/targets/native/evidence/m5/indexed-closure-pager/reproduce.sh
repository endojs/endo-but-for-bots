#!/usr/bin/env bash
# Build the unmodified fixture and an SQLite-observed copy at the pinned revision.
set -euo pipefail

base=541abc303d96f09ea3c7446183e76305d7b62ae9
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
checkout=$(cd "$1" && pwd)
output="$2"
mkdir "$output"
output=$(cd "$output" && pwd)

test "$(git -C "$checkout" rev-parse HEAD)" = "$base"
test -z "$(git -C "$checkout" status --porcelain --untracked-files=no)"
sdk=$(git -C "$checkout" ls-tree "$base" c/moddable)
read -r mode kind sha path <<< "$sdk"
test "$mode $kind $path" = '160000 commit c/moddable'
test "$(git -C "$checkout/c/moddable" rev-parse HEAD)" = "$sha"
test -z "$(git -C "$checkout/c/moddable" status --porcelain)"

export CARGO_TARGET_DIR="$output/target"
compiler=$(command -v cc)
common=(+1.91.1 build --release --offline --locked --no-default-features
  --message-format=json-render-diagnostics)
producer=(-p ironhorse-runtime --bin ih_aot_rooted_compile)
consumer=(-p ironhorse-store-sqlite --bin ih_aot_combined_restart
  --features=ironhorse-vm/consensus,ironhorse-vm/native-view-harden)
test -z "${CC+x}"

(
  cd "$checkout/rust/engine"
  cargo "${common[@]}" "${producer[@]}"
) > "$output/producer.cargo.jsonl" 2> "$output/producer.build.log"
(
  cd "$checkout"
  cargo "${common[@]}" "${consumer[@]}"
) > "$output/control.cargo.jsonl" 2> "$output/control.build.log"
cp "$CARGO_TARGET_DIR/release/ih_aot_combined_restart" "$output/consumer-control"
(
  cd "$checkout"
  CC="$checkout/rust/engine/targets/native/map/pager/cc.py" \
    IH_PG1_CC="$compiler" IH_PG1_BUILD="$output" \
    cargo "${common[@]}" "${consumer[@]}"
) > "$output/observed.cargo.jsonl" 2> "$output/observed.build.log"
test -s "$output/sqlite3.observed.c"
cp "$CARGO_TARGET_DIR/release/ih_aot_combined_restart" "$output/consumer-observed"

{
  git -C "$repo" rev-parse "$base" "$base^{tree}"
  uname -smr
  rustc +1.91.1 -vV
  "$compiler" --version
  shasum -a 256 "$output/sqlite3.observed.c" "$output/"*.cargo.jsonl "$output/"*.build.log
} > "$output/build.txt"
python3 -B "$here/run.py" "$output/measurements" --source "$checkout" \
  --producer "$CARGO_TARGET_DIR/release/ih_aot_rooted_compile" \
  --control "$output/consumer-control" --observed "$output/consumer-observed"
python3 -B "$here/run.py" "$output/measurements" --verify
