"""Recheck the strict variants that passed only on PigIron in the historical comparison."""

import argparse
import csv
import gzip
import hashlib
import io
import subprocess
import tempfile
from pathlib import Path


HISTORICAL = "43958514e62f8bb16cd5cbc5ce27d8340d445b54:rust/engine-trials/conformance/verdicts.tsv.gz"
UPSTREAM = "e345b18db:rust/engine/targets/native/evidence/verdicts.tsv.gz"
SUBJECTS = "f9220daf17498e13d6f8c3b5c5f90f66ffdd7c9802d73b2aac4bd91188503ff3"
HARNESS = "ff7ce1535eb79717718d786a5d8b812138450a58ef0bc2d639c9fe7aaf9042cd"


def historic_rows(blob):
    raw = subprocess.check_output(["git", "show", blob], cwd=Path(__file__).resolve().parent)
    rows = csv.DictReader(io.StringIO(gzip.decompress(raw).decode()), delimiter="\t")
    return {row["path"]: row for row in rows if row["variant"] == "strict"}


def check_files(root, names, expected):
    digest = hashlib.sha256()
    for name in sorted(names):
        sha = hashlib.sha256((root / name).read_bytes()).hexdigest()
        digest.update(f"{name}\t{sha}\n".encode())
    if digest.hexdigest() != expected:
        raise ValueError("Test262 inputs differ from the pinned comparison")


def observe(root, paths, runner, work, locked):
    records = {}
    for start in range(0, len(paths), 20):
        batch = paths[start : start + 20]
        prefix = work / f"{'locked' if locked else 'unlocked'}-{start}"
        expectations = prefix.with_suffix(".expect")
        command = [runner, "--test262-dir", root, "--oracle"]
        if locked:
            command.append("-l")
        command.extend(["--update-expectations", expectations, *(root / name for name in batch)])
        with prefix.with_suffix(".log").open("wb") as log:
            process = subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, timeout=260)
        if process.returncode not in (0, 1):
            raise RuntimeError(f"Test262 runner exited {process.returncode} in batch {start}")
        strict = {}
        for line in expectations.read_text().splitlines():
            if line and not line.startswith("#"):
                name, mode, outcome = line.split(maxsplit=2)
                if mode == "strict":
                    path = "test/" + name
                    if path in strict:
                        raise ValueError(f"duplicate strict observation for {name}")
                    strict[path] = outcome
        if strict.keys() != set(batch):
            raise ValueError(f"strict observations differ from selected files in batch {start}")
        records.update(strict)
    return records


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("runner", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    old = historic_rows(HISTORICAL)
    base = historic_rows(UPSTREAM)
    paths = sorted(p for p, row in old.items() if row["pig-own"] == "passed" and row["iron-own"] != "passed")
    if len(paths) != 317 or old.keys() != base.keys():
        raise ValueError("historical selection changed")
    root = args.corpus.resolve()
    check_files(root, paths, SUBJECTS)
    check_files(root, (p.relative_to(root).as_posix() for p in (root / "harness").rglob("*.js")), HARNESS)
    with tempfile.TemporaryDirectory() as temporary:
        locked, unlocked = (
            observe(root, paths, args.runner.resolve(), Path(temporary), choice)
            for choice in (True, False)
        )
    with args.output.open("w", newline="") as stream:
        table = csv.writer(stream, delimiter="\t", lineterminator="\n")
        table.writerow(("path", "historical_iron_own", "upstream_iron_own", "native_locked", "native_unlocked"))
        for path in paths:
            table.writerow((path, old[path]["iron-own"], base[path]["iron-own"], locked[path], unlocked[path]))


if __name__ == "__main__":
    main()
