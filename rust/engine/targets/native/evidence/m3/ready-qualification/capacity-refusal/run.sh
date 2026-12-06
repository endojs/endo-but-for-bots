#!/usr/bin/env bash
set -euo pipefail

evidence=$(cd "$(dirname "$0")" && pwd -P)
repo=$(git -C "$evidence" rev-parse --show-toplevel)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-ready-capacity.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
git -C "$repo" archive "$(cat "$evidence/../candidate-base.txt")" rust/engine | tar -x -C "$scratch"
cd "$scratch"
python3 -B "$evidence/instrument.py"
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
binary = scratch / "ready-capacity"
command = [
    "rustc", "+1.91.1", "--edition=2021", str(evidence / "probe.rs"),
    "-L", f"dependency={scratch / 'target/debug/deps'}", "-o", str(binary),
]
for name in ("ironhorse_vm", "ironhorse_compile", "ironhorse_snapshot"):
    command.extend(("--extern", f"{name}={libraries[name]}"))
subprocess.run(command, check=True)
run = subprocess.run([binary], text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
if run.returncode:
    raise SystemExit(run.stdout)

for label in ("slot", "chunk"):
    starts = [line for line in run.stdout.splitlines()
              if line.startswith(f"install enter resource={label} ")]
    stops = [line for line in run.stdout.splitlines()
             if line.startswith(f"install leave resource={label} ")]
    quota = "HeapSlots" if label == "slot" else "Heap"
    refused = [line for line in run.stdout.splitlines()
               if line.startswith("refusal ") and f" quota={quota} " in line]
    assert len(starts) == len(stops) == len(refused) == 2
    for before, after, receipt in zip(starts, stops, refused, strict=True):
        start, stop, refusal = [
            dict(token.split("=", 1) for token in row.split() if "=" in token)
            for row in (before, after, receipt)
        ]
        assert all(start[field] == stop[field] == refusal[field]
                   for field in ("floor", "names", "raw", "bytes"))
        assert start["limit"] == refusal["limit"]
        assert stop["refused"] == "true" and refusal["quiescent"] == "false"
        assert int(stop["live"]) - int(start["live"]) == (1 if label == "slot" else 3)
        assert stop["Map.get"] == "true"
        assert stop["WeakMap.get"] == ("false" if label == "slot" else "true")
        assert stop["Intl.__ironhorseDataVersion"] == "false"

for line in run.stdout.splitlines():
    if line.startswith(("reference ", "install ", "trial ", "refusal ", "retry ", "id-control ")):
        print(line)
PY
