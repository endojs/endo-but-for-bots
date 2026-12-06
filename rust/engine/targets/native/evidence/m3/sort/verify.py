#!/usr/bin/env python3
"""Verify paired native sort measurements and the independent merge oracle."""

import argparse
import json
import re
import sys
from pathlib import Path


METHODS = ("sort", "toSorted")
COUNTS = (64, 256)
LENGTHS = (1, 64, 4096)
MATRIX = {(method, count, units) for method in METHODS for count in COUNTS
          for units in LENGTHS}
SORT_KEYS = {"method", "count", "units", "raw", "whole", "remaining", "budget",
             "marker"}
MERGE_KEYS = {"method", "count", "units", "decoded", "moves", "raw", "ranks"}
COMPARISON_COUNTS = {64: 272, 256: 1472}
VERDICT = re.compile(r"^test ((?:[\w]+::)*native_sort_probe) \.\.\. (.+)$")


class VerificationError(Exception):
    """A log failed a verification check."""


def require(condition, reason):
    if not condition:
        raise VerificationError(reason)


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def parse_log(contents, label, instrumented):
    verdicts = []
    records = {"SORT1": {}, "MERGE1": {}}
    for number, line in enumerate(contents.splitlines(), 1):
        verdict = VERDICT.fullmatch(line)
        if verdict:
            verdicts.append(verdict.groups())
        for kind, rows in records.items():
            if not line.startswith(kind + " "):
                continue
            location = f"{label}:{number} ({kind})"
            fields = SORT_KEYS if kind == "SORT1" else MERGE_KEYS
            try:
                row = json.loads(line[len(kind) + 1:], object_pairs_hook=unique_object)
            except (ValueError, VerificationError) as exc:
                raise VerificationError(f"{location}: {exc}") from exc
            require(type(row) is dict and row.keys() == fields,
                    f"{location}: unexpected JSON fields")
            require(type(row["method"]) is str, f"{location}: method must be a string")
            for name in fields - {"method", "ranks"}:
                value = row[name]
                require(type(value) is int and value >= 0,
                        f"{location}: {name} must be a nonnegative integer")
            if kind == "MERGE1":
                require(type(row["ranks"]) is str, f"{location}: ranks must be a string")
            key = (row["method"], row["count"], row["units"])
            require(key in MATRIX, f"{location}: unexpected arm {key}")
            require(key not in rows, f"{location}: duplicate arm {key}")
            rows[key] = row
    require(len(verdicts) == 1 and verdicts[0][1] == "ok",
            f"{label}: expected exactly one passing native_sort_probe verdict")
    for kind, rows in records.items():
        expected = MATRIX if kind == "SORT1" or instrumented else set()
        require(rows.keys() == expected,
                f"{label}: {kind} missing {sorted(expected - rows.keys())}, "
                f"unexpected {sorted(rows.keys() - expected)}")
    return verdicts[0][0], records


def expected_ranks(count):
    """List rank pairs for successive binary merges of the seeded ranks."""
    # Every merge at a given level has the same operands because the seed
    # repeats at each pair boundary. Derive the comparisons for one merge
    # from its sorted halves, then repeat the trace across that level.
    passes = ["ba" * (count // 2)]
    for run_size in (2 ** power for power in range(1, count.bit_length() - 1)):
        lower_keys = run_size // 2
        one_merge = "aa" * lower_keys + "ba" * lower_keys + "bb" * lower_keys
        passes.append(one_merge * (count // (2 * run_size)))
    return "".join(passes)


def verify(clean_contents, observed_contents):
    clean_verdict, clean = parse_log(clean_contents, "clean", False)
    observed_verdict, observed = parse_log(observed_contents, "observed", True)
    require(clean_verdict == observed_verdict, "Rust test names differ between builds")
    results = []
    for method in METHODS:
        for count in COUNTS:
            trace = expected_ranks(count)
            comparisons = COMPARISON_COUNTS[count]
            require(len(trace) == 2 * comparisons, "reference comparison count mismatch")
            moves = count * count.bit_length()
            native_debits = set()
            volumes = []
            for units in LENGTHS:
                arm = (method, count, units)
                sort = clean["SORT1"][arm]
                merge = observed["MERGE1"][arm]
                require(sort == observed["SORT1"][arm], f"{arm}: SORT1 differs across builds")
                require(sort["marker"] == 1, f"{arm}: marker must be 1")
                require(sort["remaining"] + sort["whole"] == sort["budget"],
                        f"{arm}: inconsistent receipt")
                require(sort["whole"] == sort["raw"] // 65536,
                        f"{arm}: whole receipt differs from floored total raw debit")
                require(0 < merge["raw"] <= sort["raw"],
                        f"{arm}: native debit must be positive and within total raw debit")
                require(merge["ranks"] == trace, f"{arm}: rank trace differs from binary merge")
                require(merge["decoded"] == 2 * comparisons * units,
                        f"{arm}: decoded unit count differs from reference")
                require(merge["moves"] == moves, f"{arm}: slot moves differ from reference")
                native_debits.add(merge["raw"])
                volumes.append(f"{units}={merge['decoded']}/{comparisons * units}")
            require(len(native_debits) == 1, f"{method} {count}: native debit changes with length")
            results.append(f"{method} {count}: native raw {native_debits.pop()}, "
                           f"{comparisons} comparisons, {moves} moves, "
                           f"decoded units/unit pairs by length {', '.join(volumes)}")
    return results


def self_test():
    verdict = "test probes::native_sort_probe ... ok\n"
    sort_rows = []
    merge_rows = []
    for method, count, units in sorted(MATRIX):
        native_raw = 16384 * count
        total_raw = 65536 * (count + 1) + 17
        sort_rows.append(dict(method=method, count=count, units=units, raw=total_raw,
                              whole=count + 1, remaining=4095 - count, budget=4096,
                              marker=1))
        merge_rows.append(dict(method=method, count=count, units=units, raw=native_raw,
                               decoded=2 * COMPARISON_COUNTS[count] * units,
                               moves=count * count.bit_length(), ranks=expected_ranks(count)))

    def render(kind, rows):
        return "".join(f"{kind} {json.dumps(row)}\n" for row in rows)

    sort_log = render("SORT1", sort_rows)
    merge_log = render("MERGE1", merge_rows)
    clean = verdict + sort_log
    observed = clean + merge_log
    require(len(verify(clean, observed)) == 4, "positive control failed")

    def alter(kind, rows, **changes):
        return render(kind, [dict(rows[0], **changes), *rows[1:]])

    controls = [
        (clean + verdict, observed, "duplicate verdict"),
        (clean.replace("... ok", "... FAILED"), observed, "failed verdict"),
        (clean + merge_log, observed, "instrumented clean"),
        (clean, clean, "missing observations"),
        (clean, observed + render("MERGE1", merge_rows[:1]), "duplicate arm"),
        (clean, clean + alter("MERGE1", merge_rows, decoded=True), "boolean integer"),
        (clean, clean + alter("MERGE1", merge_rows, extra=1), "extra JSON key"),
        (clean, clean + merge_log.replace('"decoded": ', '"decoded": 0, "decoded": ', 1),
         "duplicate JSON key"),
        (clean, clean + alter("MERGE1", merge_rows, raw=0), "isolated debit mismatch"),
        (clean, clean + alter("MERGE1", merge_rows, ranks="aa" + merge_rows[0]["ranks"][2:]),
         "operand order"),
        (clean, clean + alter("MERGE1", merge_rows, decoded=0), "decoded work"),
        (clean, clean + alter("MERGE1", merge_rows, moves=0), "slot moves"),
        (clean, verdict + alter("SORT1", sort_rows, marker=0) + merge_log, "build mismatch"),
    ]
    for field, value in (("marker", 0), ("remaining", 0), ("whole", 0), ("budget", 0)):
        modified = verdict + alter("SORT1", sort_rows, **{field: value})
        controls.append((modified, modified + merge_log, f"invalid {field}"))
    for raw in (merge_rows[0]["raw"] + 1, sort_rows[0]["raw"] + 1):
        controls.append((clean, clean + alter("MERGE1", merge_rows, raw=raw),
                         "length-sensitive or out-of-range native debit"))
    wrong_raw = sort_rows[0]["raw"] + 65536
    modified = verdict + alter("SORT1", sort_rows, raw=wrong_raw)
    controls.append((modified, modified + merge_log, "misfloored receipt"))
    for clean_case, observed_case, description in controls:
        try:
            verify(clean_case, observed_case)
        except VerificationError:
            continue
        raise VerificationError(f"self-test accepted {description}")
    print(f"Self-test passed with {len(controls)} negative controls.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("logs", nargs="*", metavar="LOG")
    args = parser.parse_args()
    if args.self_test and args.logs or not args.self_test and len(args.logs) != 2:
        parser.error("provide clean.log and observed.log, or --self-test")
    try:
        if args.self_test:
            self_test()
        else:
            for line in verify(*(Path(path).read_text(encoding="utf-8") for path in args.logs)):
                print(line)
    except (OSError, UnicodeError, VerificationError) as exc:
        print(f"Verification failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
