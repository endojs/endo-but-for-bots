#!/usr/bin/env bash
set -euo pipefail

base=982aacbf0a161671e65feb77636198594f97e030
here=$(cd "$(dirname "$0")" && pwd)
checkout=$(cd "$1" && pwd)
out="$2"
mkdir "$out"
out=$(cd "$out" && pwd)
sdk=$(git -C "$checkout" ls-tree "$base" c/moddable)
read -r mode kind sha path <<< "$sdk"
test "$mode $kind $path" = '160000 commit c/moddable'
test "$(git -C "$checkout/c/moddable" rev-parse HEAD)" = "$sha"
test -z "$(git -C "$checkout/c/moddable" status --porcelain)"

mkdir "$out/source"
git -C "$checkout" archive "$base" Cargo.toml Cargo.lock rust-toolchain.toml rust |
  tar -xf - -C "$out/source"
mkdir "$out/source/c"
ln -s "$checkout/c/moddable" "$out/source/c/moddable"
cd "$out/source"
for name in ses_boot worker_bootstrap archive_text_endowments daemon_bootstrap; do
  cp "$checkout/rust/endo/xsnap/src/$name.js" "rust/endo/xsnap/src/$name.js"
done

fixture=rust/endo/tests/ironhorse_boolean_type_durable.rs
cp "$here/durable.rs" "$fixture"
export CARGO_TARGET_DIR="$out/target"
build() {
  local name="$1"
  cargo +1.91.1 test --release --offline --locked -p endo --features native-delivery \
    --test ironhorse_boolean_type_durable --no-run --message-format=json \
    > "$out/$name.cargo.jsonl" 2> "$out/$name.build.log"
  local binary
  binary=$(python3 -B - "$out/$name.cargo.jsonl" <<'PY'
import json
from pathlib import Path
import sys
entries = [json.loads(line) for line in Path(sys.argv[1]).read_text().splitlines()]
assert entries[-1] == {"reason": "build-finished", "success": True}
executable, = [row for row in entries if row.get("reason") == "compiler-artifact"
               and row["target"]["name"] == "ironhorse_boolean_type_durable" and row["executable"]]
assert executable["profile"]["opt_level"] == "3" and executable["profile"]["test"]
print(executable["executable"])
PY
  )
  cp "$binary" "$out/$name-worker"
}

build historical
python3 -B "$here/../instrument.py" "$out/source/rust/engine"
python3 -B "$here/activate.py" "$fixture"
build provisional
python3 -B "$here/run.py" "$out/historical-worker" "$out/provisional-worker" "$out/results" \
  --expected "$here/observations.json"
