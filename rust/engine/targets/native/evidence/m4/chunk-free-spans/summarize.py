"""Verify native nonempty free-span work and extract deterministic rows."""
from pathlib import Path
import sys

WIDTH = 65536
FIELDS = (
    "headers", "reader_rows", "reader_bytes", "cache_hits", "arena_rows",
    "arena_bytes", "reuse_bytes", "append_bytes", "export_scan", "export_copy",
    "source_rows", "source_bytes",
)


def fields(line):
    return dict(token.split("=", 1) for token in line.split() if "=" in token)


def check(info, work, result):
    mib = int(info["mib"])
    layout = info["layout"]
    extents = mib * 1024 * 1024 // WIDTH
    holes = 1 if layout in ("Early", "Late") else extents - 1
    expected_extent = {"Early": 1, "Late": extents - 2, "Many": 3, "Exact": 3}[layout]
    expected_span = 12 if layout == "Exact" else 16
    next_extent = extents if holes == 1 else 5
    ceiling_extent = expected_extent if holes == 1 else 2
    assert int(info["holes"]) == holes
    assert int(info["best_header"]) == WIDTH * expected_extent
    assert int(info["best_span"]) == expected_span
    assert int(info["next_header"]) == WIDTH * next_extent
    assert int(info["ceiling_header"]) == WIDTH * ceiling_extent
    assert result == {"oracle": "match", "old_payload_bytes": "8",
                      "first_dirty": "1", "repeat_dirty": "2"}

    cold = {"headers": 2 * extents, "reader_rows": extents,
            "reader_bytes": extents * WIDTH, "cache_hits": extents + holes}
    selected = {"arena_rows": 1, "arena_bytes": WIDTH, "reuse_bytes": expected_span}
    expected = {
        "attach": {},
        "preflight": cold,
        "allocate-after-preflight": selected,
        "export-first": {"export_scan": 1, "export_copy": WIDTH},
        "warm-repeat": {"append_bytes": 12} if holes == 1 else selected,
        "export-both": {"export_scan": 2, "export_copy": WIDTH + 12 if holes == 1 else 2 * WIDTH},
        "cold-allocate": cold | selected,
        "ceiling-preflight-refused": cold,
        "ceiling-preflight-exact": {},
        "address-limit-exclusive": {},
        "address-limit-next": {},
        "ceiling-allocate": selected | {"reuse_bytes": 16 if holes == 1 else 20},
    }
    assert tuple(work) == tuple(expected)
    for phase, actual in work.items():
        want = dict.fromkeys(FIELDS, 0) | expected[phase]
        want["source_rows"] = want["reader_rows"] + want["arena_rows"]
        want["source_bytes"] = want["reader_bytes"] + want["arena_bytes"]
        assert actual == want, (info, phase, actual, want)
        print(mib, layout, holes, expected_extent, next_extent, ceiling_extent,
              phase, *(actual[key] for key in FIELDS), sep="\t")
    return mib, layout


lines = Path(sys.argv[1]).read_text().splitlines()
assert any("test result: ok. 1 passed" in line for line in lines)
print("mib\tlayout\tholes\tfirst_extent\trepeat_extent\tceiling_extent\tphase\t"
      + "\t".join(FIELDS))
cases = []
for line in lines:
    if line.startswith("case "):
        info = fields(line)
        work = {}
    elif line.startswith("work "):
        phase = line.split()[1]
        assert phase not in work
        work[phase] = {field: int(value) for field, value in fields(line).items()}
    elif line.startswith("result "):
        cases.append(check(info, work, fields(line)))
assert cases == [(mib, layout) for mib in (1, 16, 128)
                 for layout in ("Early", "Late", "Many", "Exact")]
