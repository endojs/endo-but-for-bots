#!/usr/bin/env python3
"""Verify the pinned blobs, run the native child, and write a per-file ledger."""
import argparse
from collections import Counter
import csv
import hashlib
import io
from pathlib import Path
import subprocess
import tarfile
import tempfile


def git_blob(contents):
    header = f"blob {len(contents)}\0".encode("ascii")
    return hashlib.sha1(header + contents).hexdigest()


def read_rows(archive, path):
    with archive.extractfile(path) as raw, io.TextIOWrapper(raw, encoding="utf-8") as text:
        return list(csv.DictReader(text, delimiter="\t"))


def run(binary, operation, setup, subject, includes=""):
    process = subprocess.run(
        [binary, operation, setup, subject, includes],
        text=True,
        capture_output=True,
        timeout=30,
        check=True,
    )
    assert not process.stderr, process.stderr
    return process.stdout.rstrip("\n").split("\t", 5)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("inventory", "corpus", "binary", "out"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    with tarfile.open(args.inventory) as archive:
        subjects = read_rows(archive, "new.tsv")
        harness = read_rows(archive, "harness-blobs.tsv")
    assert len({r["path"] for r in subjects}) == len(subjects) == 302
    assert len({r["path"] for r in harness}) == len(harness) == 5
    assert all(r["negative"] == "-" for r in subjects)

    harness_by_path = {}
    for row in harness:
        path = row["path"]
        contents = (args.corpus / path).read_bytes()
        if git_blob(contents) == row["blob"]:
            harness_by_path[path] = contents

    args.out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        setups = {}
        for includes in sorted({r["includes"] for r in subjects}):
            paths = ["harness/sta.js", "harness/assert.js"]
            paths += [f"harness/{name}" for name in includes.split(",") if name]
            if all(path in harness_by_path for path in paths):
                setup = Path(temp, f"setup-{len(setups)}.js")
                setup.write_bytes(
                    b"\n;\n".join(harness_by_path[path] for path in paths)
                    + b"\n;\nvoid 0;\n"
                )
                setups[includes] = setup

        rows = []
        for row in sorted(subjects, key=lambda r: r["path"]):
            path, expected, includes = (row[key] for key in ("path", "blob", "includes"))
            subject = args.corpus / path
            actual = git_blob(subject.read_bytes())
            assert actual == expected, (path, actual, expected)
            setup = setups.get(includes, "-")
            rows.append([path, expected, includes, *run(args.binary, "subject", setup, subject, includes)])
        sample = args.corpus / "test/built-ins/WeakMap/prototype/get/returns-undefined-with-object-key.js"
        controls = [
            ["assertion-control", *run(args.binary, "assertion-control", setups[""], sample)],
            ["no-grant", *run(args.binary, "no-grant", setups[""], sample)],
        ]
        assert [r[1] for r in controls] == ["guest-test262-error", "grant-refusal"], controls
    fields = ("outcome", "raw", "whole", "dispatched", "gross_raw", "diagnostic")
    for filename, headers, records in [
        ("subjects.tsv", ("path", "blob", "includes", *fields), rows),
        ("controls.tsv", ("control", *fields), controls),
    ]:
        with (args.out / filename).open("w", encoding="utf-8", newline="") as output:
            writer = csv.writer(output, delimiter="\t", lineterminator="\n")
            writer.writerow(headers)
            writer.writerows(records)
    print(Counter(r[3] for r in rows))


if __name__ == "__main__":
    main()
