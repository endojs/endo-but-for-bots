#!/usr/bin/env bash
set -euo pipefail
packet=$(cd "$(dirname "$0")" && pwd -P)
repo=$(git -C "${1:-.}" rev-parse --show-toplevel)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-m6-review.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
git -C "$repo" archive ab4f208f3356f079713c2ce79996d054514dfee2 Cargo.toml Cargo.lock rust | tar -x -C "$scratch"
cd "$scratch"
mkdir c
ln -s "$repo/c/moddable" c/moddable
for f in archive_text_endowments.js ses_boot.js worker_bootstrap.js daemon_bootstrap.js; do
  ln -s "$repo/rust/endo/xsnap/src/$f" "rust/endo/xsnap/src/$f"
done
cat rust/endo/tests/ironhorse_combined_history.rs "$packet/trial.rs" >rust/endo/tests/ironhorse_m6_feasibility.rs
python3 -B "$packet/observe.py"
for arm in stock row4097; do
  if [[ "$arm" = row4097 ]]; then
    python3 - <<'PY'
from pathlib import Path
p = Path("rust/engine/ironhorse-vm/src/interp/gc.rs")
s = p.read_text()
old = "NATIVE_COLLECTION_MAX_ROWS: u32 = 4_096;"
assert s.count(old) == 1
p.write_text(s.replace(old, "NATIVE_COLLECTION_MAX_ROWS: u32 = 4_097;"))
PY
  fi
  RUST_MIN_STACK=33554432 cargo +1.91.1 test --release --offline --locked -p endo \
    --features native-delivery --test ironhorse_m6_feasibility -- \
    --exact row_limit_feasibility --nocapture >"$packet/$arm.log" 2>&1
  binary=$(sed -n 's/^ *Running .* (\([^)]*\))$/\1/p' "$packet/$arm.log")
  shasum -a 256 "$binary" >"$packet/$arm-binary.tsv"
done
test "$(cut -d ' ' -f1 "$packet/stock-binary.tsv")" != "$(cut -d ' ' -f1 "$packet/row4097-binary.tsv")"
python3 -B "$packet/check.py" "$packet" >"$packet/checked.txt"
