import re
import sys
from pathlib import Path

directory = Path(sys.argv[1])
outcomes = {
    "stock": {4096: (1_555_300_352, 23_732, 1_120_654_082_320), 4097: None},
    "row4097": {
        4096: (1_555_300_352, 23_732, 1_120_821_857_040),
        4097: (1_555_628_032, 23_737, 1_120_821_908_245),
    },
}

digests = set()
for arm, expected in outcomes.items():
    digests.add((directory / f"{arm}-binary.tsv").read_text().split()[0])
    log = (directory / f"{arm}.log").read_text()
    assert "1 passed; 0 failed" in log, arm
    groups = re.split(r"feasibility limit=(\d+) n=(\d+) cold=true ", log)
    assert len(groups) == 7
    for index in range(1, len(groups), 3):
        limit, size = map(int, groups[index:index+2])
        assert limit == (4096 if arm == "stock" else 4097)
        assert size == 4096 + index // 3
        segment = groups[index+2]
        staged = expected[size]
        points = re.findall(r"feasibility next point n=\d+ ordinal=(\d+) receipt=DeliveryReceipt \{ raw: (\d+), whole: (\d+), remaining: (\d+) \}", segment)
        assert points == [("4" if staged else "2", "6311889", "96", "999904")], (arm, size, points)
        if staged is None:
            assert "geometry refusal ordinal=2 predecessor frontier=1 error=Store(Unsupported(\"collection geometry limit\"))" in segment
            assert "order_reads: 0, mutable_order_projections: 0, rows: 0" in segment
            assert "frontier=2 effects=[[0, 41, 21, 0], [0, 41, 21, 0]]" in segment
            assert "feasibility staged" not in segment
            print(f"{arm} {size}: geometry refused, no Map bodies; next point 6,311,889 raw")
            continue
        raw, whole, reserve = staged
        assert f"raw: {raw}, whole: {whole}, remaining: {1_000_000 - whole}" in segment
        assert f"reserve={reserve} spent=0" in segment
        assert f"feasibility publish n={size} result=Ok(())" in segment
        assert f"order_reads: {size}, mutable_order_projections: 0, rows: {size}" in segment
        assert f"slot_kind_reads: {2 * size}, slot_kind_projections: {2 * size}" in segment
        assert "exact-write-set slots=1 pages=1 page_bytes=5120 chunk_extents=2 chunk_bytes=65634 free_segments=1 free_bytes=124 small_bytes=7550 page_edge_bytes=32 record_target_bytes=0 gate_heap_bytes=78460 journal_bytes=1 map_deltas=0" in segment
        assert "frontier=3 effects=[[0, 41, 21, 0], [5, 91], [7, 92]]" in segment
        assert "frontier=4 effects=[[0, 41, 21, 0], [5, 91], [7, 92], [0, 41, 21, 0]]" in segment
        print(f"{arm} {size}: published, {raw} raw/{whole} whole, reserve={reserve}, gate bytes=78460; next point 6,311,889 raw")
assert len(digests) == 2
