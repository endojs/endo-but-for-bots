"""Join Endo input receipts to the hardener samples inside each call boundary."""
from pathlib import Path
import re
import sys

INPUT = re.compile(
    r"m3-input size=(\d+) history=([\w-]+) phase=([\w-]+) ordinal=(\d+)"
    r" name=([ab]) fuel=(\d+)"
)
PASS = re.compile(r"Ok\(DeliveryReceipt \{ raw: (\d+), whole: (\d+), remaining: (\d+) \}\)")
FUEL = re.compile(
    r"Err\(Fuel \{ attempted_raw: Some\((\d+)\), attempted_whole: Some\((\d+)\),"
    r" last_settled_raw: (\d+), remaining: (\d+) \}\)"
)
SUMMARY = re.compile(
    r"harden_with_prefix view=(\d+) raw=(\d+) whole=(\d+) retry=(.*) probe=(.*)"
)
COUNTERS = ("count", "total", "peak", "temporary_peak", "live", "keys", "spellings", "reads", "names")
EXPECTED = (
    ("resident", "funded-prefix", 2, "a"),
    ("resident", "funded", 3, "b"),
    ("resident-retry", "prefix", 2, "a"),
    ("resident-retry", "one-short", 3, "b"),
    ("resident-retry", "exact", 3, "b"),
    ("fresh-retry", "prefix", 2, "a"),
    ("fresh-retry", "one-short", 3, "b"),
    ("fresh-retry", "exact", 3, "b"),
)


def ingest(path):
    current = None
    rows = []
    summaries = []
    lines = Path(path).read_text().splitlines()
    for line in lines:
        if match := INPUT.fullmatch(line):
            assert current is None
            size, history, phase, ordinal, name, fuel = match.groups()
            current = (int(size), history, phase, int(ordinal), name, int(fuel))
            entries = 0
            counters = []
            harden_returns = []
        elif line == "m3-harden-entry":
            assert current is not None
            entries += 1
        elif line.startswith("hardening-alloc "):
            assert current is not None
            values = dict(part.split("=") for part in line.split()[1:])
            assert tuple(values) == COUNTERS
            counters.append(tuple(map(int, values.values())))
        elif line.startswith("m3-harden-return "):
            assert current is not None
            value = line.removeprefix("m3-harden-return ")
            assert value in {"true", "false"}
            harden_returns.append(value)
        elif line.startswith("m3-result "):
            assert current is not None
            assert entries == len(counters) == len(harden_returns) <= 1, (line, entries, counters, harden_returns)
            result = line.removeprefix("m3-result ")
            if match := PASS.fullmatch(result):
                raw, whole, remaining = map(int, match.groups())
                settled = "-"
                outcome = "returned"
            else:
                match = FUEL.fullmatch(result)
                assert match, result
                raw, whole, settled, remaining = map(int, match.groups())
                outcome = "fuel-refused"
            rows.append((*current, outcome, raw, whole, settled, remaining, entries, *(harden_returns or ["-"]), *(
                counters[0] if counters else ["-"] * len(COUNTERS)
            )))
            current = None
        elif match := SUMMARY.fullmatch(line):
            summaries.append(match.groups())
    assert current is None
    assert len(rows) == 16 and len(summaries) == 2
    assert any("test result: ok. 1 passed;" in line for line in lines)
    for size, start in ((104857600, 0), (8, 8)):
        cases = rows[start:start + 8]
        assert all(row[0] == size for row in cases)
        assert tuple(row[1:5] for row in cases) == EXPECTED
        assert all(row[11] == 0 for row in cases if row[4] == "a")
        assert all(row[11] == 1 for row in cases if row[2] in {"funded", "exact"})
        assert all(row[6] == "fuel-refused" for row in cases if row[2] == "one-short")
        assert cases[0][6:] == cases[2][6:] == cases[5][6:]
        assert cases[1][7:9] == cases[4][7:9] == cases[7][7:9]
        assert cases[3][6:11] == cases[6][6:11]
        assert cases[4][6:11] == cases[7][6:11]
    return rows, summaries


def main():
    rows, summaries = ingest(sys.argv[1])
    if len(sys.argv) > 2:
        before = [match.groups() for line in Path(sys.argv[2]).read_text().splitlines()
                  if (match := SUMMARY.fullmatch(line))]
        assert before == summaries, (before, summaries)
    headers = ("view_bytes", "history", "phase", "ordinal", "input", "budget_whole",
               "outcome", "receipt_or_attempt_raw", "receipt_or_attempt_whole",
               "last_settled_raw", "remaining_whole", "harden_entries", "harden_returned_ok", *COUNTERS)
    for row in [headers, *rows]:
        print("\t".join(map(str, row)))


if __name__ == "__main__":
    main()
