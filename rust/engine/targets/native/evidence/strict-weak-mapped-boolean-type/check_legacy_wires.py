"""Recompile both historical mapped profiles and check the pinned wire ledger."""
from collections import Counter
import csv
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile

ledger, corpus, producer = map(Path, sys.argv[1:])
with ledger.open(newline="") as stream:
    rows = list(csv.DictReader(stream, delimiter="\t"))
assert len({(row["path"], row["profile"]) for row in rows}) == len(rows) == 604
counts = Counter()
with tempfile.TemporaryDirectory() as name:
    units = Path(name, "input.units")
    wire = Path(name, "artifact.aot")
    for row in rows:
        subject = (corpus / row["path"]).read_bytes()
        assert hashlib.sha1(f"blob {len(subject)}\0".encode() + subject).hexdigest() == row["blob"]
        units.write_bytes(subject.decode().encode("utf-16le"))
        mode = {"rooted": "--mapped", "combined": "--combined-mapped"}[row["profile"]]
        outcome = subprocess.run([producer, mode, units, wire], capture_output=True, text=True, timeout=30)
        if row["outcome"] == "admitted":
            outcome.check_returncode()
            assert not outcome.stderr and wire.stat().st_size == int(row["artifact_bytes"])
            assert hashlib.sha256(wire.read_bytes()).hexdigest() == row["artifact_sha256"]
            wire.unlink()
        else:
            assert row["outcome"] == "profile-metadata"
            assert outcome.returncode == 1 and row["diagnostic"] in outcome.stderr, outcome
            assert not wire.exists()
        counts[row["profile"], row["outcome"]] += 1
assert counts == {
    ("combined", "admitted"): 85, ("combined", "profile-metadata"): 217,
    ("rooted", "admitted"): 24, ("rooted", "profile-metadata"): 278,
}
for (profile, outcome), count in sorted(counts.items()):
    print(profile, outcome, count, sep="\t")
