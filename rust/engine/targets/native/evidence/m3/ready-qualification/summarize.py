"""Check qualification observations and reduce raw traces to a comparison table."""

from collections import defaultdict
from pathlib import Path
import sys


def records(line):
    return dict(word.split("=", 1) for word in line.split() if "=" in word)


def trace(path):
    cases = {}
    phase = None
    key = None
    cancellation = None
    profile = None
    for line in path.read_text().splitlines():
        if "case store=" in line:
            case = records(line)
            key = (case["store"], case["site"], int(case["names"]))
            assert key not in cases
            cases[key] = defaultdict(lambda: defaultdict(list))
            phase = "seed"
        elif line.startswith("phase "):
            phase = line.split()[1]
        elif line.startswith("ready cancellation "):
            cancellation = records(line)
        elif "profile retained_reader_frontier=" in line or "profile foreign_reader_refused=" in line:
            profile = records(line)
        elif key and line.startswith("result "):
            cases[key][phase]["result"].append(records(line))
            key = None
        elif key and line.startswith(("probe ", "ready ", "refusal ")):
            prefix, event, *_ = line.split()
            rule = event if prefix != "refusal" else "fuel"
            row = records(line)
            cases[key][phase][rule].append(row)
    return cases, cancellation, profile


def one(phase, event):
    [row] = phase[event]
    return row


def fields(phase):
    return {field: one(phase, field) for field in ("entry", "attach")}


def work(phase):
    calls = [row for row in phase["installer"] if row["armed"] == "true"]
    return tuple(sum(int(call[key]) for call in calls)
                 for key in ("surface_rows", "global_rows", "raw", "gross", "polls"))


def proof(phase):
    success = [row for row in phase["proof"] if row["established"] == "true"]
    return (
        len(success),
        sum(int(row["lookups"]) for row in success),
        sum(int(row["history"]) for row in success),
    )


def state(phase, event, key):
    return tuple(map(int, one(phase, event)[key].split(":")))


def control_lines(directory, variant, expected):
    all_controls = []
    for mode in ("retained", variant, "disabled", "unsafe"):
        if all_controls:
            all_controls.append("")
        all_controls.append(f"{mode}:")
        in_history = False
        history = []
        for line in (directory / f"{mode}.log").read_text().splitlines():
            if line.startswith("history case="):
                in_history = True
                history = []
            if (
                line.startswith((
                    "ready cancellation", "cancellation retry", "history ",
                    "locked=false enabled=true", "  left:", " right:",
                ))
                or (in_history and line.startswith("ready proof "))
                or "profile retained_reader_frontier=" in line
                or "profile foreign_reader_refused=" in line
            ):
                all_controls.append(line)
            if in_history and line.startswith("ready proof "):
                history.append(records(line))
            if line.startswith("history result="):
                assert "raw=18261328 emitted=[7,1,3]" in line
                assert len(history) == (0 if mode == "retained" else expected[0])
                assert all(row["established"] == "true" and row["lookups"] == "1024"
                           and row["history"] == "70" for row in history)
                in_history = False
    return all_controls


def main():
    directory = Path(sys.argv[1])
    variant = sys.argv[2] if len(sys.argv) > 2 else "candidate"
    assert variant in ("candidate", "intermediate")
    expected = (1, 1024, 70) if variant == "candidate" else (2, 2048, 140)
    controls = control_lines(directory, variant, expected)
    if len(sys.argv) > 3:
        assert sys.argv[3] == "controls"
        print("\n".join(controls))
        return
    retained, candidate, disabled = (
        trace(directory / f"{name}.log") for name in ("retained", variant, "disabled")
    )
    assert retained[1] == candidate[1] == disabled[1] and retained[1]
    assert retained[2] == {"retained_reader_frontier": "1"}
    assert candidate[2] == {"foreign_reader_refused": "true", "boundary": "sqlite-open"}
    negative = (directory / "unsafe.log").read_text()
    assert all(marker in negative for marker in ("left: [7]", "right: [31]", "test result: FAILED"))
    cases, _, _ = retained
    assert len(cases) == 24 and cases.keys() == candidate[0].keys() == disabled[0].keys()
    print("store\tsite\tnames\trestored_floor\trestored_names\trelinked_floor\t"
          "relinked_names\tafter_floor\tafter_names\twhole\traw\tgross\t"
          "refused_raw\tlast_settled\tproof_derivations\tproof_name_probes\t"
          "proof_history_probes\tretained_surface_rows\tcandidate_surface_rows\t"
          "disabled_surface_rows\tretained_global_rows\tcandidate_global_rows\t"
          "disabled_global_rows\treopened")
    for key in cases:
        store, site, count = key
        before, after, without = (run[0][key] for run in (retained, candidate, disabled))
        for phase in ("funded", "cold-exact", "private-recovery", "cold-post-publication"):
            for other in (after, without):
                assert before[phase]["entry"] == other[phase]["entry"], (key, phase)
                assert before[phase]["attach"] == other[phase]["attach"], (key, phase)
        for other in (after, without):
            assert before["one-short"]["fuel"] == other["one-short"]["fuel"], key
            assert before["dispatch-bound"]["refusal"] == other["dispatch-bound"]["refusal"], key
            assert before["cold-post-publication"]["result"] == other["cold-post-publication"]["result"], key

        exact = before["cold-exact"]
        refused = one(before["one-short"], "fuel")
        result = one(before["cold-post-publication"], "result")
        restored, relinked, end = (state(exact, "entry", name)
                                  for name in ("before", "relinked", "after"))
        assert restored[0] + 1 == restored[1] and relinked[0] == relinked[1], key
        assert end[1] == relinked[1] + count, key
        assert end[1] - end[0] == (count if site == "source-miss" else 0), key
        assert state(before["cold-post-publication"], "attach", "state") == end, key
        assert result["raw"] == one(exact, "entry")["raw"], key
        assert result["replay_gross"] == one(exact, "entry")["gross"], key
        assert result["replay_dispatches"] == one(exact, "entry")["dispatches"], key
        measured = "private-recovery"
        physical = [work(trace[measured]) for trace in (before, after, without)]
        assert all(part[2:] == (0, 0, 0) for part in physical), (key, physical)
        assert physical[0] == physical[2], key
        if count and site != "source-miss":
            assert physical[0][:2] == (822, 140), (key, physical)
            assert physical[1][:2] == (0, 0), (key, physical)
            for choice in (after, without):
                preparation = one(choice[measured], "preparation")
                assert preparation["floor"] == f"{relinked[0]}->{end[0]}"
                assert tuple(preparation.get(field) for field in ("raw", "gross", "polls")) == (
                    "0", "0", "0"
                )
        else:
            assert all(part[:2] == (0, 0) for part in physical), (key, physical)
        derivations = proof(after[measured])
        assert derivations == expected and derivations == proof(without[measured]), (
            key, derivations
        )
        print("\t".join(map(str, (
            store, site, count, *restored[:2], *relinked[:2], *end[:2], result["whole"],
            result["raw"], result["replay_gross"], refused["attempted"], refused["settled"],
            *derivations, *(item[0] for item in physical), *(item[1] for item in physical),
            result["reopened"],
        ))))


if __name__ == "__main__":
    main()
