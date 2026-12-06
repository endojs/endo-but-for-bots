"""Check exact delivery parity and distinguish effective readiness from both mutants."""
from collections import defaultdict
import gzip
from pathlib import Path
import re
import sys


def fields(text):
    return dict(part.split("=", 1) for part in text.split() if "=" in part)


def log_lines(path):
    if path.is_file():
        return path.read_text().splitlines()
    with gzip.open(path.with_suffix(".log.gz"), "rt") as log:
        return log.read().splitlines()


def parse(path):
    state = defaultdict(list)
    observed_results = []
    observed_refusals = []
    active = None
    before = None
    phases = []
    proofs = defaultdict(list)
    hist_record = {}
    for line in log_lines(path):
        if match := re.search(r"case (.+) phase=(\S+)", line):
            active = match.groups()
            phases.append(active)
        elif line.startswith("key begin "):
            assert before is None, (active, line)
            before = (fields(line), [0, 0, 0, 0, 0, 0])
        elif line.startswith("key end "):
            assert before is not None, (active, line)
            end = fields(line)
            start, stats = before
            assert start["site"] == end["site"] and start["id"] == end["id"]
            state[active].append((start, end, tuple(stats)))
            before = None
        elif line.startswith("ready installer ") and before is not None:
            row = fields(line)
            assert row["armed"] == "true"
            stats = before[1]
            stats[0] += 1
            for i, key in enumerate(("surface_rows", "global_rows", "raw", "gross", "polls"), 1):
                stats[i] += int(row[key])
        elif line.startswith("result "):
            observed_results.append(line)
        elif line.startswith("refusal "):
            observed_refusals.append(line)
        elif line.startswith("ready proof ") and active:
            proofs[active].append(fields(line))
        elif line.startswith("history restored "):
            hist_record[active] = fields(line)
    assert before is None
    assert len(observed_results) == 17, path
    assert len(observed_refusals) == 12, path
    return observed_results, observed_refusals, phases, state, proofs, hist_record


def compare_state(baseline, candidate, disabled):
    assert baseline[:3] == candidate[:3] == disabled[:3]
    assert baseline[5] == candidate[5] == disabled[5]
    all_phases = baseline[2]
    for phase in all_phases:
        base_attempts, candidate_attempts, disabled_attempts = (
            build[3][phase] for build in [baseline, candidate, disabled]
        )
        assert len(base_attempts) == len(candidate_attempts) == len(disabled_attempts), phase
        for base, proposed, off in zip(base_attempts, candidate_attempts, disabled_attempts):
            assert base[:2] == proposed[:2] == off[:2], phase
            assert base[2] == off[2], phase
            assert base[0]["site"] == "resolve_at_key", phase
            assert base[2][3:] == proposed[2][3:] == (0, 0, 0), phase


def assert_phases(baseline, candidate):
    for site in ("static", "computed-read", "computed-write"):
        for count in (0, 1, 128):
            case = f"locked site={site} count={count}"
            for phase in ("delivery", "one-short", "exact", "recovery"):
                key = (case, phase)
                base, new = baseline[3][key], candidate[3][key]
                if site == "static":
                    assert not base and not new, key
                    continue
                assert len(base) == len(new) == 1, key
                assert base[0][2][:3] == ((1, 822, 140) if count else (1, 0, 0)), key
                assert new[0][2][:3] == (0, 0, 0), key
                initial, final, _ = new[0]
                assert int(final["floor"]) - int(initial["floor"]) == count, key
                assert final["floor"] == final["table"], key

    for layout in ("canonical", "duplicate", "reduced-floor"):
        for phase in ("funded", "one-short", "exact"):
            key = (f"historical layout={layout}", phase)
            base, new = baseline[3][key], candidate[3][key]
            assert len(base) == len(new) == 1, key
            assert base[0][2][1:3] == (822, 140), key
            if layout == "canonical":
                assert new[0][2][:3] == (0, 0, 0), key
            else:
                assert new[0][2][:3] == base[0][2][:3], key
                initial, final, _ = new[0]
                assert int(initial["floor"]) + 1 < int(initial["table"]), key
                assert final["floor"] == final["table"], key
            assert candidate[4][key][-1]["established"] == str(layout == "canonical").lower()

    key = ("unlocked computed=true", "delivery")
    assert len(baseline[3][key]) == len(candidate[3][key]) == 1
    assert baseline[3][key][0][2] == candidate[3][key][0][2]
    assert all(value > 0 for value in candidate[3][key][0][2][:3])


def print_observations(label, build):
    for phase in build[2]:
        for start, end, stats in build[3][phase]:
            span = f"{start['floor']}->{end['floor']}"
            table = f"{start['table']}->{end['table']}"
            print(label, *phase, start["site"], span, table, *stats, sep="\t")


logs = Path(sys.argv[1])
baseline, candidate, disabled = [parse(logs / f"{name}.log") for name in
                                ("baseline", "candidate", "disabled")]
compare_state(baseline, candidate, disabled)
assert_phases(baseline, candidate)
skip = log_lines(logs / "skip.log")
assert "  left: [7]" in skip and " right: [31]" in skip
assert any(line.startswith("key begin site=resolve_at_key") for line in skip)
assert not any(line.startswith("ready installer armed=true") for line in skip)

print("build\tcase\tphase\tsite\tfloor\ttable\tinstaller_calls\tsurface\tglobals\traw\tgross\tpolls")
for name, build in (("baseline", baseline), ("candidate", candidate), ("disabled", disabled)):
    print_observations(name, build)
