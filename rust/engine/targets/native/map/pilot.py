#!/usr/bin/env python3
"""Independent evaluator for the fixed-width Number point pilot."""

import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import secrets
import sys

SIZES = (1024, 1_000_000)
CASES = ("first", "middle", "last", "random", "gap", "outside")
PHASES = ("pre-open", "open", "delivery", "publication", "deferred",
          "close", "after-close")
BASE_KEY = 2**40
PAGE_BYTES = 4096
# Tuple fields: visits, charged bytes, logical row events, metadata rows,
# directory bytes, scratch bytes. All fixed classes are identical at both sizes.
FIXED = {
    "entry": (16, 65536, 32, 32, 65536, 65536),
    "root": (16, 65536, 32, 32, 65536, 65536),
    "selected": (8, 32768, 16, 16, 65536, 65536),
    "output": (4, 16384, 8, 8, 65536, 65536),
    "publication": (16, 65536, 32, 32, 65536, 65536),
    "other": (32, 131072, 64, 64, 65536, 65536),
    "unclassified": (0, 0, 0, 0, 0, 0),
}
INDEX = {
    1024: (48, 196608, 192, 192, 65536, 65536),
    1_000_000: (84, 344064, 336, 336, 65536, 65536),
}
COUNTS = (
    "transported", "examined", "expanded", "acquisitions", "cacheRevisits",
    "keyInspections", "entryRefs", "selectedAccesses", "unrelatedAccesses",
    "bodyAcquisitions", "bodyDecodes", "logicalSearches", "scanSteps",
    "staging", "writes", "directoryBytes", "scratchBytes", "metadataRows",
)
CONTROL_FAILURES = {
    "stock": {"scan", "collection.bytes"},
    "compressed-scan": {"scan", "collection.bytes"},
    "preload-open": {"scan", "collection.bytes", "collection.visits"},
    "preload-deferred": {"scan", "collection.bytes", "collection.visits"},
    "publication-scan": {"scan"},
    "repeated-probes": {"searches", "scan"},
    "co-resident": {"unrelated"},
    "retained-rows": {"collection.bytes"},
    "idle-directory": {"other.directory"},
}


def number_key(index):
    return BASE_KEY + index * 4


def digest(secret, label, payload):
    return hashlib.blake2s(payload, key=secret, person=label).digest()


def marker(secret, index):
    # An independent keyed permutation of all uint32 words. Cycle-walk past
    # zero, so every fixture marker is positive and distinct within a seed.
    value = index + 1
    while True:
        left, right = divmod(value, 2**16)
        for round_number in range(6):
            mask = int.from_bytes(digest(
                secret, b"marker", bytes([round_number]) +
                right.to_bytes(2, "little")
            )[:2], "little")
            left, right = right, left ^ mask
        value = (left << 16) | right
        if value:
            return value


def probe_inputs(size, secret):
    fixed = (0, size // 2, size - 1)
    serial = 0
    while True:
        draw = int.from_bytes(digest(
            secret, b"probe", size.to_bytes(4, "little") +
            serial.to_bytes(4, "little")
        ), "little")
        serial += 1
        if draw >= 2**256 - 2**256 % size:
            continue
        random_index = draw % size
        if random_index not in fixed:
            break
    return dict(zip(CASES, (
        *(number_key(i) for i in (*fixed, random_index)),
        number_key(size // 2) + 1, number_key(size) + 1,
    )))


def nonnegative(value):
    return type(value) is int and value >= 0


def require(condition, message):
    if not condition:
        raise ValueError(message)


def positive(value):
    return nonnegative(value) and value > 0


def string(value):
    return isinstance(value, str) and bool(value.strip())


def unique_object(pairs):
    obj = {}
    for key, value in pairs:
        require(key not in obj, f"duplicate JSON field {key}")
        obj[key] = value
    return obj


def read_records(path):
    with path.open(encoding="utf-8") as handle:
        for line in handle:
            obj = json.loads(line, object_pairs_hook=unique_object)
            require(isinstance(obj, dict), "every trace record must be an object")
            yield obj


def evaluate(records, secret):
    iterator = iter(records)
    header = next(iterator, {})
    require(header.get("type") == "run", "first record must be run")
    run = header.get("run")
    arm = header.get("arm")
    size = header.get("size")
    case = header.get("case")
    require(string(run) and string(arm), "missing run or arm")
    require(arm == "candidate" or arm in CONTROL_FAILURES, "unknown arm")
    require(type(size) is int and size in SIZES and case in CASES, "invalid fixture")
    require(header.get("pageBytes") == PAGE_BYTES, "this checker admits 4096-byte pages")
    require(positive(header.get("pid")), "missing fresh process PID")
    for field in ("tuple", "counters"):
        require(isinstance(header.get(field), dict) and header[field],
                f"missing exact {field} object")
    key = probe_inputs(size, secret)[case]
    require(type(header.get("selectedNumber")) is int and
            header["selectedNumber"] == key, "wrong probe input")
    expected = marker(secret, (key - BASE_KEY) // 4) if case in CASES[:4] else None
    reference_layers = defaultdict(int)
    body_layers = defaultdict(lambda: defaultdict(int))
    selected_rows = defaultdict(set)
    observed_counts = defaultdict(lambda: defaultdict(int))
    class_totals = defaultdict(lambda: defaultdict(int))
    failures = set()
    result = None
    summary = None
    searches = 0
    seen = 0
    phase_position = 0
    for row in iterator:
        require(row.get("run") == run, "record belongs to another run")
        require(summary is None, "record appears after summary")
        kind = row.get("type")
        if kind == "result":
            require(result is None, "duplicate result")
            result = row
            continue
        if kind == "summary":
            summary = row
            continue
        require(kind == "event", "unknown record type")
        for field in ("layer", "phase", "operation", "purpose", "rowClass", "identity"):
            require(string(row.get(field)), f"missing event {field}")
        phase = row["phase"]
        require(phase in PHASES and PHASES.index(phase) >= phase_position,
                "invalid or out-of-order phase")
        phase_position = PHASES.index(phase)
        row_class = row["rowClass"]
        require(row_class in FIXED or row_class == "collection", "unknown rowClass")
        allowed = {*COUNTS, "type", "run", "layer", "phase", "operation", "purpose",
                   "rowClass", "identity"}
        require(row.keys() <= allowed, "unrecognized trace event fields")
        count = {name: row.get(name, 0) for name in COUNTS}
        require(all(nonnegative(value) for value in count.values()), "invalid event count")
        require(any(count.values()), "event has no measured work")
        layer = row["layer"]
        totals = class_totals[(layer, row_class)]
        seen += 1
        for name, value in count.items():
            observed_counts[(layer, row_class)][name] += value
        visits = count["acquisitions"] + count["cacheRevisits"]
        totals["visits"] += visits
        # An event aggregates only equivalent touches. Charge each event at
        # least its full page carriage, including cache, and all retained work.
        totals["bytes"] += max(visits * PAGE_BYTES, count["transported"],
                               count["examined"], count["expanded"])
        totals["events"] += 1
        totals["metadata"] += count["metadataRows"]
        totals["directory"] += count["directoryBytes"]
        totals["scratch"] += count["scratchBytes"]
        totals["keys"] += count["keyInspections"]
        searches += count["logicalSearches"]
        reference_layers[layer] += count["entryRefs"]
        for name in ("selectedAccesses", "bodyAcquisitions", "bodyDecodes"):
            body_layers[layer][name] += count[name]
            if count[name]:
                selected_rows[layer].add(row["identity"])
        if count["scanSteps"]:
            failures.add("scan")
        if count["unrelatedAccesses"]:
            failures.add("unrelated")
        if row_class == "collection" and (count["staging"] or count["writes"]):
            failures.add("collection-write")
        if count["selectedAccesses"] and row_class != "selected":
            failures.add("selected-class")
        if (count["bodyAcquisitions"] or count["bodyDecodes"]) and row_class != "selected":
            # Entry/root records can have their own bodies, but do not record
            # them as collection value acquisition or decode.
            failures.add("selected-class")
        if row["purpose"] == "opaque-carriage" and (
            count["examined"] or count["expanded"] or count["keyInspections"] or
            count["selectedAccesses"] or count["unrelatedAccesses"] or
            count["entryRefs"] or count["bodyAcquisitions"] or count["bodyDecodes"]
        ):
            failures.add("opaque-inspection")
    require(result is not None and summary is not None and seen > 0,
            "missing result, trace events or final summary")
    status = result.get("status")
    require(status in ("hit", "miss", "error"), "invalid result status")
    if status == "hit":
        require(positive(result.get("marker")) and result["marker"] < 2**32,
                "invalid hit marker")
    else:
        require("marker" not in result, "only hit may carry marker")
    if status == "error":
        require(string(result.get("error")), "operational failure needs error text")
    if status != ("hit" if expected is not None else "miss") or (
        expected is not None and result.get("marker") != expected
    ):
        failures.add("result")
    if searches != 1:
        failures.add("searches")
    maximum = int(expected is not None)
    if any(value > maximum for value in reference_layers.values()):
        failures.add("entry-reference")
    if any(len(identities) > maximum for identities in selected_rows.values()):
        failures.add("selected-identity")
    for name in ("selectedAccesses", "bodyAcquisitions", "bodyDecodes"):
        values = [counts[name] for counts in body_layers.values()]
        if max(values, default=0) != maximum:
            failures.add(name)
    for (layer, row_class), totals in class_totals.items():
        budget = INDEX[size] if row_class == "collection" else FIXED[row_class]
        for name, ceiling in zip(
            ("visits", "bytes", "events", "metadata", "directory", "scratch"), budget
        ):
            if totals[name] > ceiling:
                failures.add(f"{row_class}.{name}")
        if totals["keys"] > budget[2]:
            failures.add(f"{row_class}.keys")
    require(positive(summary.get("elapsedNs")) and positive(summary.get("peakRSS")),
            "missing elapsed time or peak RSS")
    phase_ns = summary.get("phaseNs")
    require(isinstance(phase_ns, dict) and phase_ns.keys() == set(PHASES) and
            all(nonnegative(ns) for ns in phase_ns.values()) and
            sum(phase_ns.values()) <= summary["elapsedNs"], "invalid phase timing")
    require(all(phase_ns[p] > 0 for p in ("open", "delivery", "close")),
            "open, delivery and close must be measured")
    return header, sorted(failures), {
        f"{layer}/{cls}": {"charged": dict(totals),
                           "reported": dict(observed_counts[(layer, cls)])}
        for (layer, cls), totals in class_totals.items()
    }


def accepted(arm, failures):
    if arm == "candidate":
        return not failures
    return ("result" not in failures and
            bool(CONTROL_FAILURES[arm].intersection(failures)))


def emit(record):
    print(json.dumps(record, separators=(",", ":"), sort_keys=True))


def secret_from_file(path):
    content = path.read_text(encoding="ascii").strip()
    require(len(content) == 64, "secret file must contain 64 hexadecimal characters")
    return bytes.fromhex(content)


def sample_records(size, case, arm, secret):
    key = probe_inputs(size, secret)[case]
    header = {"type": "run", "run": "sample", "arm": arm, "case": case,
              "size": size, "selectedNumber": key, "pageBytes": PAGE_BYTES,
              "pid": 1234, "tuple": {"synthetic": True}, "counters": {"synthetic": True}}

    def event(row_class="collection", phase="delivery", **counts):
        return {"type": "event", "run": "sample", "phase": phase,
                "layer": "engine", "operation": "lookup", "purpose": "selection",
                "rowClass": row_class, "identity": "synthetic-row", **counts}

    probes = [event(logicalSearches=1, acquisitions=1, keyInspections=1)]
    result = {"type": "result", "run": "sample", "status": "miss"}
    if case in CASES[:4]:
        probes[0]["entryRefs"] = 1
        probes.append(event("selected", selectedAccesses=1,
                            bodyAcquisitions=1, bodyDecodes=1))
        result.update(status="hit", marker=marker(secret, (key - BASE_KEY) // 4))
    before = {"preload-open": [event(phase="open", scanSteps=size)]}
    after = {
        "stock": [event(phase="deferred", expanded=999999)],
        "compressed-scan": [event(phase="deferred", scanSteps=size)],
        "preload-deferred": [event(phase="deferred", acquisitions=size)],
        "publication-scan": [event(phase="publication", scanSteps=size)],
        "repeated-probes": [event(logicalSearches=size)],
        "co-resident": [event("selected", unrelatedAccesses=1)],
        "retained-rows": [event(phase="close", examined=999999)],
        "idle-directory": [event("other", "close", directoryBytes=999999)],
    }
    summary = {"type": "summary", "run": "sample", "elapsedNs": len(PHASES),
               "peakRSS": 2**20, "phaseNs": dict.fromkeys(PHASES, 1)}
    return [header, *before.get(arm, []), *probes, *after.get(arm, []), result, summary]


def self_test():
    secret = bytes(32)
    for size in SIZES:
        for case in CASES:
            _, failures, _ = evaluate(sample_records(size, case, "candidate", secret), secret)
            require(not failures, f"synthetic {size} {case} failed: {failures}")
        for arm in CONTROL_FAILURES:
            records = sample_records(size, "first", arm, secret)
            _, failures, _ = evaluate(records, secret)
            require(accepted(arm, failures), f"synthetic {arm} not detected")
            records[-2]["marker"] ^= 1
            _, failures, _ = evaluate(records, secret)
            require(not accepted(arm, failures), f"synthetic {arm} masked incorrect output")
        records = sample_records(size, "first", "candidate", secret)
        records[1]["cacheRevisits"] = INDEX[size][0]
        _, failures, _ = evaluate(records, secret)
        require("collection.visits" in failures and "collection.bytes" in failures,
                "cache revisits undercounted")
        records = sample_records(size, "gap", "candidate", secret)
        records[1]["staging"] = 1
        _, failures, _ = evaluate(records, secret)
        require("collection-write" in failures, "suppressed write attempt ignored")
        markers = {marker(secret, index) for index in range(min(size, 2048))}
        require(len(markers) == min(size, 2048) and 0 not in markers,
                "marker assignment is not positive and unique")
    emit({"selfTest": "passed", "scales": SIZES})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    key_cmd = commands.add_parser("new-secret")
    key_cmd.add_argument("file", type=Path)
    for name in ("seed", "probes"):
        cmd = commands.add_parser(name)
        cmd.add_argument("size", type=int, choices=SIZES)
        cmd.add_argument("secret_file", type=Path)
    check = commands.add_parser("check")
    check.add_argument("--matrix", action="store_true")
    check.add_argument("secret_file", type=Path)
    check.add_argument("traces", type=Path, nargs="+")
    commands.add_parser("budgets")
    commands.add_parser("self-test")
    args = parser.parse_args()
    if args.command == "new-secret":
        # Exclusive file creation, with owner-only mode independent of umask.
        import os
        fd = os.open(args.file, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "w", encoding="ascii") as handle:
            handle.write(secrets.token_hex(32) + "\n")
        return 0
    if args.command == "self-test":
        self_test()
        return 0
    if args.command == "budgets":
        names = ("visits", "bytes", "eventsAndKeys", "metadata", "directory", "scratch")
        emit({"pageBytes": PAGE_BYTES,
              "fixed": {k: dict(zip(names, v)) for k, v in FIXED.items()},
              "collection": {k: dict(zip(names, v)) for k, v in INDEX.items()}})
        return 0
    secret = secret_from_file(args.secret_file)
    if args.command == "seed":
        emit({"type": "seed", "size": args.size, "keyFamily": "fixed-width-number"})
        for i in range(args.size):
            emit({"key": number_key(i), "marker": marker(secret, i)})
        return 0
    if args.command == "probes":
        for case, key in probe_inputs(args.size, secret).items():
            emit({"size": args.size, "case": case, "selectedNumber": key})
        return 0
    passed = True
    runs = set()
    coverage = set()
    for path in args.traces:
        try:
            header, failures, totals = evaluate(read_records(path), secret)
            require(header["run"] not in runs, "duplicate run across traces")
            runs.add(header["run"])
            ok = accepted(header["arm"], failures)
            if ok:
                coverage.add((header["size"], header["case"], header["arm"]))
            emit({"file": str(path), "run": header["run"], "arm": header["arm"],
                  "size": header["size"], "case": header["case"], "accepted": ok,
                  "failures": failures, "totals": totals})
            passed &= ok
        except (ValueError, OSError, TypeError, KeyError) as error:
            emit({"file": str(path), "accepted": False, "error": str(error)})
            passed = False
    if args.matrix:
        required = {(size, case, "candidate") for size in SIZES for case in CASES}
        required.update((size, "first", arm) for size in SIZES
                        for arm in CONTROL_FAILURES)
        missing = sorted(required - coverage)
        emit({"matrixAccepted": passed and not missing, "missing": missing})
        passed &= not missing
    return 0 if passed else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError) as error:
        sys.exit(str(error))
