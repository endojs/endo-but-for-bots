#!/usr/bin/env python3
"""Compare indexed point reads of the same retained child closure at M4 scales."""

import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import sqlite3
import struct
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
COMBINED = HERE.parent / "native-aot-combined-restart"
sys.path.insert(0, str(COMBINED))
from grouped import BATCH_KEY, EFFECT, PROOF, read_tables

trial = runpy.run_path(str(COMBINED / "run.py"))
DRIVERS = ("closureSeed", "closureObserve", "closureCold", "closureFill62", "closureFill64")
SIZES = (2, 1024, 1_000_000)
TRACE = re.compile(
    r"closure trace frontier=(\d+) map=(\d+) selected=(\d+) cold=(\d+) cold_property=(\d+)"
    r" selected_rows=(\d+) cold_rows=(\d+) other_rows=(\d+) selected_records=(\d+)"
    r" cold_records=(\d+) cold_pages=(\d+)"
)
TRACE_FIELDS = (
    "frontier", "map", "selected", "cold", "cold_property", "selected_rows", "cold_rows",
    "other_rows", "selected_records", "cold_records", "cold_pages",
)
EAGER = re.compile(r"closure artifact eager=closureCold bytes=(\d+)")
MAPPED_EAGER = re.compile(r"closure mapped-artifact eager=homeProbe bytes=(\d+)")
PHASE = re.compile(
    r"closure phase stage=([\w-]+) frontier=(\d+) selected_rows=(\d+) cold_rows=(\d+)"
    r" other_rows=(\d+) selected_records=(\d+) cold_owner_records=(\d+)"
    r" cold_property_records=(\d+) cold_pages=(\d+)"
)
POINT_IO = re.compile(
    r"indexed map frontier=(\d+) header_rows=(\d+) key_reads=(\d+) rows=(\d+)"
    r" slot_records=(\d+) slot_pages=(\d+) chunk_extents=(\d+) logical_bytes=(\d+)"
)


def prepare(directory, producer, *, fixture=HERE, drivers=DRIVERS,
            binding_file="indexed-closure-bindings.bin"):
    inputs = json.loads((fixture / "inputs.json").read_text())
    assert tuple(inputs) == drivers
    bindings = bytearray()
    for name in drivers:
        atom = inputs[name]
        source = atom["source"].encode("utf-16le")
        row = trial["compile_binding"](directory, producer, name, source, 2)
        assert row[:32].hex() == atom["artifact_sha256"], name
        bindings.extend(row)
    trusted, filename = (fixture / "bindings.sha256").read_text().split()
    assert filename == binding_file
    assert hashlib.sha256(bindings).hexdigest() == trusted
    (directory / filename).write_bytes(bindings)
    return trusted


def point_trace(output, frontier, reads):
    lines = (TRACE.fullmatch(line) for line in output.splitlines())
    point, = (dict(zip(TRACE_FIELDS, map(int, row.groups()))) for row in lines if row)
    assert point["frontier"] == frontier, point
    assert (point["selected_rows"], point["cold_rows"], point["other_rows"]) == (reads, 0, 0)
    owners = {point[key] for key in ("map", "selected", "cold", "cold_property")}
    assert len(owners) == 4 and min(owners) > 0, point
    return point


def phase_trace(output, begin, end, totals):
    phases = [
        (row[1], *map(int, row.groups()[1:]))
        for row in map(PHASE.fullmatch, output.splitlines())
        if row
    ]
    expected = [(stage, begin) for stage in ("before-attach", "attach", "validate-attach")]
    for frontier in range(begin + 1, end + 1):
        expected.extend((stage, frontier) for stage in ("map", "validate-point", "publish"))
    expected.append(("release", end))
    assert [phase[:2] for phase in phases] == expected
    assert [phase[2:5] for phase in phases] == [
        (int(stage == "map"), 0, 0) for stage, _ in expected
    ]
    assert sum(phase[5] for phase in phases) == totals["selected_records"]
    assert sum(phase[6] + phase[7] for phase in phases) == totals["cold_records"]
    assert sum(phase[8] for phase in phases) == totals["cold_pages"]

    points = [
        tuple(map(int, row.groups()))
        for row in map(POINT_IO.fullmatch, output.splitlines())
        if row
    ]
    assert [point[0] for point in points] == list(range(begin + 1, end + 1))
    assert all(point[1:4] == (1, 1, 1) for point in points), points
    return [point[1:] for point in points]


def logical(deliveries):
    fields = ("name", "frontier", "raw", "whole", "remaining", "dispatches", "effects")
    return [tuple(delivery[field] for field in fields) for delivery in deliveries]


def reference_slot(record):
    # The existing 20-byte slot record stores the Reference payload at byte 10.
    assert len(record) == 20 and record[8] == 5, record
    return int.from_bytes(record[10:14], "big")


def read_durable_points(database, size, effects, identities, *, scalar_fill=True):
    with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as conn:
        rows = conn.execute(
            "SELECT owner, namespace, generation, entry_count, next_ordinal"
            " FROM mutable_map_header"
        ).fetchall()
        (owner, namespace, generation, count, next_ordinal), = rows
        assert (owner, count, next_ordinal) == (identities["map"], size, size)

        for ordinal, field in enumerate(("selected", "cold")):
            row = conn.execute(
                "SELECT key, value_slot FROM mutable_map_row"
                " WHERE namespace = ? AND generation = ? AND ordinal = ?",
                (namespace, generation, ordinal),
            ).fetchone()
            key, value = row
            assert key == b"\0" + struct.pack(">d", ordinal + 1)
            assert reference_slot(value) == identities[field]
        if size > 2 and scalar_fill:
            for ordinal in (2, size - 1):
                key, value = conn.execute(
                    "SELECT key, value_slot FROM mutable_map_row"
                    " WHERE namespace = ? AND generation = ? AND ordinal = ?",
                    (namespace, generation, ordinal),
                ).fetchone()
                assert key == b"\0" + struct.pack(">d", ordinal + 1)
                assert value[8] == 2 and int.from_bytes(value[10:14], "big") == ordinal + 1

        batches = conn.execute(
            "SELECT key, value FROM meta WHERE key GLOB ? ORDER BY key", (BATCH_KEY + "*",)
        ).fetchall()
        assert len(batches) == len(effects)
        for frontier, ((key, body), records) in enumerate(zip(batches, effects), 1):
            marker, _, previous, _, committed, _ = PROOF.unpack_from(body)
            assert key == f"{BATCH_KEY}{frontier:016x}"
            assert marker == bytes([frontier]) * 16
            assert (previous, committed) == (frontier - 1, frontier)
            expected = b"".join(EFFECT.pack(7, len(record)) + bytes(record) for record in records)
            assert body[PROOF.size:] == expected


def check_missing_cold_atom(consumer, database, atoms, combined_binding, mode, name):
    before = read_tables(database)
    cold = atoms / f"{name}.aot"
    moved = cold.with_suffix(".aot.saved")
    cold.rename(moved)
    try:
        result = subprocess.run(
            [consumer, database, atoms, "fulfill", "2", "2", combined_binding, *mode],
            env={**os.environ, "RUST_MIN_STACK": "33554432"},
            text=True,
            capture_output=True,
        )
    finally:
        moved.rename(cold)
    assert result.returncode != 0 and str(cold) in result.stderr, result
    assert "validated combined frontier=" not in result.stdout
    assert read_tables(database) == before
    print(f"closure missing {name} refused before attachment; durable rows matched", flush=True)


def check_size(directory, consumer, atoms, combined_binding, binding, expected, size,
               *, object_binding=None, store_check=None):
    mode = ("indexed-closure", binding, str(size))
    if object_binding is not None:
        mode += ("objects", object_binding)

    def execute(db, begin, end):
        deliveries, output = trial["consume"](
            consumer, db, atoms, "fulfill", begin, end, combined_binding, mode=mode,
        )
        assert [row["name"] for row in deliveries] == ["closureObserve"] * (end - begin)
        for pattern, name in ((EAGER, "closureCold"), (MAPPED_EAGER, "homeProbe")):
            eager = [int(row.group(1)) for row in map(pattern.fullmatch, output.splitlines()) if row]
            assert eager == [(atoms / f"{name}.aot").stat().st_size], output
        return deliveries, output

    restarted = directory / f"closure-{size}-restarted.sqlite"
    deliveries, setup_output = execute(restarted, 0, 0)
    assert deliveries == []
    phase_trace(setup_output, 0, 0, point_trace(setup_output, 0, 0))
    first, first_output = execute(restarted, 0, 1)
    second, second_output = execute(restarted, 1, 2)
    points = [point_trace(first_output, 1, 1), point_trace(second_output, 2, 1)]
    io = phase_trace(first_output, 0, 1, points[0]) + phase_trace(second_output, 1, 2, points[1])
    identity_fields = ("map", "selected", "cold", "cold_property")
    assert all(points[0][field] == points[1][field] for field in identity_fields), points
    assert [row["effects"] for row in first + second] == expected["effects"]
    read_durable_points(
        restarted, size, expected["effects"], points[-1], scalar_fill=object_binding is None,
    )
    if store_check is not None:
        store_check(restarted, size)

    if size == 2:
        memory, _ = execute(":memory:", 0, 2)
        warm_db = directory / "closure-warm.sqlite"
        warm, warm_output = execute(warm_db, 0, 2)
        warm_point = point_trace(warm_output, 2, 2)
        assert phase_trace(warm_output, 0, 2, warm_point) == io
        assert logical(memory) == logical(warm) == logical(first + second)
        read_durable_points(warm_db, size, expected["effects"], warm_point)
        for name in ("closureCold", "homeProbe"):
            check_missing_cold_atom(consumer, restarted, atoms, combined_binding, mode, name)
        empty, output = execute(restarted, 2, 2)
        assert empty == []
        phase_trace(output, 2, 2, point_trace(output, 2, 0))
        read_durable_points(restarted, size, expected["effects"], points[-1])

    print(f"closure size={size} traces={json.dumps(points, sort_keys=True)}", flush=True)
    return logical(first + second), io


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sizes", type=int, choices=SIZES, nargs="+", default=SIZES)
    args = parser.parse_args()
    expected = json.loads((HERE / "expected.json").read_text())
    assert tuple(expected["sizes"]) == SIZES
    assert (expected["selected_key"], expected["cold_object_key"]) == (1, 2)
    common = trial["COMMON"]
    common["check_consumer_dependencies"]()
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](
        trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart", trial["NATIVE_FEATURE"],
    )
    with tempfile.TemporaryDirectory(prefix="ih-indexed-closure-") as name:
        directory = Path(name)
        atoms = directory / "atoms"
        atoms.mkdir()
        combined = trial["prepare"](atoms, producer, trial["frozen_json"]("combined-inputs.json"))
        binding = prepare(atoms, producer)
        results = [
            check_size(directory, consumer, atoms, combined, binding, expected, size)
            for size in dict.fromkeys(args.sizes)
        ]
        assert all(rows == results[0] for rows in results[1:]), results


if __name__ == "__main__":
    main()
