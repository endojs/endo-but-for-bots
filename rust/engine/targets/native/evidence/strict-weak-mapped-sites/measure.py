"""Identify the first measured metadata barrier for each pinned subject and profile."""
import csv
import hashlib
import re
import subprocess
import sys
import tempfile
from pathlib import Path


ledger, corpus, producer, output = map(Path, sys.argv[1:])
modes = {"rooted": "--mapped", "combined": "--combined-mapped"}
event = re.compile(r"^metadata-site (Malformed|Incompatible|Limit) (\S+) (\S+)$", re.M)
seen = set()

with tempfile.TemporaryDirectory() as tmp, ledger.open() as original, output.open("w") as result:
    raw = Path(tmp) / "source.utf16le"
    artifact = Path(tmp) / "program.aot"
    writer = csv.writer(result, delimiter="\t", lineterminator="\n")
    writer.writerow(("path", "profile", "outcome", "refusal", "site", "last_opcode"))
    for row in csv.DictReader(original, delimiter="\t"):
        key = (row["path"], row["profile"])
        assert key not in seen
        seen.add(key)
        source = (corpus / row["path"]).read_bytes()
        blob = hashlib.sha1(f"blob {len(source)}\0".encode() + source).hexdigest()
        assert blob == row["blob"]
        units = source.decode("utf8").encode("utf-16le")
        assert 2 * int(row["utf16_units"]) == len(units)
        raw.write_bytes(units)
        artifact.unlink(missing_ok=True)
        run = subprocess.run(
            [producer, modes[row["profile"]], raw, artifact],
            capture_output=True, text=True, timeout=20,
        )
        events = event.findall(run.stderr)
        if row["artifact_sha256"]:
            assert run.returncode == 0 and not events, (key, run.stderr)
            assert hashlib.sha256(artifact.read_bytes()).hexdigest() == row["artifact_sha256"]
            writer.writerow((*key, "admitted", "-", "-", "-"))
            continue

        assert row["outcome"] == "profile-metadata"
        assert run.returncode == 1 and not artifact.exists()
        assert row["diagnostic"] in run.stderr, (key, run.stderr)
        assert len(events) == 1, (key, run.stderr)
        refusal, location, opcode = events[0]
        assert refusal == row["diagnostic"].split(": ")[-1]
        writer.writerow((*key, "metadata", refusal, location, opcode))

assert len(seen) == 604
