"""Check the complete matrix and write one TSV row per measured native call."""
import csv
import re
import sys
from pathlib import Path

columns = ("count", "total", "peak", "temporary_peak", "live", "keys", "spellings", "reads", "names")
writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
writer.writerow(("suite", "case", "view_bytes", "subview", "dense", "edges", "phase", "raw", *columns))
case_start = re.compile(r"native-view case Case \{ size: (\d+), subview: (false|true), dense: (false|true), edges: (\d+) \}")
call = re.compile(r"^hardening-alloc (.*)\nnative-view pid=\d+ phase=([\w-]+).*? raw_16_16=(\d+)", re.M)
mib = 1024 * 1024

for suite, path in zip(("large", "small", "stock"), sys.argv[1:], strict=True):
    log = Path(path).read_text()
    test = {"large": "native_view_large", "small": "native_view_small", "stock": "alloc_stock_eight"}[suite]
    meter = "ironhorse-meter-10" if suite == "stock" else "ironhorse-meter-U1"
    identity = f'test {test} ... native-view meter="{meter}" container=27 row=7 store=39 sqlite=3.45.0 math=libm-0.2.16-soft'
    assert log.count(identity) == 1
    assert log.count("test result: ok. 1 passed; 0 failed;") == 1
    geometries = [(8, "false")]
    if suite in {"small", "large"}:
        geometries.append((mib, "false"))
    if suite == "large":
        geometries.extend([(8, "true"), (100 * mib, "false")])
    expected = [(size, sub, dense, edges) for edges in (0, 1) for size, sub in geometries
                for dense in ("false", "true")]
    if suite == "small":
        expected.extend([(8, "false", "false", 1), (8, "false", "false", 1024)])
    cases = list(case_start.finditer(log))
    assert len(cases) == len(expected)
    for i, (case, fixture) in enumerate(zip(cases, expected, strict=True)):
        size, sub, dense, edges = case.groups()
        assert (int(size), sub, dense, int(edges)) == fixture
        section = log[case.end():cases[i + 1].start() if i + 1 < len(cases) else len(log)]
        rows = call.findall(section)
        phases = ["memory-harden", "short", "exact"]
        if edges == "1024":
            phases.insert(1, "partial")
        assert [phase for _, phase, _ in rows] == phases
        assert len(rows) == section.count("hardening-alloc ")
        for fields, phase, raw in rows:
            metrics = {key: int(val) for key, val in (word.split("=") for word in fields.split())}
            assert set(metrics) == set(columns)
            indexed = tuple(metrics[k] for k in ("keys", "spellings", "reads", "names"))
            assert indexed == ((16, 16, 8, 0) if suite == "stock" else (0, 0, 0, 0))
            assert 0 < metrics["temporary_peak"] <= metrics["peak"] <= metrics["total"]
            assert metrics["live"] <= metrics["peak"]
            if suite != "stock" and edges != "1024":
                assert metrics["temporary_peak"] == (24255 if edges == "0" else 24287)
                assert int(raw) == (23742496 if edges == "0" else 25033472)
            if edges == "1024":
                assert metrics["temporary_peak"] > 24287
            writer.writerow((suite, i + 1, size, sub, dense, edges, phase, raw, *(metrics[k] for k in columns)))
