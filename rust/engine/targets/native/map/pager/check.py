#!/usr/bin/env python3
"""Check paired M4R1 pager and SQLite VFS observations."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from workflow import GateError, reference_marker, require_reference_matrix


CASES = ("first", "middle", "last", "sample", "miss", "plain", "edit", "alias")
KEYS = {(size, case) for size in (1024, 1_000_000) for case in CASES}
PHASES = (
    "begin", "open", "attach", "deliver", "metadata_before", "publish",
    "metadata_after", "detach", "proof", "close", "end",
)
PAGER = ("hit", "miss", "write", "spill")
FILES = ("main", "wal", "journal", "other")
VFS = ("read", "write", "sync")
TIMES = ("attachUs", "deliverUs", "remainderUs")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def number(token):
    require(re.fullmatch(r"0|[1-9][0-9]{0,19}", token), f"invalid count: {token}")
    value = int(token)
    require(value < 1 << 64, f"out-of-range count: {token}")
    return value


def empty_phase():
    return {
        "pager": dict.fromkeys(PAGER, 0),
        "vfs": {file: {op: {"calls": 0, "requestedBytes": 0} for op in VFS} for file in FILES},
    }


def matrix(log):
    require(re.findall(r"^running (\d+) tests?$", log, re.M) == ["1"], "expected one matrix test")
    require(re.findall(r"^test (\S+) \.\.\. (\S+)$", log, re.M)
            == [("reference_wake_matrix", "ok")], "matrix did not pass")
    outcome = re.findall(r"^test result: (.*)$", log, re.M)
    require(len(outcome) == 1 and outcome[0].startswith("ok. 1 passed; 0 failed; 0 ignored;"),
            "missing successful test result")
    require_reference_matrix(log)
    rows = {}
    for line in log.splitlines():
        if line.startswith("M4R1 "):
            row = json.loads(line[5:])
            for field in TIMES:
                value = row.pop(field, None)
                require(type(value) is int and value >= 0, f"invalid timing: {field}")
            rows[row["size"], row["case"]] = row
    return rows


def child_events(lines, key):
    metrics = {phase: empty_phase() for phase in PHASES[1:-1]}
    phase_index = -1
    status = None
    sequence = 0
    complete = False
    totals = dict.fromkeys(PAGER, 0)
    retired = dict.fromkeys(PAGER, 0)
    retired_before_close = None
    for line in lines:
        require(not complete or line == "phase end", f"{key}: event after final count")
        fields = line.split()
        if fields and fields[0] in ("pager", "vfs", "retired"):
            require(0 < phase_index < len(PHASES) - 1, f"{key}: data outside measured phases")
            require(phase_index != len(PHASES) - 2 or status is not None,
                    f"{key}: close event precedes status")
            require(number(fields[-1]) == sequence, f"{key}: data sequence gap at {sequence}")
            sequence += 1
            fields.pop()
        match fields:
            case ["phase", phase]:
                phase_index += 1
                require(phase_index < len(PHASES) and phase == PHASES[phase_index],
                        f"{key}: unexpected phase {phase}")
            case ["status", *values]:
                require(phase_index == len(PHASES) - 2 and status is None
                        and len(values) == len(PAGER),
                        f"{key}: misplaced close status")
                status = dict(zip(PAGER, map(number, values)))
                retired_before_close = retired.copy()
                require(all(status[op] + retired[op] == totals[op] for op in PAGER),
                        f"{key}: pager events disagree with close status plus retired pagers")
            case ["count", count]:
                require(phase_index == len(PHASES) - 2 and status is not None
                        and number(count) == sequence, f"{key}: incorrect final event count")
                complete = True
            case ["pager", op, count]:
                require(op in PAGER, f"{key}: unexpected pager event")
                count = number(count)
                require(count > 0 or op == "write", f"{key}: empty pager increment")
                metrics[PHASES[phase_index]]["pager"][op] += count
                totals[op] += count
            case ["retired", *values]:
                require(len(values) == len(PAGER), f"{key}: invalid retired pager counters")
                for op, value in zip(PAGER, map(number, values)):
                    retired[op] += value
            case ["vfs", file, op, length]:
                require(file in FILES and op in VFS, f"{key}: unexpected VFS event")
                length = number(length)
                require((length == 0) == (op == "sync"), f"{key}: invalid VFS byte count")
                measure = metrics[PHASES[phase_index]]["vfs"][file][op]
                measure["calls"] += 1
                measure["requestedBytes"] += length
            case _:
                raise ValueError(f"{key}: invalid PG1 record {line!r}")
    require(phase_index == len(PHASES) - 1 and complete, f"{key}: truncated trace")
    require(retired == totals, f"{key}: pager events disagree with final retired totals")
    require(status["hit"] and status["miss"] and status["write"], f"{key}: missing pager work")
    require(metrics["open"]["vfs"]["main"]["read"]["calls"], f"{key}: missing database open reads")
    require(metrics["publish"]["vfs"]["wal"]["write"]["calls"], f"{key}: missing WAL writes")
    require(metrics["close"]["vfs"]["main"]["write"]["calls"], f"{key}: missing close writes")
    return {
        "phases": metrics,
        "reconciliation": {
            "closeStatus": status, "retiredBeforeClose": retired_before_close,
            "allRetired": retired, "dataRecords": sequence,
        },
    }


def inspect(log):
    result = {}
    key = None
    pending = None
    events = []
    for line in log.splitlines():
        if line.startswith("M4R1 "):
            row = json.loads(line[5:])
            require(pending == (row["size"], row["case"]), "trace and M4R1 row do not match")
            pending = None
        if not line.startswith("PG1 "):
            continue
        payload = line[4:]
        match payload.split():
            case ["child", size, case, seed]:
                require(key is None and pending is None, "overlapping child blocks")
                key = number(size), case
                require(key in KEYS and key not in result, f"unexpected child {key}")
                require(re.fullmatch(r"[0-9a-f]{64}", seed), f"{key}: invalid seed digest")
                events = []
            case ["done"]:
                require(key is not None, "done outside child block")
                result[key] = {"seedSha256": seed, **child_events(events, key)}
                pending, key = key, None
            case _:
                require(key is not None, f"record outside child block: {payload}")
                events.append(payload)
    require(not key and not pending and result.keys() == KEYS, "incomplete child coverage")
    for size in (1024, 1_000_000):
        baseline = {item["seedSha256"] for (n, case), item in result.items()
                    if n == size and case != "alias"}
        require(len(baseline) == 1 and result[size, "alias"]["seedSha256"] not in baseline,
                f"{size}: inconsistent seed lineage")
    return [dict(size=size, case=case, **result[size, case]) for size, case in sorted(KEYS)]


def check(control, observed):
    require(not any(line.startswith("PG1 ") for line in control.splitlines()),
            "pager trace in control log")
    baseline, measured = matrix(control), matrix(observed)
    for key in sorted(KEYS):
        # Compare JSON encodings so booleans, floats and integers remain distinct.
        require(json.dumps(baseline[key], sort_keys=True) == json.dumps(measured[key], sort_keys=True),
                f"{key}: observed M4R1 row differs from control")
    return inspect(observed)


def synthetic():
    control = ["running 1 test"]
    observed = control.copy()
    for size, case in sorted(KEYS):
        index = {"first": 0, "middle": size // 2, "last": size - 1}.get(case, 0x57461 % size)
        has_value = case not in ("miss", "plain")
        hit = has_value and case != "alias"
        marker = [0] if case == "miss" else []
        if has_value:
            value = reference_marker(index) + int(case in ("edit", "alias"))
            marker = list((value & 0xffffffff).to_bytes(4, "little"))
        row = dict(size=size, case=case, marker=marker, selected=[index] if hit else [],
                   referenceKinds=[4 * index, 4 * index + 2] if hit else [],
                   bodies=[4 * index + 2, 4 * index + 3] if has_value else [],
                   keys=int(case not in ("plain", "alias")), rows=int(hit),
                   kindReads=2 * int(hit), kindRows=2 * int(hit),
                   order=0, scans=0, headerWrites=0, entryWrites=0, retire=0,
                   trace=0, puts=0, deletes=0, mapBytes=0, controlWrites=0,
                   raw=1, steps=1, slotReads=1, logicalBytes=20,
                   attachUs=1, deliverUs=2, remainderUs=3)
        control.append("M4R1 " + json.dumps(row))
        seed = hashlib.sha256(f"{size}:{case == 'alias'}".encode()).hexdigest()
        observed.append(f"PG1 child {size} {case} {seed}")
        work = {
            "open": ["vfs main read 4096", "pager miss 1"],
            "attach": ["pager hit 1", "retired 1 0 0 0"],
            "deliver": ["pager hit 1"],
            "publish": ["pager write 2", "vfs wal write 8192"],
            "close": ["status 1 1 2 0", "vfs main write 8192", "vfs main sync 0",
                      "retired 1 1 2 0"],
        }
        sequence = 0
        for phase in PHASES:
            if phase == "end":
                observed.append(f"PG1 count {sequence}")
            observed.append(f"PG1 phase {phase}")
            for event in work.get(phase, ()):
                if not event.startswith("status "):
                    event = f"{event} {sequence}"
                    sequence += 1
                observed.append(f"PG1 {event}")
        observed.append("PG1 done")
        observed.append("M4R1 " + json.dumps(dict(row, attachUs=99)))
    for log in (control, observed):
        log.extend(["test reference_wake_matrix ... ok",
                    "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"])
    return "\n".join(control), "\n".join(observed)


def self_test():
    control, observed = synthetic()
    report = check(control, observed)
    assert len(report) == 16
    assert report[0]["phases"]["open"]["vfs"]["main"]["read"]["requestedBytes"] == 4096
    assert report[0]["phases"]["close"]["pager"]["write"] == 0
    alias_seed = hashlib.sha256(b"1024:True").hexdigest()
    baseline_seed = hashlib.sha256(b"1024:False").hexdigest()
    for old, new in (
        ("PG1 phase attach", "PG1 phase deliver"),
        ("PG1 pager hit 1 2\n", ""),
        ("PG1 vfs wal write 8192 6\n", ""),
        ("PG1 status 1 1 2 0", "PG1 status 1 1 3 0"),
        ("PG1 retired 1 0 0 0 3", "PG1 retired 0 0 0 0 3"),
        ("PG1 vfs main write 8192 7\n", ""),
        ("PG1 vfs main sync 0 8\n", ""),
        ("PG1 vfs main sync 0 8", "PG1 vfs main sync 12 8"),
        ("PG1 retired 1 1 2 0 9\n", ""),
        ("PG1 retired 1 1 2 0 9", "PG1 retired 2 1 2 0 9"),
        ("PG1 count 10\n", ""),
        ("PG1 phase end\n", ""),
        ("PG1 done\n", ""),
        (alias_seed, baseline_seed),
        ('"steps": 1', '"steps": 2'),
    ):
        try:
            check(control, observed.replace(old, new, 1))
        except ValueError:
            pass
        else:
            raise AssertionError(f"accepted invalid trace with {old!r} changed to {new!r}")
    # Equal connection totals can conceal extra work in one phase and less in another.
    moved = observed.replace("PG1 pager hit 1 4\nPG1 phase metadata_before\nPG1 phase publish",
                             "PG1 phase metadata_before\nPG1 phase publish\nPG1 pager hit 1 4", 1)
    changed = check(control, moved)
    assert changed[0]["phases"]["deliver"]["pager"]["hit"] == 0
    assert changed[0]["phases"]["publish"]["pager"]["hit"] == 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("control", nargs="?", type=Path)
    parser.add_argument("observed", nargs="?", type=Path)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test and args.control is None and args.observed is None:
        self_test()
        print("pager checker controls passed")
    elif args.control is not None and args.observed is not None and not args.self_test:
        try:
            print(json.dumps(check(args.control.read_text(), args.observed.read_text()), indent=2))
        except (ValueError, GateError) as error:
            parser.exit(1, f"{error}\n")
    else:
        parser.error("supply both raw logs or --self-test")


if __name__ == "__main__":
    main()
