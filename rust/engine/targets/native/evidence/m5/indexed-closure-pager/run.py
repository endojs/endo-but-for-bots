#!/usr/bin/env python3
"""Measure one native SQLite writer connection per cold object-Map probe."""

import argparse
from collections import Counter
from contextlib import closing, redirect_stdout
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import sqlite3
import subprocess
import sys

BASE = "541abc303d96f09ea3c7446183e76305d7b62ae9"
SIZES = (1024, 1_000_000)
COUNTERS = ("hit", "miss", "write", "spill")
PHASES = ("open-metadata", "attach", "validate-attach", "delivery",
          "validate-point", "publication", "detach-close")
SQLITE_FILES = (".sqlite", ".sqlite-wal", ".sqlite-journal")
STAGE = re.compile(r"closure phase stage=([\w-]+) frontier=(\d+) .*")


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def parts(db):
    return {ext: digest(path) for ext in SQLITE_FILES
            if (path := db.with_suffix(ext)).exists()}


def copy_closed(source, target):
    # A clean close leaves no required WAL or rollback journal. Fail closed
    # rather than inadvertently measuring a different or recovering history.
    assert set(parts(source)) == {".sqlite"}
    assert not source.with_suffix(".sqlite-shm").exists()
    shutil.copyfile(source, target)
    assert parts(source) == parts(target)


def publication_metadata(db):
    # Audit after the measured child exits. Both commits get a fresh random
    # 16-byte token; the rest of the publication metadata must match.
    uri = db.resolve().as_uri() + "?mode=ro&immutable=1"
    with closing(sqlite3.connect(uri, uri=True)) as conn:
        rows = dict(conn.execute("SELECT key, value FROM meta"))
    token = rows["manifest"][-16:]
    assert len(token) == 16 and any(token)
    return token, {key: value.replace(token, bytes(16)) for key, value in rows.items()}


def trace(log, begin, end):
    phases = {
        phase: {
            "pager": dict.fromkeys(COUNTERS, 0),
            "vfs": {},
        }
        for phase in (PHASES if begin != end else (*PHASES[:3], PHASES[-1]))
    }
    boundaries = [("before-attach", begin), ("attach", begin), ("validate-attach", begin)]
    if begin != end:
        boundaries.extend((stage, end) for stage in ("map", "validate-point", "publish"))
    boundaries.append(("release", end))
    totals = Counter()
    status = None
    retired = Counter()
    retirements = 0
    finished = False
    position = sequence = 0
    for line in log.splitlines():
        if match := STAGE.fullmatch(line):
            assert (match[1], int(match[2])) == boundaries[position], line
            position += 1
            continue
        if not line.startswith("PG1 "):
            continue
        assert not finished and position < len(phases), line
        data = phases[tuple(phases)[position]]
        match line.split()[1:]:
            case ["status", *values]:
                assert status is None and position == len(phases) - 1, line
                status = dict(zip(COUNTERS, map(int, values), strict=True))
                # SQLite can retire a pager during connection setup. The
                # active status snapshot excludes its lifetime counters.
                at_close = {counter: status[counter] + retired[counter]
                            for counter in COUNTERS}
                assert at_close == data_sum(phases), (at_close, data_sum(phases))
            case ["count", seen]:
                assert status is not None and int(seen) == sequence, line
                finished = True
            case [event, *fields, seen]:
                assert int(seen) == sequence, line
                sequence += 1
                if event == "pager":
                    counter, value = fields
                    assert counter in COUNTERS and int(value) >= 0, line
                    data["pager"][counter] += int(value)
                    totals[counter] += int(value)
                elif event == "vfs":
                    file, operation, length = fields
                    assert file in ("main", "wal", "journal", "other"), line
                    assert operation in ("read", "write", "sync"), line
                    assert (int(length) == 0) == (operation == "sync"), line
                    requests = data["vfs"].setdefault(f"{file}.{operation}", [0, 0])
                    requests[0] += 1
                    requests[1] += int(length)
                elif event == "retired":
                    retirements += 1
                    retired.update(dict(zip(COUNTERS, map(int, fields), strict=True)))
                else:
                    raise ValueError(line)
            case _:
                raise ValueError(line)
    assert finished and retirements > 0 and position == len(boundaries)
    assert status["hit"] > 0 and status["miss"] > 0
    assert retired == {counter: totals[counter] for counter in COUNTERS}
    if begin != end:
        assert phases["delivery"]["pager"]["hit"] > 0
        assert phases["publication"]["pager"]["write"] > 0
    else:
        assert retired["write"] == retired["spill"] == 0
        assert all(not key.endswith((".write", ".sync"))
                   for data in phases.values() for key in data["vfs"])
    return {"phases": phases, "closeEntry": status, "throughClose": retired,
            "traceEvents": sequence, "retiredPagers": retirements}


def data_sum(phases):
    return {counter: sum(data["pager"][counter] for data in phases.values())
            for counter in COUNTERS}


def application(log):
    return "\n".join(line for line in log.splitlines() if not line.startswith("PG1 "))


def review_pair(control, observed, begin, end):
    assert "PG1" not in control
    # The process stdout is otherwise byte-for-byte identical, including its
    # verified profile, effects, counters, fuel receipts and manifest hashes.
    assert application(control) == application(observed)
    return trace(observed, begin, end)


def run(args):
    source, work, producer, control, observed = (
        getattr(args, key).resolve() for key in ("source", "out", "producer", "control", "observed")
    )
    native = source / "rust/engine/targets/native"
    fixture = native / "fixtures/native-aot-indexed-closure-objects"
    sys.path.insert(0, str(fixture))
    witness = runpy.run_path(str(fixture / "run.py"))
    closure, trial = witness["closure"], witness["trial"]
    expected = json.loads((fixture / "expected.json").read_text())
    work.mkdir()
    atoms = work / "atoms"
    atoms.mkdir()
    combined = trial["prepare"](atoms, producer, trial["frozen_json"]("combined-inputs.json"))
    binding = closure["prepare"](atoms, producer)
    object_binding = closure["prepare"](
        atoms, producer, fixture=fixture, drivers=witness["FILL_DRIVERS"],
        binding_file="indexed-closure-object-bindings.bin",
    )
    summary = {"base": BASE, "binaries": {path.name: digest(path)
                                        for path in (producer, control, observed)},
               "runs": {}}
    assert summary["binaries"][control.name] != summary["binaries"][observed.name]

    def execute(binary, db, size, begin, end, label, observe=False):
        env = dict(os.environ, RUST_MIN_STACK="33554432")
        env.pop("IH_PG1_CHILD", None)
        if observe:
            env["IH_PG1_CHILD"] = "1"
        command = [binary, db, atoms, "fulfill", str(begin), str(end), combined,
                   "indexed-closure", binding, str(size), "objects", object_binding]
        log = work / f"{size}-{label}.log"
        print(f"Running {size} {label}", flush=True)
        with log.open("wb") as output:
            subprocess.run(command, env=env, stdout=output, stderr=subprocess.STDOUT, check=True)
        return log.read_text()

    for size in SIZES:
        primary = work / f"{size}-control.sqlite"
        duplicate = work / f"{size}-observed.sqlite"
        seed = execute(control, primary, size, 0, 0, "seed")
        assert "PG1" not in seed
        # The observed binary must be silent and match the ordinary binary
        # when the observer switch is absent.
        copy_closed(primary, duplicate)
        disabled = execute(observed, duplicate, size, 0, 0, "disabled")
        assert "PG1" not in disabled and parts(duplicate) == parts(primary)
        states = {}
        for label, begin, end in (("empty", 0, 0), ("first", 0, 1), ("second", 1, 2)):
            copy_closed(primary, duplicate)
            before = parts(primary)
            clean = execute(control, primary, size, begin, end, f"{label}-control")
            traced = execute(observed, duplicate, size, begin, end, f"{label}-observed", True)
            metrics = review_pair(clean, traced, begin, end)
            if label == "empty":
                assert disabled == clean
            after = parts(primary)
            observed_after = parts(duplicate)
            if begin == end:
                assert observed_after == before
            else:
                control_token, control_meta = publication_metadata(primary)
                observed_token, observed_meta = publication_metadata(duplicate)
                assert control_token != observed_token
                assert control_meta == observed_meta
            point = closure["point_trace"](clean, end, end - begin)
            closure["phase_trace"](clean, begin, end, point)
            effect_lines = [match for line in clean.splitlines()
                            if (match := trial["DELIVERY"].fullmatch(line))]
            assert len(effect_lines) == end - begin
            effect = None
            if effect_lines:
                fields = effect_lines[0].groups()
                name, raw, whole, remaining, dispatches, effects, frontier, *_ = fields
                assert name == "closureObserve" and int(frontier) == end
                assert json.loads(effects) == expected["effects"][begin]
                effect = [name, *map(int, (raw, whole, remaining, dispatches)),
                          json.loads(effects), int(frontier)]
                if size != SIZES[0]:
                    assert effect == summary["runs"][str(SIZES[0])][label]["delivery"]
                for suffix in ("reads", "pages"):
                    part = f".{begin}-{end}.{suffix}"
                    assert digest(primary.with_suffix(part)) == digest(duplicate.with_suffix(part))
            else:
                assert before == after, "empty attach mutated the history"
            states[label] = {"before": before, "controlAfter": after, "observedAfter": observed_after,
                             "delivery": effect, **metrics}
        with (work / f"{size}-inventory.log").open("w") as audit, redirect_stdout(audit):
            closure["read_durable_points"](primary, size, expected["effects"], point,
                                           scalar_fill=False)
            witness["check_store"](primary, size, sparse_wake=True)
            closure["read_durable_points"](duplicate, size, expected["effects"], point,
                                           scalar_fill=False)
            witness["check_store"](duplicate, size, sparse_wake=True)
        primary.unlink()
        duplicate.unlink()
        summary["runs"][str(size)] = states
        summary["logs"] = {log.name: digest(log) for log in sorted(work.glob("*.log"))}
        (work / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")


def verify(work):
    summary = json.loads((work / "summary.json").read_text())
    assert summary["base"] == BASE
    assert summary["logs"] == {log.name: digest(log) for log in sorted(work.glob("*.log"))}
    for size in SIZES:
        for label, begin, end in (("empty", 0, 0), ("first", 0, 1), ("second", 1, 2)):
            control = (work / f"{size}-{label}-control.log").read_text()
            observed = (work / f"{size}-{label}-observed.log").read_text()
            measured = review_pair(control, observed, begin, end)
            saved = summary["runs"][str(size)][label]
            assert measured == {field: saved[field] for field in measured}
            if label == "empty":
                assert (work / f"{size}-disabled.log").read_text() == control
            if size != SIZES[0]:
                assert saved["delivery"] == summary["runs"][str(SIZES[0])][label]["delivery"]
    print("verified six matched native SQLite pager observations")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--verify", action="store_true")
    for argument in ("source", "producer", "control", "observed"):
        parser.add_argument(f"--{argument}", type=Path)
    args = parser.parse_args()
    if args.verify:
        verify(args.out)
    else:
        if not all(getattr(args, field) for field in ("source", "producer", "control", "observed")):
            parser.error("running requires --source, --producer, --control and --observed")
        run(args)
