"""Report IH-RECOVERY-OBJECTS-1 reads with the test-only SQLite VFS worker.

Run from the repository root after building the sqlite-fault fixture:
    python3 -B rust/engine/targets/native/test_worker_objects.py --worker /path/to/probe

The counts cover xRead requests to the database and WAL, including metadata
and short reads. The marker phase includes the worker's collection step.
"""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory

from measure_sparse_checkpoint import expect, publish, request
from test_worker_reads import finish, measure_reads, traced_worker

COUNT = 100_000
SHAPES = {
    "head": (
        "globalThis.head = null;",
        "globalThis.head = { marker: i, previous: head };",
        "head.marker",
    ),
    "array": (
        "globalThis.objects = [];",
        "objects[i] = { marker: i, previous: i === 0 ? null : objects[i - 1] };",
        f"objects[{COUNT - 1}].marker",
    ),
}


def seed_objects(binary, directory, shape):
    initialize, append, marker = SHAPES[shape]
    (directory / "boot.js").write_text(
        f"{initialize}\n"
        f"for (let i = 0; i < {COUNT}; i++) {{\n  {append}\n}}\n"
        f"globalThis.thixotropeTakeOutbound = () => [{marker}];\n",
        encoding="utf-8",
    )
    heap, token, *_ = publish(binary, directory)
    return heap, token


def measure_object_probe(binary, heap, token, *, eager_marker=None):
    """Use a private copy and a fresh trace for every worker, including paired runs."""
    digest = hashlib.sha256(heap.read_bytes()).digest()
    with TemporaryDirectory() as scratch:
        copy = Path(scratch) / "objects.sqlite"
        shutil.copyfile(heap, copy)
        mode, op, source = "resume", "deliver", "void 0;"
        if eager_marker is not None:
            mode, op, source = None, "eval", f"JSON.stringify([{eager_marker}])"
        phases = {}
        with traced_worker(binary, copy, mode, "objects") as (proc, ready, trace):
            expect(ready["token"], token)
            measure_reads(trace, phases, "ready")
            result, _ = request(proc, op, source=source)
            expect(json.loads(result["result"]), [COUNT - 1])
            measure_reads(trace, phases, "marker")
            finish(proc, close=mode is not None)
            measure_reads(trace, phases, "close")
        expect(copy.with_name(f"{copy.name}-wal").exists(), False)
        expect(hashlib.sha256(copy.read_bytes()).digest(), digest)
        return phases


def verify_object_reads(binary, shape):
    with TemporaryDirectory() as scratch:
        heap, token = seed_objects(binary, Path(scratch), shape)
        return {
            "shape": shape, "count": COUNT, "database_bytes": heap.stat().st_size,
            "standalone": measure_object_probe(binary, heap, token, eager_marker=SHAPES[shape][2]),
            "supervised": measure_object_probe(binary, heap, token),
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--worker", required=True, type=Path)
    binary = parser.parse_args().worker.resolve(strict=True)
    for shape in SHAPES:
        print(json.dumps(verify_object_reads(binary, shape)), flush=True)


if __name__ == "__main__":
    main()
