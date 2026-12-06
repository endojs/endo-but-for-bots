"""Compare the paired raw arena runs with and without the aligned append fix."""
from pathlib import Path
import sys

WIDTH = 65536
BYTES = 128 * 1024 * 1024
EXTENTS = BYTES // WIDTH


def fields(line):
    return dict(token.split("=", 1) for token in line.split() if "=" in token)


def read(path):
    cases = {}
    lines = Path(path).read_text().splitlines()
    for line in lines:
        if line.startswith("case "):
            case = fields(line)
            key = (case["geometry"], case["hint"])
            assert case["mib"] == "128" and key not in cases
            case = cases[key] = {"work": {}}
        elif line.startswith("work "):
            phase = line.split()[1]
            assert phase not in case["work"]
            case["work"][phase] = {k: int(v) for k, v in fields(line).items()}
        elif line.startswith("tail "):
            case["tail"] = fields(line)["resident"]
        elif line.startswith("result "):
            case["result"] = fields(line)
    assert any("test result: ok. 1 passed" in line for line in lines), path
    assert list(cases) == [(geometry, hint) for geometry in ("sparse", "dense")
                           for hint in ("false", "true")]
    return cases


before, after = map(read, sys.argv[1:])
print("geometry\thint\tbuild\theader_blocks\treader_rows\tarena_rows\tbacking_bytes"
      "\told_tail_resident\tplaceholder_bytes\tdirectory_entries\tclean_scan\tedit_scan"
      "\tclear_scan\tappend_export_scan\tappend_export_bytes\tselected_payload_bytes")
for (geometry, hint), old in before.items():
    new = after[(geometry, hint)]
    assert old["result"] == new["result"]
    assert old["result"]["selected"] == "8"
    assert int(old["result"]["append_first"]) == BYTES + 4
    assert int(old["result"]["append_second"]) == BYTES + 16
    assert len(old["work"]) == len(new["work"]) == 14
    assert old["tail"] == "true" and new["tail"] == "false"
    old_work, new_work = old["work"], new["work"]
    assert {k: v for k, v in old_work.items() if k != "alloc-first"} == {
        k: v for k, v in new_work.items() if k != "alloc-first"
    }
    expected = dict(old_work["alloc-first"])
    for key in ("range_visits", "arena_reads", "source_reads"):
        expected[key] -= 1
    for key in ("arena_bytes", "source_bytes"):
        expected[key] -= WIDTH
    assert expected == new_work["alloc-first"]
    for build, case in (("before", old), ("after", new)):
        work = case["work"]
        alloc = work["alloc-first"]
        headers = 0 if hint == "true" else (EXTENTS + 1 if geometry == "dense" else 3)
        reader_reads = 0 if hint == "true" else (EXTENTS if geometry == "dense" else 2)
        assert alloc["header_blocks"] == headers
        assert alloc["reader_reads"] == reader_reads
        assert alloc["reader_bytes"] == reader_reads * WIDTH
        assert alloc["arena_reads"] == int(build == "before")
        assert alloc["source_reads"] == alloc["reader_reads"] + alloc["arena_reads"]
        assert alloc["source_bytes"] == alloc["reader_bytes"] + alloc["arena_bytes"]
        assert alloc["append_copy"] == 12
        assert work["attach-alloc"]["placeholder"] == BYTES
        assert work["attach-alloc"]["initialized"] == 2 * EXTENTS
        assert work["attach-alloc"]["source_reads"] == 0
        assert work["read-cold"]["viewed"] == work["read-warm"]["viewed"] == 12
        assert work["read-cold"]["source_bytes"] == WIDTH
        assert work["read-warm"]["source_bytes"] == 0
        assert work["clean-export"]["export_scan"] == 0
        assert work["edit-export"]["export_scan"] == 1
        assert work["edit-clear"]["clear_scan"] == 1
        assert work["alloc-export"]["export_scan"] == 1
        assert work["alloc-export"]["export_copy"] == 24
        print(geometry, hint, build, headers, reader_reads, alloc["arena_reads"],
              alloc["source_bytes"], case["tail"], work["attach-alloc"]["placeholder"],
              work["attach-alloc"]["initialized"], work["clean-export"]["export_scan"],
              work["edit-export"]["export_scan"], work["edit-clear"]["clear_scan"],
              work["alloc-export"]["export_scan"], work["alloc-export"]["export_copy"],
              case["result"]["selected"], sep="\t")
