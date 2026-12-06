#!/usr/bin/env python3
"""Independently check labeled reachability in the M4R1 mark-only trial."""

import argparse
import json
from pathlib import Path
import re
import sys


LABELS = frozenset(("M", "K", "T", "V", "A", "Gk", "Gv", "O", "Dk", "Dv"))
LIVE = frozenset(("M", "K", "T", "V", "A"))
CONTROLS = {
    "omit-key": ("rooted", LIVE - {"K", "T"}, 3, 3),
    "omit-value": ("rooted", LIVE - {"V", "A"}, 3, 1),
    "retired-generation": ("rooted", LIVE | {"Gk", "Gv"}, 4, 6),
    "directory-root": ("dropped", LIVE, 3, 4),
    "same-shape": ("rooted", LIVE - {"V"} | {"O"}, 3, 4),
}
DURABLE_ARMS = ("memory", "sqlite")
HISTORIES = ("rooted", "dropped")
WRITE_COUNTS = {
    "slot_record_update_attempts", "header_update_attempts", "entry_update_attempts",
    "owner_retire_attempts", "mutable_row_delete_attempts", "mutable_row_put_attempts",
    "mutable_control_update_attempts", "mutable_write_payload_bytes",
}
READ_COUNTS = {
    "key_reads", "order_reads", "mutable_order_projections", "rows", "vm_steps", "full_scan_steps",
    "trace_rows", "header_rows", "slot_records", "slot_pages", "slot_projection_rows",
    "slot_kind_reads", "slot_kind_projections", "chunk_extents", "logical_bytes",
}
MATRIX = {
    ("resident", history, "fresh", "positive") for history in HISTORIES
} | {
    (arm, history, phase, "positive")
    for arm in DURABLE_ARMS
    for history in HISTORIES
    for phase in ("fresh", "cold")
} | {
    ("sqlite", history, "cold", control)
    for control, (history, _, _, _) in CONTROLS.items()
} | {
    ("sqlite", "rooted", "cold", control) for control in ("read-failure", "retry")
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def distinct_slots(slots):
    return (isinstance(slots, list)
            and all(type(slot) is int and 0 <= slot < (1 << 32) - 1 for slot in slots)
            and len(slots) == len(set(slots)))


def check_rows(rows, expected, description):
    require(len(rows) == len(expected), f"wrong count for {description}")
    previous = -1
    for row, (key, value) in zip(rows, expected):
        require(row["key"] == key and row["value"] == value, f"wrong entry in {description}: {row}")
        ordinal = row["ordinal"]
        require(type(ordinal) is int and ordinal > previous, f"non-monotone ordinals in {description}")
        previous = ordinal


def check_evidence(record):
    evidence = record["evidence"]
    slots = record["roster"]
    expected_root = slots["M"] if record["history"] == "rooted" else None
    require(evidence["map_global"] == expected_root, "ordinary Map global disagrees with the history")
    if record["arm"] == "resident":
        return
    before, after = evidence["before"], evidence["after"]
    required = {"head", "frontier", "effects", "fuel", "heap", "dirty", "quiescent", "staged"}
    require(required <= before.keys(), "incomplete before/after observation state")
    require(before == after, "observation changed the before/after state")
    require(before["dirty"] is False and before["quiescent"] is True and before["staged"] is False,
            "observation ran outside a clean and quiescent session")
    require(before["frontier"] == 3 and isinstance(before["effects"], list)
            and type(before["fuel"]) is int and before["fuel"] >= 0,
            "invalid committed frontier, ordered effects, or fuel")
    require(evidence["maintenance_refused"] is True and evidence["staged_refused"] is True,
            "normal maintenance or staged mark observation was admitted")
    require(evidence["indexed_owners"] == [slots["M"]], "expected exactly one indexed Map owner")
    require(re.fullmatch(r"[a-f0-9]{64}", evidence["seed"]) and before["heap"] == evidence["seed"],
            "invalid immutable seed identity")
    head = before["head"]
    require(isinstance(head, list) and len(head) == 2 and bool(head[0])
            and type(head[1]) is int and head[1] > 0, "invalid committed head")
    common = [({"primitive": 1}, slots["A"]), ({"primitive": 2}, slots["A"])]
    rows = evidence["rows"]
    prior = evidence["predecessor_rows"]
    retired = evidence["retired_rows"]
    require(type(evidence["header_count"]) is int and evidence["header_count"] == len(rows),
            "committed header count disagrees with decoded current rows")
    check_rows(rows, [({"slot": slots["K"]}, slots["V"]), *common], "committed rows")
    check_rows(prior, [({"slot": slots["K"]}, slots["O"]), *common,
                       ({"slot": slots["Dk"]}, slots["Dv"])], "predecessor rows")
    check_rows(retired, [({"slot": slots["Gk"]}, slots["Gv"])], "physical retired rows")
    scopes = {(row["namespace"], row["generation"]) for row in [*rows, *prior]}
    require(len(scopes) == 1, "current and predecessor rows disagree on scope")
    namespace, generation = next(iter(scopes))
    require(retired[0]["namespace"] == namespace and retired[0]["generation"] < generation,
            "physical retired row unavailable in an older generation in the same namespace")
    require(all(row["owner"] == slots["M"] for row in [*rows, *prior, *retired]),
            "row evidence belongs to a different Map owner")
    require([row["ordinal"] for row in rows] == [row["ordinal"] for row in prior[:3]],
            "replacement or deletion unexpectedly changed surviving ordinals")
    if record["arm"] == "sqlite":
        direct_roots = evidence["fixture_direct_roots"]
        require(distinct_slots(direct_roots) and all(root == expected_root for root in direct_roots),
                "an additional fixture target became a direct root")
        require(evidence["weak_targets_preserved"] is True, "the observation changed a weak binding")
        check_reads(record)


def check_reads(record):
    reads = record["evidence"]["reads"]
    require(reads.keys() == READ_COUNTS | WRITE_COUNTS, "unexpected SQLite counter schema")
    require(all(type(count) is int and count >= 0 for count in reads.values()),
            "invalid SQLite counter")
    zero_counts = WRITE_COUNTS | {"key_reads", "slot_pages", "slot_projection_rows", "full_scan_steps"}
    require(all(reads[field] == 0 for field in zero_counts), "observation wrote or scanned durable records")
    if record["control"] == "read-failure":
        require(0 < reads["rows"] < len(record["evidence"]["rows"])
                and reads["order_reads"] >= reads["rows"],
                "read failure did not interrupt a partially successful SQLite row walk")
        return
    observation = record["observation"]
    require(reads == observation["reads"], "SQLite read counters disagree")
    expected_rows = observation["logical_rows"] - (record["control"] == "retired-generation")
    expected_order_reads = expected_rows + 1 if expected_rows else 0
    require(reads["rows"] == expected_rows and reads["order_reads"] == expected_order_reads,
            "SQLite physical reads disagree with the current rows and terminal lookup")
    trace = observation["read_trace"]
    row_reads = [re.fullmatch(r"MutableRow \{ owner: (\d+), ordinal: (\d+), bytes: (\d+) \}", entry)
                 for entry in trace if entry.startswith("MutableRow ")]
    require(all(row_reads), "malformed SQLite row trace")
    current = record["evidence"]["rows"] if expected_rows else []
    require([(int(row[1]), int(row[2])) for row in row_reads]
            == [(row["owner"], row["ordinal"]) for row in current],
            "SQLite read trace does not match the checked current row order")
    slot_reads = [re.fullmatch(r"SlotRecord \{ index: (\d+), bytes: (\d+) \}", entry)
                  for entry in trace if entry.startswith("SlotRecord ")]
    require(len(slot_reads) == reads["slot_records"] and all(slot_reads),
            "SQLite slot read trace disagrees with the slot record counter")
    slot_ids = [int(entry[1]) for entry in slot_reads]
    require(distinct_slots(slot_ids) and set(slot_ids) <= set(observation["marked"]),
            "SQLite read an unmarked or repeated slot body during the successful observation")


def check_visits(record, rows, control):
    observation = record["observation"]
    evidence = record["evidence"]
    visited = observation["rows"]
    require(len(visited) == rows, "visited row count disagrees with the trace")
    committed = evidence["rows"] if rows else []
    if control == "retired-generation":
        committed = [*committed, *evidence["retired_rows"]]
    for actual, expected in zip(visited, committed):
        require(all(actual[field] == expected[field] for field in expected),
                "traced row does not match its independently decoded row")
        key_edge = expected["key"].get("slot") if control != "omit-key" else None
        value_edge = expected["value"] if control != "omit-value" else None
        if control == "same-shape" and value_edge == record["roster"]["V"]:
            value_edge = record["roster"]["O"]
        require(actual["key_edge"] == key_edge and actual["value_edge"] == value_edge,
                f"row {actual['ordinal']} reports unexpected edge visits")


def check_marks(record, exact=False):
    roster = record["roster"]
    wrappers = record["wrappers"]
    require(roster.keys() == wrappers.keys() == LABELS, "incomplete label roster")
    require(distinct_slots([*roster.values(), *wrappers.values()]), "invalid or aliased label roster")
    history = record["history"]
    require(history in HISTORIES, f"unknown history {history!r}")
    control = record["control"]
    require(control in {"positive", "read-failure", "retry", *CONTROLS}, f"unknown control {control!r}")
    observation = record["observation"]
    if control == "read-failure" and not exact:
        require(observation is None, "read failure returned a partial observation")
        error = record.get("error")
        require(error == 'Store(Io("clean mark forced operational row read"))',
                "missing operational read error")
        return set()
    require(isinstance(observation, dict), "no successful mark observation")
    require(not observation.get("fault") and not record.get("error"), "observation contains an error")
    marked = observation["marked"]
    require(distinct_slots(marked), "invalid or duplicated marked slots")
    marked = set(marked)
    require(set(wrappers.values()) <= marked, "an ordinary global's weak wrapper was not marked")
    labels = {label for label, slot in roster.items() if slot in marked}
    expected = LIVE if history == "rooted" else set()
    rows = 3 if history == "rooted" else 0
    edges = 4 if history == "rooted" else 0
    if control in CONTROLS and not exact:
        expected_history, expected, rows, edges = CONTROLS[control]
        require(history == expected_history, f"control belongs to the {expected_history} history")
    require(labels == expected,
            f"marked labels differ: missing {sorted(expected - labels)}, extra {sorted(labels - expected)}")
    if record["arm"] == "resident":
        return labels
    require(type(observation["logical_rows"]) is int and observation["logical_rows"] == rows,
            f"expected {rows} visited Map rows")
    require(type(observation["reference_edges"]) is int and observation["reference_edges"] == edges,
            f"expected {edges} visited Map edges")
    check_visits(record, rows, "positive" if exact else control)
    return labels


def records(paths, raw_log):
    for path in paths:
        with path.open(encoding="utf-8") as source:
            if raw_log:
                contents = source.read()
                require(re.findall(r"^running (\d+) tests?$", contents, re.M) == ["1"],
                        f"{path}: expected one native fixture test")
                outcomes = re.findall(r"^test result: (.*)$", contents, re.M)
                require(len(outcomes) == 1 and outcomes[0].startswith("ok. 1 passed; 0 failed; 0 ignored;"),
                        f"{path}: native fixture test did not pass")
                for line_number, line in enumerate(contents.splitlines(), 1):
                    if line.startswith("M4MARK "):
                        yield f"{path}:{line_number}", line[len("M4MARK "):]
                continue
            for line_number, line in enumerate(source, 1):
                if line.strip():
                    yield f"{path}:{line_number}", line


def check_matrix(cases):
    require(cases.keys() == MATRIX, f"missing cases {sorted(MATRIX - cases.keys())}")
    for key, record in cases.items():
        arm, history, _, control = key
        if arm == "resident":
            continue
        original = cases[arm, history, "cold", "positive"]
        evidence = record["evidence"]
        expected_evidence = original["evidence"]
        require(evidence["seed"] == expected_evidence["seed"],
                f"{key}: observation did not use a fresh copy of the same immutable seed")
        require(record["roster"] == original["roster"] and record["wrappers"] == original["wrappers"],
                f"{key}: durable labels differ from the independently resolved seed")
        for field in ("rows", "predecessor_rows", "retired_rows"):
            require(evidence[field] == expected_evidence[field],
                    f"{key}: independent evidence differs on {field}")
        if control in ("positive", "retry"):
            require(set(record["observation"]["marked"]) == set(original["observation"]["marked"]),
                    f"{key}: exact marked slots differ between attachments of the same seed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", type=Path, nargs="+", help="NDJSON trial reports or native fixture logs")
    parser.add_argument("--raw-log", action="store_true", help="extract trial reports from a passing test log")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--exact", action="store_true", help="apply the positive oracle to a broken report")
    mode.add_argument("--partial", action="store_true", help="accept individual cases without the full matrix")
    args = parser.parse_args()
    location = "input"
    cases = {}
    try:
        for location, line in records(args.paths, args.raw_log):
            record = json.loads(line)
            fields = tuple(record[field] for field in ("arm", "history", "phase", "control"))
            require(fields in MATRIX, f"unexpected case {fields}")
            require(fields not in cases, f"duplicate report for {fields}")
            labels = check_marks(record, exact=args.exact)
            check_evidence(record)
            cases[fields] = record
            print(" ".join([*fields, ",".join(sorted(labels)) or "-"]))
        require(cases, "no trial reports")
        if not args.partial and not args.exact:
            location = "trial matrix"
            check_matrix(cases)
    except (ValueError, KeyError, TypeError, AttributeError, OSError) as error:
        print(f"{location}: {error}", file=sys.stderr)
        return 1
    print(f"Checked {len(cases)} trial reports")
    return 0


if __name__ == "__main__":
    sys.exit(main())
