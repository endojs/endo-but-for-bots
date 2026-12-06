#!/usr/bin/env bash
set -euo pipefail

evidence=$(cd "$(dirname "$0")" && pwd -P)
repo=$(git -C "$evidence" rev-parse --show-toplevel)
mode=${1:?usage: run.sh retained|candidate|intermediate /path/to/results}
logs=${2:?usage: run.sh retained|candidate|intermediate /path/to/results}
case "$mode" in
  retained|candidate|intermediate) ;;
  *) exit 2 ;;
esac
mkdir -p "$logs"
logs=$(cd "$logs" && pwd -P)
revision=$(cat "$evidence/$mode-base.txt")
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-ready-qualification.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
git -C "$repo" archive "$revision" Cargo.toml Cargo.lock rust | tar -x -C "$scratch"

mkdir -p "$scratch/c"
ln -s "$repo/c/moddable" "$scratch/c/moddable"
for bundle in archive_text_endowments.js ses_boot.js worker_bootstrap.js daemon_bootstrap.js; do
  prerequisite="$repo/rust/endo/xsnap/src/$bundle"
  test -r "$prerequisite"
  ln -s "$prerequisite" "$scratch/rust/endo/xsnap/src/$bundle"
done

cd "$scratch"
python3 -B "$evidence/instrument_adapter.py"
python3 -B "$evidence/instrument_vm.py" "$mode"
cp "$evidence/probe.rs" rust/endo/tests/ready_qualification_probe.rs
cp "$evidence/unlocked.rs" rust/endo/tests/ready_qualification_unlocked.rs

build_dir=${IH_READY_TARGET_DIR:-"$scratch/target"}
RUST_MIN_STACK=33554432 cargo +1.91.1 test --offline --locked -p endo \
  --target-dir "$build_dir" --features native-delivery --test ready_qualification_probe \
  --no-run --message-format=json >"$logs/$mode-build.jsonl" 2>"$logs/$mode-build.log"
binary=$(python3 -B - "$logs/$mode-build.jsonl" <<'PY'
import json
import sys
with open(sys.argv[1]) as manifest:
    for line in manifest:
        row = json.loads(line)
        if (row.get("reason") == "compiler-artifact"
                and row["target"]["name"] == "ready_qualification_probe"):
            print(row["executable"])
PY
)
test -x "$binary"
profile_mode=write
if [[ "$mode" != retained ]]; then profile_mode=refuse; fi
IH_READY_PROFILE_DB="$logs/retained.sqlite" IH_READY_PROFILE_MODE="$profile_mode" \
  RUST_MIN_STACK=33554432 "$binary" --test-threads=1 --nocapture >"$logs/$mode.log" 2>&1
if [[ "$mode" != retained ]]; then
  IH_READY_CONTROL=disabled RUST_MIN_STACK=33554432 \
    "$binary" --test-threads=1 --nocapture >"$logs/disabled.log" 2>&1
  if IH_READY_CONTROL=unsafe RUST_MIN_STACK=33554432 \
      "$binary" relevant_pending_lookup_is_observable --nocapture >"$logs/unsafe.log" 2>&1; then
    echo "Unsafe control unexpectedly preserved the relevant-lookup witness" >&2
    exit 1
  fi
  grep -q 'assertion.*failed' "$logs/unsafe.log"
fi
