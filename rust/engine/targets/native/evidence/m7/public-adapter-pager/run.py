#!/usr/bin/env python3
"""Measure the public adapter's final object-key lookup from a closed combined history."""
import argparse
from collections import Counter
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import tempfile
import subprocess

COUNTERS = ("hit", "miss", "write", "spill")
SIZES = (1024, 1_000_000)
SHAPES = ("fulfill", "reject")
TEST = "scale::public_pager_window"


def scan_trace(log, point):
    stages = ["begin", "opened", "attached", "validated"]
    if point:
        stages += ["delivered", "published", "checked"]
    stages += ["detached", "closed"]
    data = {stage: {"pager": Counter(), "vfs": {}} for stage in stages[:-1]}
    total = Counter()
    retired = Counter()
    stage = -1
    serial = snapshots = closed = 0
    for line in log.splitlines():
        line = line.removeprefix(f"test {TEST} ... ")
        if line.startswith("WINDOW "):
            stage += 1
            assert line == "WINDOW " + stages[stage], line
            continue
        if not line.startswith("PG1 "):
            continue
        assert 0 <= stage < len(data) and not closed
        sample = data[stages[stage]]
        event, *fields = line.split()[1:]
        if event == "status":
            assert stages[stage] == "detached" and not snapshots
            snapshots += 1
            assert dict(zip(COUNTERS, map(int, fields), strict=True)) == {
                k: total[k] - retired[k] for k in COUNTERS}
            continue
        if event == "count":
            assert snapshots == 1 and int(fields[0]) == serial
            closed += 1
            continue
        assert int(fields.pop()) == serial
        serial += 1
        if event == "pager":
            kind, n = fields
            assert kind in COUNTERS and int(n) >= 0
            sample["pager"][kind] += int(n)
            total[kind] += int(n)
        elif event == "retired":
            retired.update(dict(zip(COUNTERS, map(int, fields), strict=True)))
        elif event == "vfs":
            name, op, n = fields
            assert name in ("main", "wal", "journal", "other")
            assert op in ("read", "write", "sync") and ((op == "sync") == (int(n) == 0))
            count = sample["vfs"].setdefault(name + "." + op, [0, 0])
            count[0] += 1
            count[1] += int(n)
        else:
            raise ValueError(line)
    assert closed == snapshots == 1 and stage == len(stages) - 1
    assert retired == total and total["hit"] > 0 and total["miss"] > 0
    if point:
        assert data["validated"]["pager"]["hit"] > 0 and data["delivered"]["pager"]["write"] > 0
    else:
        assert total["write"] == total["spill"] == 0
        assert not any(k.endswith((".write", ".sync")) for s in data.values() for k in s["vfs"])
    return {"total": {k: total[k] for k in COUNTERS}, "betweenMarkers": data, "events": serial}


def verdict(log):
    assert re.search(r"test result: ok\. 1 passed; 0 failed;", log)
    return [s for s in log.splitlines() if s.startswith(("RESULT ", "READS ", "WINDOW "))]


def invoke(binary, test, env, path, ignored=True):
    with gzip.open(path, "wb", compresslevel=5) as output:
        args = [str(binary), "--exact", test, "--nocapture", "--test-threads=1"]
        if ignored:
            args.append("--ignored")
        result = subprocess.run(args, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        output.write(result.stdout)
    result.check_returncode()
    return result.stdout.decode()


def evaluate(output):
    rows = {}
    for size in SIZES:
        for shape in SHAPES:
            group = f"{size}-{shape}"
            baseline = gzip.open(output / f"{group}-prepare.log.gz", "rt").read()
            assert "test result: ok. 1 passed; 0 failed;" in baseline
            ref, = re.findall(r"public suffix live=\d+ frontier=(\d+) .*? probe=(\d+)/(\d+)", baseline)
            for arm in ("empty", "point"):
                name = f"{group}-{arm}"
                logs = {label: gzip.open(output / f"{name}-{label}.log.gz", "rt").read()
                        for label in ("control", "observed")}
                assert verdict(logs["control"]) == verdict(logs["observed"])
                assert "PG1 " not in logs["control"]
                if arm == "point":
                    got, = re.findall(r"RESULT profile=[a-f0-9]+ frontier=(\d+) raw=(\d+) whole=(\d+)", logs["observed"])
                    assert got == ref
                rows[name] = scan_trace(logs["observed"], arm == "point")
    return rows


def measure(build, output):
    source = build / "src/rust/engine/targets/native/evidence/m5/indexed-closure-pager/run.py"
    helpers = runpy.run_path(str(source))
    seeds = Path(tempfile.mkdtemp(prefix="windows-", dir=build))
    env = dict(os.environ, RUST_MIN_STACK="33554432")
    for name in ("IH_PG1_CHILD", "IH_WINDOW_SAVE"):
        env.pop(name, None)
    fingerprints = {}
    for size in SIZES:
        for shape in SHAPES:
            group = f"{size}-{shape}"
            seed = seeds / "seed.sqlite"
            geometry = "1024" if size == 1024 else "million"
            variant = ("scale::public_authorized_child_group" if shape == "fulfill" else
                       "scale::rejection::public_authorized_child_rejected_await")
            print("Preparing", group, flush=True)
            invoke(build / "control", f"{variant}_preserves_{geometry}_live_values",
                   dict(env, IH_WINDOW_SAVE=str(seed)), output / f"{group}-prepare.log.gz", size != 1024)
            fingerprints[group] = helpers["parts"](seed)
            for arm in ("empty", "point"):
                outcomes = []
                for label in ("control", "observed"):
                    db = seeds / "window.sqlite"
                    helpers["copy_closed"](seed, db)
                    child = dict(env, IH_WINDOW_DATABASE=str(db), IH_WINDOW_SHAPE=shape,
                                 IH_WINDOW_SIZE=str(size), IH_WINDOW_OPERATION=arm)
                    if label == "observed":
                        child["IH_PG1_CHILD"] = "1"
                    invoke(build / label, TEST, child, output / f"{group}-{arm}-{label}.log.gz")
                    if arm == "empty":
                        assert helpers["parts"](db) == fingerprints[group]
                    else:
                        outcomes.append(helpers["publication_metadata"](db))
                    db.unlink()
                if arm == "point":
                    assert outcomes[0][0] != outcomes[1][0] and outcomes[0][1] == outcomes[1][1]
            seed.unlink()
    seeds.rmdir()
    return fingerprints


def digest(path):
    with path.open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--build", type=Path)
    args = parser.parse_args()
    assert __debug__
    out = args.output.resolve()
    if args.build:
        build = args.build.resolve()
        out.mkdir()
        seeds = measure(build, out)
        artifacts = {n: digest(build / n) for n in ("control", "observed", "sqlite3.observed.c")}
        (out / "identities.json").write_text(json.dumps({"seeds": seeds, "build": artifacts}, indent=2) + "\n")
    report = json.dumps(evaluate(out), sort_keys=True, indent=2) + "\n"
    if args.build:
        (out / "counts.json").write_text(report)
    assert (out / "counts.json").read_text() == report
    for label, row in json.loads(report).items():
        print(label, row["total"])


if __name__ == "__main__":
    main()
