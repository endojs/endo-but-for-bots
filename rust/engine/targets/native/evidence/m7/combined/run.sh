#!/usr/bin/env bash
set -euo pipefail
packet=$(cd "$(dirname "$0")" && pwd -P)
repo=$(git -C "${1:-.}" rev-parse --show-toplevel)
mode=${2:-both}
case "$mode" in both|old|new) ;; *) exit 2 ;; esac
tmp=$(mktemp -d "${TMPDIR:-/tmp}/ih-combined-release.XXXXXX")
trap 'rm -rf -- "$tmp"' EXIT

million_status=0
for label in old new; do
  if [[ "$mode" != both && "$mode" != "$label" ]]; then continue; fi
  if [[ "$label" = old ]]; then
      pin=d319452f9356789b2c22025987286e6f082646d9
  else
      pin=3a46b34102770fee91902db231894f123f44849b
  fi
  tree="$tmp/$label"
  mkdir -p "$tree/c"
  git -C "$repo" archive "$pin" Cargo.toml Cargo.lock rust | tar -x -C "$tree"
  ln -s "$repo/c/moddable" "$tree/c/moddable"
  for file in archive_text_endowments.js ses_boot.js worker_bootstrap.js daemon_bootstrap.js; do
    ln -s "$repo/rust/endo/xsnap/src/$file" "$tree/rust/endo/xsnap/src/$file"
  done
  cp "$repo/rust/endo/tests/ironhorse_combined_history.rs" "$tree/rust/endo/tests/ironhorse_combined_history.rs"
  (
    cd "$tree"
    RUST_MIN_STACK=33554432 cargo +1.91.1 test --offline --locked --release -p endo \
      --target-dir "${IH_COMBINED_TARGET_DIR:-$tmp/target}/$label" \
      --features native-delivery,publication-test-hooks --test ironhorse_combined_history \
      --no-run --message-format=json
  ) >"$packet/$label-build.jsonl" 2>"$packet/$label-build.log"
  binary=$(python3 - "$packet/$label-build.jsonl" <<'PY'
import json
import sys

with open(sys.argv[1]) as log:
    for line in log:
        item = json.loads(line)
        if item.get("reason") == "compiler-artifact" and item["target"]["name"] == "ironhorse_combined_history":
            print(item["executable"])
PY
)
  shasum -a 256 "$binary" | awk -v pin="$pin" '{print pin "\t" $1}' >"$packet/$label-binary.tsv"
  RUST_MIN_STACK=33554432 "$binary" --nocapture --test-threads=1 >"$packet/$label-release.log" 2>&1
  if [[ "${IH_COMBINED_MILLION:-0}" == 1 ]]; then
    (
      cd "$tmp"
      TMPDIR="$tmp" RUST_MIN_STACK=33554432 "$binary" --ignored --exact combined_million_entry_point_then_geometry_refusal --nocapture
    ) >"$packet/$label-million.log" 2>&1 || {
      million_status=$?
      printf 'Million-row diagnostic failed at %s (exit %d).\n' "$label" "$million_status" >&2
    }
  fi
done
if [[ "$million_status" != 0 ]]; then
  exit "$million_status"
fi
if [[ "$mode" == both ]]; then
  compare_args=()
  if [[ "${IH_COMBINED_MILLION:-0}" == 1 ]]; then compare_args+=(--million); fi
  python3 -B "$packet/compare.py" "$packet" "${compare_args[@]}" >"$packet/release-summary.txt"
fi
