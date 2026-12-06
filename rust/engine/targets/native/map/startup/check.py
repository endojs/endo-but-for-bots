#!/usr/bin/env python3
"""Reconcile native wake observer traces with separately verified M4R1 rows."""

import argparse
from collections import Counter, defaultdict
from copy import deepcopy
import json
from pathlib import Path


CASES = ("first", "middle", "last", "sample", "miss", "plain", "edit", "alias")
KEYS = {(size, case) for size in (1024, 1000000) for case in CASES}
OUTER = (
    "open", "attach", "deliver", "pre_metadata", "publish", "post_metadata",
    "detach", "proof", "close",
)
REQUIRED = {
    "attach": {"globals", "prototypes", "native_names", "side_tables", "finish"},
    "publish": {"checkpoint", "reconcile"},
}
TIMINGS = {"attachUs", "deliverUs", "remainderUs"}
SQL = {
    "sql.slot", "sql.kind", "sql.row", "sql.page", "sql.projections",
    "sql.section", "sql.header", "sql.order", "sql.extent", "sql.page_length",
}
PARTITIONS = {
    "restore": ("attach",),
    "guest": ("deliver",),
    "publication": ("pre_metadata", "publish", "post_metadata", "detach", "proof"),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def natural(value):
    return type(value) is int and value >= 0


def name(value):
    return isinstance(value, str) and bool(value)


def matrix(rows, label):
    require(isinstance(rows, list), f"{label}: expected a list")
    result = {}
    for row in rows:
        require(isinstance(row, dict), f"{label}: expected an object")
        size, case = row.get("size"), row.get("case")
        require(natural(size) and name(case), f"{label}: invalid size or case")
        key = size, case
        require(key in KEYS, f"{label}: unexpected probe {key}")
        require(key not in result, f"{label}: duplicate probe {key}")
        result[key] = row
    require(result.keys() == KEYS, f"{label}: missing probes {sorted(KEYS - result.keys())}")
    return result


def same_json(left, right):
    """Compare JSON values without conflating booleans and numbers."""
    if isinstance(left, dict) and isinstance(right, dict):
        return left.keys() == right.keys() and all(
            same_json(value, right[key]) for key, value in left.items()
        )
    if isinstance(left, list) and isinstance(right, list):
        return len(left) == len(right) and all(
            same_json(a, b) for a, b in zip(left, right)
        )
    return type(left) is type(right) and left == right


def count_report(events):
    groups = defaultdict(list)
    for event_name, index, width in events:
        groups[event_name].append((index, width))
    return {
        event_name: {
            "events": len(transfers),
            "bytes": sum(width for _, width in transfers),
            "indices": dict(Counter(index for index, _ in transfers)),
        }
        for event_name, transfers in sorted(groups.items())
    }


def reconcile(work, row, label):
    transfers = defaultdict(list)
    fetches = []
    for _, _, event_name, index, width in work:
        if event_name.startswith("sql."):
            require(event_name in SQL, f"{label}: unexpected SQL event {event_name}")
        if event_name in {"chunk.reader_fetch", "chunk.arena_fetch"}:
            fetches.append(index)
        transfers[event_name].append((index, width))

    def indices(event_name):
        return [index for index, _ in transfers[event_name]]

    def matches(value, field):
        require(same_json(value, row.get(field)), f"{label}: {field} mismatch")

    slots = indices("sql.slot")
    require(len(slots) == len(set(slots)), f"{label}: repeated slot transfer")
    require(all(width == 20 for _, width in transfers["sql.slot"]),
            f"{label}: invalid slot transfer width")
    require(all(width == 2 for _, width in transfers["sql.kind"]),
            f"{label}: invalid kind transfer width")
    matches(len(slots), "slotReads")
    matches(indices("sql.kind"), "kinds")
    matches(indices("sql.row"), "selected")
    matches([list(pair) for pair in transfers["sql.page"]], "pages")
    projected = row.get("projected")
    require(isinstance(projected, list) and all(
        isinstance(pair, list) and len(pair) == 2 and all(map(natural, pair))
        for pair in projected
    ), f"{label}: invalid projected counters")
    counts = indices("sql.projections")
    require(counts == [count for _, count in projected],
            f"{label}: projected row counts mismatch")
    matches(sum(counts), "projectionRows")
    matches(sum(width for event_name in SQL for _, width in transfers[event_name]),
            "logicalBytes")
    require(transfers["slot.cache"], f"{label}: missing slot.cache")
    require(transfers["slot.miss"] and indices("slot.miss") == slots,
            f"{label}: slot misses do not match transfers")
    require(any(outer == "attach" and event_name == "arena.chunk_reserve"
                for outer, _, event_name, _, _ in work),
            f"{label}: missing attach arena.chunk_reserve")
    require(fetches == indices("sql.extent"), f"{label}: chunk fetch extents mismatch")


def inspect_trace(trace, row, label):
    version, count, dropped = (trace.get(field) for field in ("version", "count", "dropped"))
    events = trace.get("events")
    require(natural(version) and version == 1, f"{label}: invalid trace version")
    require(isinstance(events, list) and natural(count) and count == len(events),
            f"{label}: invalid event count")
    require(natural(dropped) and dropped == 0, f"{label}: dropped events")

    stack = []
    outer_index = 0
    nested = defaultdict(set)
    work = []
    for position, event in enumerate(events):
        require(isinstance(event, list) and len(event) == 5,
                f"{label}: malformed event {position}")
        seq, operation, event_name, index, width = event
        require(natural(seq) and seq == position, f"{label}: sequence fault at {position}")
        require(name(event_name) and natural(index) and natural(width),
                f"{label}: invalid fields at event {position}")
        require(operation in ("enter", "exit", "work"),
                f"{label}: invalid operation at event {position}")
        if operation == "work":
            require(stack, f"{label}: work outside a scope at event {position}")
            work.append((stack[0], stack[-1], event_name, index, width))
            continue
        require(index == width == 0, f"{label}: invalid scope boundary at event {position}")
        if operation == "enter":
            if stack:
                nested[stack[0]].add(event_name)
            else:
                require(outer_index < len(OUTER) and event_name == OUTER[outer_index],
                        f"{label}: unexpected outer scope {event_name}")
                outer_index += 1
            stack.append(event_name)
        else:
            require(stack and stack[-1] == event_name,
                    f"{label}: unmatched exit {event_name}")
            stack.pop()

    require(not stack and outer_index == len(OUTER), f"{label}: incomplete outer scopes")
    for outer, required in REQUIRED.items():
        missing = required - nested[outer]
        require(not missing, f"{label}: missing scopes in {outer}: {sorted(missing)}")

    reconcile([item for item in work if item[0] in OUTER[1:-1]], row, label)
    phases = {}
    for outer in OUTER:
        sql_scopes = defaultdict(list)
        other_scopes = defaultdict(list)
        for phase, scope, event_name, index, width in work:
            if phase == outer:
                groups = sql_scopes if event_name.startswith("sql.") else other_scopes
                groups[scope].append((event_name, index, width))
        phases[outer] = {
            "sql": {scope: count_report(items) for scope, items in sorted(sql_scopes.items())},
            "additional": {
                scope: count_report(items) for scope, items in sorted(other_scopes.items())
            },
        }

    partitions = {
        partition: count_report(
            (event_name, index, width)
            for outer, _, event_name, index, width in work if outer in included
        )
        for partition, included in PARTITIONS.items()
    }
    return {"source": trace["source"], "phases": phases, "partitions": partitions}


def check(original, observed, traces):
    """Return a JSON-serializable phase summary or raise ValueError."""
    original_rows = matrix(original, "original")
    observed_rows = matrix(observed, "observed")
    trace_rows = matrix(traces, "traces")
    sources = set()
    probes = []
    for key in sorted(KEYS):
        size, case = key
        label = f"{size}/{case}"
        left = {k: v for k, v in original_rows[key].items() if k not in TIMINGS}
        right = {k: v for k, v in observed_rows[key].items() if k not in TIMINGS}
        changed = sorted(k for k in left.keys() | right.keys()
                         if k not in left or k not in right or not same_json(left[k], right[k]))
        require(not changed, f"{label}: workload fields changed: {', '.join(changed)}")
        trace = trace_rows[key]
        source = trace.get("source")
        require(name(source) and source not in sources, f"{label}: invalid or duplicate source")
        sources.add(source)
        probes.append({"size": size, "case": case, **inspect_trace(trace, right, label)})
    return {"version": 1, "probes": probes}


def synthetic():
    """Create synthetic case rows with counters and independently specified events."""
    original = [
        {
            "size": size, "case": case, "slotReads": 1, "kinds": [2], "selected": [3],
            "pages": [[4, 5]], "projected": [[4, 6]], "projectionRows": 6,
            "logicalBytes": 57, "receipt": {"fuel": 7}, "attachUs": 50,
        }
        for size, case in sorted(KEYS)
    ]
    observed = deepcopy(original)
    traces = []
    for observed_row in observed:
        observed_row["attachUs"] = 51
        events = []

        def emit(operation, event_name, index=0, width=0):
            events.append([len(events), operation, event_name, index, width])

        for outer in OUTER:
            emit("enter", outer)
            if outer == "attach":
                emit("work", "arena.chunk_reserve", 123, 456)
                for inner in ("globals", "prototypes", "native_names", "side_tables", "finish"):
                    emit("enter", inner)
                    if inner == "native_names":
                        emit("work", "slot.miss", 9)
                        emit("work", "sql.slot", 9, 20)
                        emit("work", "slot.cache", 9)
                        emit("work", "chunk.reader_fetch", 8, 11)
                        emit("work", "sql.extent", 8, 11)
                    emit("exit", inner)
            if outer == "deliver":
                emit("work", "sql.kind", 2, 2)
                emit("work", "sql.row", 3, 7)
                emit("work", "sql.page", 4, 5)
                emit("work", "sql.projections", 6, 12)
            if outer == "publish":
                for inner in ("checkpoint", "reconcile"):
                    emit("enter", inner)
                    emit("exit", inner)
            emit("exit", outer)
        size, case = observed_row["size"], observed_row["case"]
        traces.append({
            "size": size, "case": case, "version": 1, "source": f"synthetic-{size}-{case}",
            "events": events, "count": len(events), "dropped": 0,
        })
    return original, observed, traces


def renumber(trace):
    for seq, event in enumerate(trace["events"]):
        event[0] = seq
    trace["count"] = len(trace["events"])


def self_test():
    original, observed, traces = synthetic()
    baseline = check(original, observed, traces)
    report = baseline["probes"][0]
    slot_report = report["phases"]["attach"]["sql"]["native_names"]["sql.slot"]
    require(slot_report == {"events": 1, "bytes": 20, "indices": {9: 1}},
            "positive control: slot attribution")
    require(json.loads(json.dumps(baseline))["version"] == 1,
            "positive control: summary must serialize")

    def reject(label, expected, mutate):
        args = deepcopy((original, observed, traces))
        mutate(*args)
        try:
            check(*args)
        except ValueError as error:
            require(expected in str(error), f"negative control {label}: wrong error {error}")
        else:
            raise ValueError(f"negative control {label}: unexpectedly accepted")

    reject("extra rows", "duplicate probe", lambda a, b, c: b.append(b[0]))
    reject("missing rows", "missing probes", lambda a, b, c: a.pop())
    reject("changed observables", "fields changed: receipt",
           lambda a, b, c: b[0]["receipt"].update(fuel=8))
    reject("scope fault", "unmatched exit",
           lambda a, b, c: c[0]["events"][1].__setitem__(2, "detach"))
    reject("sequence fault", "sequence fault",
           lambda a, b, c: c[0]["events"][1].__setitem__(0, 2))
    reject("dropped events", "dropped events", lambda a, b, c: c[0].update(dropped=1))
    reject("boolean sequence", "sequence fault",
           lambda a, b, c: c[0]["events"][1].__setitem__(0, True))
    reject("source reuse", "duplicate source",
           lambda a, b, c: c[1].update(source=c[0]["source"]))

    def repeat_slot(a, b, c):
        trace = c[0]
        events = trace["events"]
        start = next(i for i, event in enumerate(events) if event[2] == "slot.miss")
        events[start:start] = deepcopy(events[start:start + 2])
        renumber(trace)
        for rows in a, b:
            rows[0]["slotReads"] += 1
            rows[0]["logicalBytes"] += 20

    def omit_projection(a, b, c):
        trace = c[0]
        trace["events"] = [event for event in trace["events"] if event[2] != "sql.projections"]
        renumber(trace)

    reject("repeated transfer", "repeated slot transfer", repeat_slot)
    reject("missing projection", "projected row counts mismatch", omit_projection)
    reject("original rows alone", "invalid or duplicate source", lambda a, b, c: c.__setitem__(slice(None), a))

    # Move an unmodified transfer between phases while preserving every gate counter.
    moved = deepcopy(traces)
    events = moved[0]["events"]
    slot = next(i for i, event in enumerate(events) if event[2] == "slot.miss")
    acquisition = events[slot:slot + 2]
    del events[slot:slot + 2]
    delivery = next(i for i, event in enumerate(events) if event[1:3] == ["enter", "deliver"])
    events[delivery + 1:delivery + 1] = acquisition
    renumber(moved[0])
    alternative = check(original, observed, moved)
    require(alternative != baseline and
            "sql.slot" in alternative["probes"][0]["phases"]["deliver"]["sql"]["deliver"],
            "gate rows alone unexpectedly determine phase attribution")

    return "Synthetic positive and negative controls passed. Identical gate rows permit different phase attribution."


def load_rows(path):
    raw = Path(path).read_text(encoding="utf-8")
    try:
        return json.loads(raw)
    except json.JSONDecodeError:
        return [json.loads(line) for line in raw.splitlines() if line.strip()]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true", help="run synthetic evidence controls")
    parser.add_argument("inputs", nargs="*", metavar="JSON")
    args = parser.parse_args()
    if args.self_test and not args.inputs:
        print(self_test())
    elif not args.self_test and len(args.inputs) == 3:
        try:
            print(json.dumps(check(*(load_rows(path) for path in args.inputs)), indent=2))
        except (OSError, ValueError) as error:
            parser.exit(1, f"{error}\n")
    else:
        parser.error("provide --self-test or ORIGINAL OBSERVED TRACES")


if __name__ == "__main__":
    main()
