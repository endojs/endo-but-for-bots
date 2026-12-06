"""Reconcile native chunk counters and match the observer with the baseline."""
from pathlib import Path
import sys

WIDTH = 65536
PHASES = (
    "attach-edit", "clean-export", "read-cold", "read-warm", "write-repeat",
    "edit-export", "edit-clear", "cleared-export", "edit-close", "attach-alloc",
    "alloc-first", "alloc-second", "alloc-export", "alloc-close",
)
FIELDS = (
    "placeholder", "initialized", "range_visits", "arena_reads", "arena_bytes",
    "reader_visits", "reader_reads", "reader_bytes", "reader_resident",
    "reader_cache", "header_blocks", "viewed", "export_scan", "export_copy",
    "clear_scan", "append_copy", "source_reads", "source_bytes",
)


def fields(tokens):
    return dict(token.split("=", 1) for token in tokens)


def read(path):
    cases = {}
    order = []
    lines = Path(path).read_text().splitlines()
    for line in lines:
        if line.startswith("case "):
            case = fields(line.split()[1:])
            key = (int(case["mib"]), case["geometry"])
            assert key not in cases
            work = {}
            result = None
        elif line.startswith("work "):
            _, phase, *tokens = line.split()
            assert phase not in work
            work[phase] = {name: int(value) for name, value in fields(tokens).items()}
        elif line.startswith("result "):
            assert result is None and tuple(work) == PHASES
            result = fields(line.split()[1:])
            cases[key] = (work, result)
            order.append(key)
    assert any("test result: ok. 1 passed" in line for line in lines), path
    assert order == [(mib, geometry) for mib in (1, 16, 128)
                     for geometry in ("sparse", "dense")]
    return cases


def expected(total, dense):
    extents = total // WIDTH
    blocks = extents + 1 if dense else 3
    reader = extents if dense else 2
    attached = {"placeholder": total, "initialized": 3 * extents}
    return {
        "attach-edit": attached,
        "clean-export": {"export_scan": extents},
        "read-cold": {"range_visits": 2, "arena_reads": 1, "arena_bytes": WIDTH, "viewed": 12},
        "read-warm": {"range_visits": 2, "viewed": 12},
        "write-repeat": {"range_visits": 10, "viewed": 28},
        "edit-export": {"range_visits": 1, "viewed": WIDTH,
                        "export_scan": extents, "export_copy": WIDTH},
        "edit-clear": {"clear_scan": extents},
        "cleared-export": {"export_scan": extents},
        "edit-close": {},
        "attach-alloc": attached,
        "alloc-first": {"range_visits": 1, "arena_reads": 1, "arena_bytes": WIDTH,
                        "reader_visits": blocks, "reader_reads": reader,
                        "reader_bytes": reader * WIDTH, "reader_cache": 1,
                        "header_blocks": blocks, "append_copy": 12},
        "alloc-second": {"append_copy": 12},
        "alloc-export": {"viewed": 24, "export_scan": extents + 1, "export_copy": 24},
        "alloc-close": {},
    }


baseline, observed = map(read, sys.argv[1:])
print("mib\tgeometry\tphase\t" + "\t".join(FIELDS))
for (mib, kind), (work, result) in observed.items():
    total = mib * 1024 * 1024
    baseline_work, baseline_result = baseline[(mib, kind)]
    assert baseline_result == result
    assert result == {
        "selected": "8", "edit_payload": "8", "append_payload": "16",
        "append_first": str(total + 4), "append_second": str(total + 16),
        "edit_export": str(WIDTH), "append_export": "24",
        "initial_capacity": result["initial_capacity"],
        "grown_capacity": result["grown_capacity"],
    }
    assert int(result["initial_capacity"]) >= total
    assert int(result["grown_capacity"]) >= total + 12
    oracle = expected(total, kind == "dense")
    for phase, actual in work.items():
        want = dict.fromkeys(FIELDS, 0) | oracle[phase]
        want["source_reads"] = want["arena_reads"] + want["reader_reads"]
        want["source_bytes"] = want["arena_bytes"] + want["reader_bytes"]
        assert actual == want, (mib, kind, phase, actual, want)
        assert baseline_work[phase]["source_reads"] == actual["source_reads"]
        assert baseline_work[phase]["source_bytes"] == actual["source_bytes"]
        print(mib, kind, phase, *(actual[field] for field in FIELDS), sep="\t")
