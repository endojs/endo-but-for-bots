"""Compare the pinned combined sweep and exercise its newly admitted subjects."""
import argparse
from collections import Counter
import csv
import hashlib
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import tarfile

parser = argparse.ArgumentParser(description=__doc__)
for key in ("baseline", "inventory", "corpus", "binary", "consumer", "first_sites", "out"):
    parser.add_argument(key, type=Path)
args = parser.parse_args()
helpers = runpy.run_path(str(args.baseline / "run.py"))
assert hashlib.sha256(args.inventory.read_bytes()).hexdigest() == (
    "32fbc751d20c47ff49cf84287d7f832465239246c46a35e754ecd531de5291ca"
)
args.out.mkdir()
subprocess.run(
    ["python3", "-B", args.baseline / "run.py", args.inventory, args.corpus, args.binary, args.out],
    check=True,
)
for name in ("subjects.tsv", "controls.tsv"):
    assert (args.baseline / name).read_bytes() == (args.out / name).read_bytes(), name


def read(path):
    with path.open(newline="") as stream:
        return list(csv.DictReader(stream, delimiter="\t"))


first = {row["path"]: row for row in read(args.first_sites) if row["profile"] == "combined"}
assert len(first) == 302
rows = read(args.out / "subjects.tsv")
assert Counter(row["outcome"] for row in rows) == {
    "pass": 63, "guest-other-throw": 18, "delivery": 4, "subject-metadata": 217,
}
with tarfile.open(args.inventory) as archive:
    harness = helpers["read_rows"](archive, "harness-blobs.tsv")
    pinned = helpers["read_rows"](archive, "new.tsv")
assert [(r["path"], r["blob"]) for r in rows] == sorted((r["path"], r["blob"]) for r in pinned)
harness_files = {}
for row in harness:
    data = (args.corpus / row["path"]).read_bytes()
    if helpers["git_blob"](data) == row["blob"]:
        harness_files[row["path"]] = data

def run_pair(operation, setup, subject, includes=""):
    with tempfile.TemporaryDirectory() as packet:
        env = dict(os.environ, IH_BOOLEAN_TYPE_PACKET=packet)
        result = subprocess.run(
            [args.binary, operation, setup, subject, includes],
            capture_output=True, text=True, timeout=30, check=True, env=env,
        )
        assert not result.stderr, result.stderr
        output = result.stdout.rstrip("\n").split("\t", 6)
        if output[0] in ("harness-execution", "harness-compile", "child-setup",
                         "unverified-harness"):
            return output
        replay = subprocess.run(
            [args.consumer, packet], capture_output=True, text=True, timeout=30, check=True,
        )
        assert not replay.stderr and replay.stdout == result.stdout, (operation, subject, replay, result)
        return output


fallback = "test/built-ins/WeakMap/prototype/get/returns-undefined-with-object-key.js"
with tempfile.TemporaryDirectory() as tmp:
    assert len(harness_files) == len(harness) == 5
    setups = {}
    for includes in sorted({row["includes"] for row in rows}):
        paths = ["harness/sta.js", "harness/assert.js"]
        paths.extend(f"harness/{name}" for name in includes.split(",") if name)
        if all(path in harness_files for path in paths):
            setup = Path(tmp, f"setup-{len(setups)}.js")
            setup.write_bytes(b"\n;\n".join(harness_files[path] for path in paths) + b"\n;\nvoid 0;\n")
            setups[includes] = setup

    candidate_rows = []
    throws = []
    for row in rows:
        subject, includes = row["path"], row["includes"]
        if row["outcome"] != "subject-metadata":
            assert first[subject]["outcome"] == "admitted"
            continue
        assert first[subject]["outcome"] == "metadata"
        subject_file = args.corpus / subject
        assert helpers["git_blob"](subject_file.read_bytes()) == row["blob"]
        admitted = helpers["run"](args.binary, "boolean-type-admission", "-", subject_file, includes)
        if admitted[0] == "admitted":
            assert len(admitted) == 2 and len(admitted[1]) == 64
            if includes in setups:
                report = run_pair("boolean-type-subject", setups[includes], subject_file, includes)
                if len(report) == 6 and report[0] == "delivery":
                    report.append(admitted[1])
                assert len(report) == 7 and report[-1] == admitted[1], (subject, report)
                if report[0].startswith("guest-"):
                    fields = helpers["run"](
                        args.binary, "boolean-type-diagnostic", setups[includes], subject_file,
                        includes, extra=4,
                    )
                    assert len(fields) == 10 and fields[0] == report[0], (subject, fields)
                    assert fields[6] == admitted[1]
                    details = helpers["decode_diagnostic"](fields[7:])
                    throws.append([subject, row["blob"], *[v if v is not None else "-" for v in details]])
            else:
                report = ["unverified-harness", "-", "-", "-", "-", "exact include unavailable", admitted[1]]
        else:
            assert admitted[0] == "subject-metadata" and len(admitted) == 6, (subject, admitted)
            report = ["metadata", *admitted[1:], "-"]
        candidate_rows.append([subject, row["blob"], includes, row["diagnostic"],
                               first[subject]["last_opcode"], *report])

    controls = []
    for name, outcome in (("value-control", "pass"), ("assertion-control", "guest-test262-error"),
                          ("no-grant", "grant-refusal")):
        report = run_pair(f"boolean-type-{name}", setups[""], args.corpus / fallback)
        assert report[0] == outcome, (name, report)
        controls.append([name, *report])

fields = ("outcome", "raw", "whole", "dispatched", "gross_raw", "diagnostic", "artifact_sha256")
for name, headers, records in (
    ("growth.tsv", ("path", "blob", "includes", "baseline_refusal", "baseline_opcode", *fields),
     candidate_rows),
    ("growth-controls.tsv", ("control", *fields), controls),
    ("growth-throws.tsv", ("path", "blob", "constructor", "name", "message"), throws),
    ("harness.tsv", ("path", "blob"), sorted((r["path"], r["blob"]) for r in harness)),
):
    with (args.out / name).open("w", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
        writer.writerow(headers)
        writer.writerows(records)
print(Counter(row[5] for row in candidate_rows))
