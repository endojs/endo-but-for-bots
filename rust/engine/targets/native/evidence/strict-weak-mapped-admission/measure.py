#!/usr/bin/env python3
"""Measure strict context-1 admission and retain the exact upstream roster."""
import argparse
import csv
import hashlib
import io
import json
from pathlib import Path
import subprocess
import tarfile
import tempfile

PROFILES = {
    "rooted": ("--mapped", "IH-AOT-ROOTED-1"),
    "combined": ("--combined-mapped", "IH-AOT-COMBINED-1"),
}


def load_rows(archive, path):
    with archive.extractfile(path) as raw, io.TextIOWrapper(raw, encoding="utf-8") as text:
        return list(csv.DictReader(text, delimiter="\t"))


def blob_id(data):
    return hashlib.sha1(f"blob {len(data)}\0".encode("ascii") + data).hexdigest()


def measure(source, directory, producer, catalog, profile, mode, label):
    raw, wire = directory / "source.utf16le", directory / "output.aot"
    raw.write_bytes(source)
    wire.unlink(missing_ok=True)
    args = [producer, mode, raw, wire]
    result = subprocess.run(args, capture_output=True, text=True, timeout=20)
    if result.returncode == 1:
        diagnostic = result.stderr.strip().removeprefix("ih_aot_rooted_compile: ")
        if diagnostic.startswith("source exceeds "):
            stage = "source-limit"
        elif diagnostic.startswith("strict Script rejected: "):
            stage = "strict-script"
        elif " rejected compiler output: " in diagnostic:
            stage = "profile-metadata"
        elif " rejected artifact: " in diagnostic:
            stage = "artifact-verifier"
        else:
            raise ValueError(result.stderr)
        assert not wire.exists()
        return stage, "", "", diagnostic
    result.check_returncode()
    contents = wire.read_bytes()
    identity = hashlib.sha256(contents).hexdigest()
    assert json.loads(result.stdout) == {
        "source_utf16le_hex": source.hex(),
        "artifact_sha256": identity,
        "entry": 0,
        "context": 1,
        "verifier_profile": label,
    }
    args = [catalog, profile, raw, wire, identity]
    result = subprocess.run(args, capture_output=True, text=True, timeout=20)
    if result.returncode == 1:
        return "catalog-refusal", identity, len(contents), result.stderr.strip()
    result.check_returncode()
    return "admitted", identity, len(contents), "-"


def emit(path, headers, rows):
    with path.open("w", encoding="utf-8", newline="") as output:
        writer = csv.writer(output, delimiter="\t", lineterminator="\n")
        writer.writerow(headers)
        writer.writerows(rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("inventory", "corpus", "producer", "catalog", "out"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    with tarfile.open(args.inventory) as archive:
        subjects = load_rows(archive, "new.tsv")
        previous = load_rows(archive, "old.tsv")
        harness = load_rows(archive, "harness-blobs.tsv")
    assert len({row["path"] for row in subjects}) == len(subjects) == 302
    assert {(r["path"], r["blob"]) for r in subjects} == {
        (r["path"], r["blob"]) for r in previous
    }
    assert len({row["path"] for row in harness}) == len(harness) == 5
    harness_rows = []
    harness_bytes = {}
    for row in harness:
        path, expected = row["path"], row["blob"]
        data = (args.corpus / path).read_bytes()
        actual = blob_id(data)
        harness_rows.append((path, expected, actual, actual == expected))
        if actual == expected:
            harness_bytes[path] = data
    emit(args.out / "harness-blobs.tsv", ("path", "expected", "actual", "match"), harness_rows)
    assert all(row["negative"] == "-" and "async" not in row["flags"] for row in subjects)

    results = []
    harness_results = []
    with tempfile.TemporaryDirectory() as temp:
        directory = Path(temp)
        for profile, (mode, label) in PROFILES.items():
            control = measure("0;".encode("utf-16le"), directory, args.producer, args.catalog,
                              profile, mode, label)
            assert control[0] == "admitted", (profile, control)
        for row in sorted(subjects, key=lambda row: row["path"]):
            path, expected = row["path"], row["blob"]
            data = (args.corpus / path).read_bytes()
            actual = blob_id(data)
            assert actual == expected, (path, actual, expected)
            source = data.decode("utf-8").encode("utf-16le")
            for profile, (mode, label) in PROFILES.items():
                result = measure(source, directory, args.producer, args.catalog, profile, mode, label)
                results.append((path, expected, row["includes"], len(source) // 2, profile, *result))
        for include_set in sorted({row["includes"] for row in subjects}):
            paths = ["harness/sta.js", "harness/assert.js"]
            paths.extend(f"harness/{name}" for name in include_set.split(",") if name)
            for profile, (mode, label) in PROFILES.items():
                if all(path in harness_bytes for path in paths):
                    data = b"\n;\n".join(harness_bytes[path] for path in paths) + b"\n;\nvoid 0;\n"
                    source = data.decode("utf-8").encode("utf-16le")
                    result = measure(source, directory, args.producer, args.catalog,
                                     profile, mode, label)
                    units = len(source) // 2
                else:
                    result = ("unverified-harness", "", "", "-")
                    units = ""
                harness_results.append((include_set, len([r for r in subjects if r["includes"] == include_set]),
                                        units, profile, *result))
    tail = ("utf16_units", "profile", "outcome", "artifact_sha256", "artifact_bytes", "diagnostic")
    emit(args.out / "subjects.tsv", ("path", "blob", "includes", *tail), results)
    emit(args.out / "harness-mapped.tsv", ("includes", "subjects", *tail), harness_results)


if __name__ == "__main__":
    main()
