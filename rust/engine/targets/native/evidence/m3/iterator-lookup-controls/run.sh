#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "${1:?usage: run.sh /path/to/endo [output-directory]}" && pwd -P)
output=${2:?usage: run.sh /path/to/endo /path/to/log-directory}
mkdir -p "$output"
output=$(cd "$output" && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-iterator-lookup-controls.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
revision=4e45b88941c4efcded49b3490fbd231be37cc239
git -C "$repo" archive "$revision" Cargo.toml Cargo.lock rust | tar -x -C "$scratch"
mkdir -p "$scratch/c"
ln -s "$repo/c/moddable" "$scratch/c/moddable"
for bundle in archive_text_endowments.js ses_boot.js worker_bootstrap.js daemon_bootstrap.js; do
  prerequisite="$repo/rust/endo/xsnap/src/$bundle"
  test -r "$prerequisite"
  ln -s "$prerequisite" "$scratch/rust/endo/xsnap/src/$bundle"
done

cd "$scratch"
run() {
  RUST_MIN_STACK=33554432 cargo +1.91.1 test --offline --locked -p endo \
    --features native-delivery --test ironhorse_iterator_lookup \
    ordinary_iterator_lookup_prices_and_replay -- --exact
}
run >"$output/unchanged.log" 2>&1
grep -F 'test ordinary_iterator_lookup_prices_and_replay ... ok' "$output/unchanged.log"

property=rust/engine/ironhorse-vm/src/interp/property.rs
cp "$property" original-property.rs
for charge in owner named; do
  python3 - "$charge" "$property" <<'PY'
from pathlib import Path
import sys

charge, output = sys.argv[1:]
source = Path("original-property.rs").read_text()
before, marker, tail = source.partition("    fn typed_array_iterator_get_ordinary(")
assert marker
needle = {
    "owner": "while !owner.is_null() {\n            self.charge_builtin_work(1)?;\n",
    "named": "while !next.is_null() {\n                self.charge_builtin_work(1)?;\n",
}[charge]
assert needle in tail
Path(output).write_text(before + marker + tail.replace(needle, needle.splitlines(keepends=True)[0], 1))
PY
  if run >"$output/no-$charge-price.log" 2>&1; then
    echo "Removing the $charge debit did not fail the guest witness" >&2
    exit 1
  fi
  grep -F 'test ordinary_iterator_lookup_prices_and_replay ... FAILED' "$output/no-$charge-price.log"
  grep -F 'ironhorse_iterator_lookup.rs:174:56:' "$output/no-$charge-price.log"
  grep -F 'called `Result::unwrap_err()` on an `Ok` value: DeliveryReceipt' "$output/no-$charge-price.log"
done
