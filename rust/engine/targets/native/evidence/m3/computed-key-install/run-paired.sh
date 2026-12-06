#!/usr/bin/env bash
set -euo pipefail
unset IH_COMPUTED_CONTROL

packet=$(cd "$(dirname "$0")" && pwd -P)
repo=$(git -C "$packet" rev-parse --show-toplevel)
candidate=${1:?usage: run-paired.sh pinned-candidate-revision /path/to/log-directory}
logs=${2:?usage: run-paired.sh pinned-candidate-revision /path/to/log-directory}
mkdir -p "$logs"
logs=$(cd "$logs" && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-computed-paired.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT

build() {
  local label=$1 revision=$2
  local tree="$scratch/$label"
  mkdir -p "$tree/c"
  git -C "$repo" archive "$revision" Cargo.toml Cargo.lock rust | tar -x -C "$tree"
  ln -s "$repo/c/moddable" "$tree/c/moddable"
  for bundle in archive_text_endowments.js ses_boot.js worker_bootstrap.js daemon_bootstrap.js; do
    ln -s "$repo/rust/endo/xsnap/src/$bundle" "$tree/rust/endo/xsnap/src/$bundle"
  done
  (
    cd "$tree"
    python3 -B "$packet/prepare-paired.py" "$packet" "$label"
    RUST_MIN_STACK=33554432 cargo +1.91.1 test --offline --locked -p endo \
      --target-dir "${IH_KEY_TARGET_DIR:-$scratch/target}" \
      --features native-delivery,ironhorse-snapshot/unchecked-tooling \
      --test computed_key_paired --no-run --message-format=json \
      >"$logs/$label-build.jsonl" 2>"$logs/$label-build.log"
  ) || return
  python3 -B - "$logs/$label-build.jsonl" <<'PY'
import json
from pathlib import Path
import sys
result = None
for line in open(sys.argv[1]):
    row = json.loads(line)
    if row.get("reason") == "compiler-artifact" and row["target"]["name"] == "computed_key_paired":
        result = row["executable"]
assert result and Path(result).is_file()
print(result)
PY
}

baseline_binary=$(build baseline 29a8e179fe199e4cd8a1a6bbb2d5ca54e3350681)
RUST_MIN_STACK=33554432 "$baseline_binary" --nocapture --test-threads=1 >"$logs/baseline.log" 2>&1
if [[ "$candidate" == baseline-only ]]; then
  exit 0
fi
git -C "$repo" rev-parse "$candidate" >"$logs/candidate-revision"
candidate_binary=$(build candidate "$candidate")
RUST_MIN_STACK=33554432 "$candidate_binary" --nocapture --test-threads=1 >"$logs/candidate.log" 2>&1
IH_COMPUTED_CONTROL=disabled RUST_MIN_STACK=33554432 \
  "$candidate_binary" --nocapture --test-threads=1 >"$logs/disabled.log" 2>&1
if IH_COMPUTED_CONTROL=skip RUST_MIN_STACK=33554432 \
  "$candidate_binary" --nocapture --exact unlocked_relevant_name_control >"$logs/skip.log" 2>&1; then
  echo "Unconditional skip unexpectedly preserved the unlocked output" >&2
  exit 1
fi
rg -q '^  left: \[7\]$' "$logs/skip.log"
rg -q '^ right: \[31\]$' "$logs/skip.log"
