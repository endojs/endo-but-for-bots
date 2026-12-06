#!/usr/bin/env bash
set -euo pipefail

evidence=$(cd "$(dirname "$0")" && pwd -P)
repo=$(git -C "$evidence" rev-parse --show-toplevel)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-ready-fallback.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
git -C "$repo" archive "$(cat "$evidence/candidate-base.txt")" rust/engine | tar -x -C "$scratch"
cd "$scratch"
python3 -B "$evidence/instrument_vm.py" candidate
cd rust/engine
cargo +1.91.1 build --offline --locked -p ironhorse-vm -p ironhorse-compile \
  -p ironhorse-snapshot --features deterministic-math,unchecked-tooling \
  --target-dir "$scratch/target" --message-format=json >"$scratch/build.jsonl"

python3 -B - "$scratch" "$evidence" <<'PY'
from pathlib import Path
import json
import subprocess
import sys

scratch, evidence = map(Path, sys.argv[1:])
libraries = {}
for line in (scratch / "build.jsonl").read_text().splitlines():
    row = json.loads(line)
    if row["reason"] == "compiler-artifact":
        for filename in row["filenames"]:
            if filename.endswith(".rlib"):
                libraries[row["target"]["name"]] = filename
binary = scratch / "ready-fallback"
command = [
    "rustc", "+1.91.1", "--edition=2021", str(evidence / "fallback.rs"),
    "-L", f"dependency={scratch / 'target/debug/deps'}", "-o", str(binary),
]
for name in ("ironhorse_vm", "ironhorse_compile", "ironhorse_snapshot"):
    command.extend(("--extern", f"{name}={libraries[name]}"))
subprocess.run(command, check=True)
run = subprocess.run([binary], text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
if run.returncode:
    raise SystemExit(run.stdout)
case = None
for line in run.stdout.splitlines():
    if line.startswith("historical case="):
        case = line.split("=")[1]
    if case and line.startswith(("historical ", "ready proof ", "ready preparation ",
                                 "ready installer armed=true ")):
        print(line)
    if line.startswith("historical accepted="):
        case = None
PY
