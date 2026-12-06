"""Check the archived release logs independently of the Rust assertions."""
import re
import sys
from pathlib import Path

logs = Path(sys.argv[1])
revision = (logs / "revision.txt").read_text().strip()
assert revision == "b1cf002be68d4efc6b094df850ed590eeeb46ff9"
controls = (logs / "controls.log").read_text()
sqlite = (logs / "sqlite-million.log").read_text()
memory = (logs / "memory-million.log").read_text()
assert "test result: ok. 9 passed; 0 failed; 3 ignored;" in controls
for log in [sqlite, memory]:
    assert "test result: ok. 1 passed; 0 failed; 0 ignored;" in log
assert "lost committed SQLite publish reply; authoritative reopened frontier=3" in sqlite
assert 'geometry refusal ordinal=9 predecessor frontier=8 error=Store(Unsupported("collection geometry limit"))' in sqlite
assert "collection-only=1116708536320 pre-stage=1119285638180 complete=1120443885829" in controls
assert "collection-only=373837906318696 pre-stage=373840483420556 complete=373841641668205" in controls

def parse_receipts(log, label):
    line = next(line for line in log.splitlines() if line.startswith(label))
    return [tuple(map(int, pair)) for pair in re.findall(r"raw: (\d+), whole: (\d+)", line)]

expected = [(6_311_889, 96), (8_704_721, 132), (18_067_746, 275),
            (327_892_402_176, 5_003_241), (7_540_865, 115), (8_544_168, 130), (0, 0)]
assert parse_receipts(sqlite, "million collection receipts") == expected
assert parse_receipts(memory, "million uninterrupted MemoryStore receipts") == expected
assert [line for line in sqlite.splitlines() if line.startswith("publish transaction=8 ")] == [
    next(line for line in memory.splitlines() if line.startswith("publish transaction=8 "))
] * 3  # row-over-limit fork, retained retired generation, pruned retired generation

def read_stats(close):
    line = next(line for line in sqlite.splitlines() if line.startswith(f"million SQLite before close {close}:"))
    return {key: int(value) for key, value in re.findall(r"(\w+): (\d+)", line)}

assert read_stats(1)["rows"] == 1
collection = read_stats(4)
assert collection["order_reads"] == 4_000_000
assert collection["rows"] == 4_000_001
assert collection["slot_kind_reads"] == 8_000_002
assert collection["slot_record_update_attempts"] == 1
print(f"{revision}: 9 nonignored tests, both million controls, exact absolute receipt and effect parity")
print(f"Measured SQLite collection interval: {collection}")
