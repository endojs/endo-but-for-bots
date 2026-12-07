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


def run(binary, operation, setup, subject, includes="", extra=0):
    process = subprocess.run(
        [binary, operation, setup, subject, includes],
        text=True,
        capture_output=True,
        timeout=30,
        check=True,
    )
    assert not process.stderr, process.stderr
    return process.stdout.rstrip("\n").split("\t", 5 + extra)


def read_admitted(path):
    with path.open(encoding="utf-8", newline="") as source:
        rows = list(csv.DictReader(source, delimiter="\t"))
    assert len(rows) == 604
    selected = [row for row in rows if row["profile"] == "rooted"
                and row["outcome"] == "admitted"]
    admitted = {row["path"]: row for row in selected}
    assert len(admitted) == len(selected) == 24
    return admitted


def decode_diagnostic(values):
    return [None if value == "-" else bytes.fromhex(value).decode() for value in values]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("inventory", "corpus", "binary", "out"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--rooted-admission", type=Path, help="pinned dual-profile admission ledger")
    parser.add_argument("--diagnose-combined", action="store_true", help="replay classified combined guest throws")
    args = parser.parse_args()
    admitted = read_admitted(args.rooted_admission) if args.rooted_admission else {}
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
        rooted = []
        diagnostics = []
        for row in sorted(subjects, key=lambda r: r["path"]):
            path, expected, includes = (row[key] for key in ("path", "blob", "includes"))
            subject = args.corpus / path
            actual = git_blob(subject.read_bytes())
            assert actual == expected, (path, actual, expected)
            setup = setups.get(includes, "-")
            combined = run(args.binary, "subject", setup, subject, includes)
            rows.append([path, expected, includes, *combined])
            details = []
            if args.diagnose_combined and combined[0].startswith("guest-"):
                observed = run(args.binary, "diagnostic", setup, subject, includes, extra=3)
                assert len(observed) == 9 and observed[0] == combined[0], (path, observed)
                details = decode_diagnostic(observed[6:])
                diagnostics.append([path, expected, *details])
            if path in admitted:
                record = admitted[path]
                assert (record["blob"], record["includes"]) == (expected, includes)
                assert setup != "-", path
                observed = run(args.binary, "rooted-subject", setup, subject, includes, extra=1)
                assert len(observed) == 7, (path, observed)
                assert observed[-1] == record["artifact_sha256"], (path, observed)
                assert observed[0] == combined[0], (path, observed, combined)
                if details:
                    replay = run(args.binary, "rooted-diagnostic", setup, subject, includes, extra=4)
                    assert len(replay) == 10, (path, replay)
                    assert replay[0] == observed[0] and replay[6] == observed[6], (path, replay)
                    assert decode_diagnostic(replay[7:]) == details, (path, replay, details)
                rooted.append([path, expected, includes, *observed, combined[0],
                               *(details or ["-"] * 3)])
        assert len(rooted) == len(admitted)
        if args.diagnose_combined:
            assert len(diagnostics) == 18
        sample = args.corpus / "test/built-ins/WeakMap/prototype/get/returns-undefined-with-object-key.js"
        controls = [
            ["assertion-control", *run(args.binary, "assertion-control", setups[""], sample)],
            ["no-grant", *run(args.binary, "no-grant", setups[""], sample)],
        ]
        assert [r[1] for r in controls] == ["guest-test262-error", "grant-refusal"], controls
        if admitted:
            rooted_controls = [
                [name, *run(args.binary, f"rooted-{name}", setups[""], sample, extra=1)]
                for name in ("assertion-control", "no-grant")
            ]
            assert [row[1] for row in rooted_controls] == [
                "guest-test262-error", "grant-refusal",
            ], rooted_controls
            sample_path = sample.relative_to(args.corpus).as_posix()
            assert rooted_controls[1][-1] == admitted[sample_path]["artifact_sha256"]
            shape = run(args.binary, "rooted-driver-shape-control", setups[""], sample)
            assert shape == ["child-setup", "-", "-", "-", "-", "driver-metadata: Incompatible"], shape
            rooted_controls.append(["driver-shape-control", *shape, "-"])

        if args.diagnose_combined:
            diagnostic_controls = []
            expected_errors = {
                "function": ("EvalError", "source not admitted"),
                "host": ("ReferenceError", "get $262: undefined variable"),
                "locked-map": ("TypeError", "set set: not writable"),
                "locked-set": ("TypeError", "set add: not writable"),
                "symbol": ("TypeError", "key: not an object"),
            }
            for name, (kind, message) in expected_errors.items():
                observed = run(args.binary, f"diagnostic-{name}-control", setups[""], sample, extra=3)
                assert len(observed) == 9 and observed[0] == "guest-other-throw", (name, observed)
                detail = decode_diagnostic(observed[6:])
                assert detail == [kind, kind, message], (name, detail)
                diagnostic_controls.append([name, *detail])

    fields = ("outcome", "raw", "whole", "dispatched", "gross_raw", "diagnostic")
    outputs = [
        ("subjects.tsv", ("path", "blob", "includes", *fields), rows),
        ("controls.tsv", ("control", *fields), controls),
    ]
    if admitted:
        outputs.extend([
            ("rooted-subjects.tsv",
             ("path", "blob", "includes", *fields, "artifact_sha256", "combined_outcome",
              "constructor", "name", "message"), rooted),
            ("rooted-controls.tsv", ("control", *fields, "artifact_sha256"), rooted_controls),
        ])
    if args.diagnose_combined:
        details = ("constructor", "name", "message")
        outputs.extend([
            ("combined-throws.tsv", ("path", "blob", *details), diagnostics),
            ("diagnostic-controls.tsv", ("control", *details), diagnostic_controls),
        ])
    for filename, headers, records in outputs:
        with (args.out / filename).open("w", encoding="utf-8", newline="") as output:
            writer = csv.writer(output, delimiter="\t", lineterminator="\n")
            writer.writerow(headers)
            writer.writerows(records)
    print(Counter(r[3] for r in rows))


if __name__ == "__main__":
    main()
