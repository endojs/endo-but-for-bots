#!/usr/bin/env python3
"""Collect a verified child and its object-valued Map, then call its closure after restart."""

import argparse
from contextlib import closing
import json
from pathlib import Path
import re
import runpy
import shutil
import sqlite3
import struct
import tempfile

from store_shape import check_store

HERE = Path(__file__).resolve().parent
closure = runpy.run_path(str(HERE.parent / "native-aot-indexed-closure" / "run.py"))
trial = closure["trial"]
from grouped import BATCH_KEY, EFFECT, PROOF, STATE_HEADER, STATE_KEY


def state(db, frontier, outputs, predecessor):
    """Independently read the committed frontier and each ordered output occurrence."""
    with closing(sqlite3.connect(db.resolve().as_uri() + "?mode=ro", uri=True)) as conn:
        rows = dict(conn.execute(
            "SELECT key,value FROM meta WHERE key LIKE ? ORDER BY key",
            ("native-publication:fixture-v1:%",),
        ))
    metadata = rows[STATE_KEY]
    magic, head, revision, _, cursor = STATE_HEADER.unpack_from(metadata)
    assert magic == b"M3-fixture-v1" and cursor == revision == frontier
    transaction_size, = struct.unpack_from(">Q", metadata, STATE_HEADER.size)
    offset = STATE_HEADER.size + 8 + transaction_size
    assert metadata[offset] == int(frontier != 0)
    if frontier:
        proof = PROOF.unpack_from(metadata, offset + 1)
        marker, before, base_revision, after, committed, _ = proof
        assert marker == bytes([frontier]) * 16 and before != after
        assert (base_revision, committed, after) == (frontier - 1, frontier, head)
        if frontier == 1:
            assert before == predecessor
        offset += PROOF.size
    assert metadata[offset + 1:] == b"\x00"  # No consumer disposition on this history.
    batches = [(key, value) for key, value in rows.items() if key.startswith(BATCH_KEY)]
    assert len(batches) == len(outputs)
    for i, ((key, value), records) in enumerate(zip(batches, outputs, strict=True), start=2):
        marker, before, base_revision, after, committed, _ = PROOF.unpack_from(value)
        assert key == f"{BATCH_KEY}{i:016x}" and marker == bytes([i]) * 16
        assert base_revision == i - 1 and committed == i and before != after
        assert before == predecessor
        predecessor = after
        expected = b"".join(EFFECT.pack(7, len(record)) + bytes(record) for record in records)
        assert value[PROOF.size:] == expected
    if batches:
        assert predecessor == head and PROOF.unpack_from(batches[-1][1]) == proof
    return head


def check(directory, writer, atoms, combined, binding, objects, size, outputs):
    database = directory / f"closure-collect-{size}.sqlite"
    mode = ("collect-closure", binding, str(size), "objects", objects)

    def run(db, start, end):
        return trial["consume"](writer, db, atoms, "fulfill", start, end, combined, mode=mode)

    empty, setup = run(database, 0, 0)
    assert empty == []
    identity = closure["point_trace"](setup, 0, 0)
    original = state(database, 0, [], None)
    collected, report = run(database, 0, 1)
    details = re.search(r"closure collected size=(\d+) collections=(\d+) slots=(\d+) live=(\d+) free=(\d+) chunks=(\d+)", report)
    assert details and int(details[1]) == size and int(details[2]) == 1
    assert int(details[3]) == int(details[4]) + int(details[5])
    assert len(collected) == 1 and collected[0]["name"] == "closureCollect"
    assert collected[0]["effects"] == [] and collected[0]["dispatches"] == 0
    head = state(database, 1, [], original)
    assert head != original

    points = []
    for end, expected in enumerate(outputs, start=2):
        rows, output = run(database, end - 1, end)
        point = closure["point_trace"](output, end, 1)
        io, = closure["phase_trace"](output, end - 1, end, point)
        assert io == (1, 1, 1, 0, 0, 0, 107), io
        assert all(identity[key] == point[key] for key in ("map", "selected", "cold", "cold_property"))
        assert rows[0]["effects"] == expected
        points.extend(rows)
        state(database, end, outputs[:end - 1], head)
    check_store(database, size, point_frontiers=(2, 3))
    if size == 1024:
        warm, _ = run(":memory:", 0, 3)
        assert closure["logical"](warm) == closure["logical"](collected + points)
    print(f"child collection size={size} raw={collected[0]['raw']} whole={collected[0]['whole']} "
          f"slots={details[3]} live={details[4]} free={details[5]} chunks={details[6]} "
          f"point_raw={[v['raw'] for v in points]}", flush=True)
    return closure["logical"](points)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sizes", type=int, choices=(1024, 1_000_000), nargs="+", default=(1024, 1_000_000))
    args = parser.parse_args()
    common = trial["COMMON"]
    common["check_consumer_dependencies"]()
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart", trial["NATIVE_FEATURE"])
    outputs = json.loads((HERE / "expected.json").read_text())["effects"]
    with tempfile.TemporaryDirectory(prefix="ih-child-collection-") as temp:
        directory = Path(temp)
        writer = directory / "consumer"
        shutil.copy2(consumer, writer)
        atoms = directory / "atoms"
        atoms.mkdir()
        combined = trial["prepare"](atoms, producer, trial["frozen_json"]("combined-inputs.json"))
        binding = closure["prepare"](atoms, producer)
        objects = closure["prepare"](atoms, producer, fixture=HERE,
                                     drivers=("closureObjectFill62", "closureObjectFill64"),
                                     binding_file="indexed-closure-object-bindings.bin")
        results = [check(directory, writer, atoms, combined, binding, objects, size, outputs)
                   for size in dict.fromkeys(args.sizes)]
        assert all(rows == results[0] for rows in results)


if __name__ == "__main__":
    main()
