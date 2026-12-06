"""Compare the combined release diagnostics without comparing minted store tokens."""

import json
from pathlib import Path
import sys

directory = Path(sys.argv[1])
wanted = {"ironhorse_vm", "endo", "ironhorse_combined_history"}
observations = {}
binaries = {}
for label in ("old", "new"):
    artifacts = {}
    with (directory / f"{label}-build.jsonl").open() as manifest:
        for line in manifest:
            item = json.loads(line)
            if item.get("reason") == "compiler-artifact" and item["target"]["name"] in wanted:
                artifacts[item["target"]["name"]] = item["fresh"]
    assert artifacts == dict.fromkeys(wanted, False), (label, artifacts)
    print(f"{label} independent optimized Cargo artifacts: {artifacts}")
    pin, binary = (directory / f"{label}-binary.tsv").read_text().strip().split()
    binaries[label] = binary
    print(f"{label} pin={pin} binary_sha256={binary}")
    log = (directory / f"{label}-release.log").read_text().splitlines()
    assert "3 passed; 0 failed; 1 ignored" in "\n".join(log)
    observations[label] = [line for line in log if line.startswith("combined observation ")]
    assert len(observations[label]) == 1, label
    assert any("maintenance physically removed rows=8" in line for line in log), label
    assert any("lost committed SQLite publish reply; authoritative reopened frontier=3" in line for line in log), label
    for line in log:
        if line.startswith(("cold point object roots", "geometry refusal n=")):
            print(f"{label} {line}")
    million_log = directory / f"{label}-million.log"
    if "--million" in sys.argv[2:]:
        million = million_log.read_text().splitlines()
        assert "1 passed; 0 failed" in "\n".join(million), label
        for line in million:
            if line.startswith(("geometry seed", "cold point object roots", "geometry refusal n=")):
                print(f"{label} {line}")

assert binaries["old"] != binaries["new"]
assert observations["old"] == observations["new"]
print("All small-history outputs, fuel receipts, and first-refusal fields match.")
