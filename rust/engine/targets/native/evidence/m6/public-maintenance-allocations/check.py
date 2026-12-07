#!/usr/bin/env python3
"""Verify public histories and summarize origin-attributed Rust heap requests by call."""
from pathlib import Path
import re
import sys

BACKENDS = ("memory", "sqlite")
PHASES = ("collect", "publish-collection", "notify", "publish-notify", "repeat", "publish-repeat")
PATTERN = re.compile(r"^ALLOC (\w+) ([\w-]+) (\d+) (\d+) (\d+) (\d+)$", re.M)


def read(path):
    s = path.read_text()
    assert re.search(r"test result: ok\. 1 passed; 0 failed;", s), path
    records = {}
    for backend, phase, *numbers in PATTERN.findall(s):
        key = (backend, phase)
        assert key not in records
        count, requested, peak, retained = map(int, numbers)
        assert count > 0 and requested >= peak >= retained >= 0, (path, key, numbers)
        records[key] = (count, requested, peak, retained)
    witness = [line for line in s.splitlines() if line.startswith((
        "public scale profile=", "public group live=", "public suffix live=", "sqlite cold key_reads="))]
    assert len(witness) == 4, (path, witness)
    return records, witness


def main(directory):
    assert __debug__
    print("shape\tsize\trepetition\tbackend\tphase\tallocations\trequested_bytes\tpeak_new_live_bytes\tnew_live_at_return_bytes")
    for shape in ("fulfill", "reject"):
        for size in ("1024", "million"):
            control, expected = read(directory / f"control-{shape}-{size}.log")
            assert not control
            for name in ("observed", "repeat"):
                sample, witness = read(directory / f"{name}-{shape}-{size}.log")
                assert witness == expected
                assert set(sample) == {(b, p) for b in BACKENDS for p in PHASES}
                for b in BACKENDS:
                    assert sample[b, "collect"][2] > sample[b, "repeat"][2]
                    for p in PHASES:
                        print(shape, size, name, b, p, *sample[b, p], sep="\t")


    trace_path = directory / "trace.log"
    if trace_path.exists():
        _, trace_witness = read(trace_path)
        _, expected = read(directory / "control-fulfill-million.log")
        assert trace_witness == expected
        trace = trace_path.read_text()
        stacks = re.split(r"^notification allocation (\d+) bytes$", trace, flags=re.M)
        assert len(stacks) == 5, "expected one large request per backend"
        for size, stack in zip(stacks[1::2], stacks[2::2]):
            assert int(size) >= 1_000_000
            assert "PropertyIndex::publish" in stack and "cleanup_finalization_registries" in stack


if __name__ == "__main__":
    main(Path(sys.argv[1]))
