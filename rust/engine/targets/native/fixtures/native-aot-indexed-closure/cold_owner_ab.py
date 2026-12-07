#!/usr/bin/env python3
"""Replay attachment with pair-array and sequential Map initialization."""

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
import tempfile

HERE = Path(__file__).resolve().parent
OBJECTS = HERE.with_name("native-aot-indexed-closure-objects")
closure = runpy.run_path(str(HERE / "run.py"))
trial = closure["trial"]

PAIR_ARRAYS = "globalThis.kept = new Map([[1, saved.shared.inc], [2, { unrelated: 99 }]]);"
SEQUENTIAL_SETS = (
    "globalThis.kept = new Map();\n"
    "kept.set(1, saved.shared.inc);\n"
    "kept.set(2, { unrelated: 99 });"
)
SEQUENTIAL_SOURCE = "f71ed959254ceccd0c1cb9806eaa742dc427bbe2df6cfb82795d2b6f8120cd23"
SEQUENTIAL_ARTIFACT = "99cf14d90ee55f06a8bc32e2b426588c6da0d91dff07b8ecda8650c5e6fb0b6e"
SEQUENTIAL_BINDING = "28214513a81e5ea1da2be234d9d9ed79f316408c967ba0918c3d1dd3bdfc4015"
ARRAY_FILL = {
    62: (
        "73b8c2671da730263d42a2bff6e9cdd933e17d2b2204d5a616e7056144ffd937",
        "2dd40f48e8997e1c48e0180a6acb4e350dd38c7cf12c041b5f8ec74e81a3c3b4",
    ),
    64: (
        "61926b64773737ecc1519e51cac5f14120e4d007a3fa75f66b2bb7f00498eb71",
        "6782e569e449ab26a28aed6e75ff1525529bb5725fa5ceea5c51ff748a7b754a",
    ),
}
ARRAY_FILL_BINDING = "adf40643ecceeee46973105789acaa8fbab557d35196ef0a35cf7b768258985a"
PROJECTED_SIZES = (2, 1024, 40_256)
FIRST_REFUSED_SIZE = 40_320
POINT = [("closureObserve", 1, 8_114_305, 123, 999_877, 112, [[2, 2, 0, 7, 1]])]
ARRAY_TRANSFER = re.compile(
    r"^closure ARRY stage=([\w-]+) frontier=\d+ reads=(\d+) bytes=(\d+)$", re.M,
)


def array_references(database, targets):
    # Small-state section 6 (ARRY), as defined by snapshot_sections.
    with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as conn:
        exported = database.with_suffix(".canonical.arry")
        if exported.exists():
            payload = exported.read_bytes()
        else:
            payload, = conn.execute("SELECT bytes FROM small_sections WHERE id = 6").fetchone()
    count, = struct.unpack_from(">I", payload)
    offset = 4
    hits = {}
    for _ in range(count):
        owner, _, items = struct.unpack_from(">III", payload, offset)
        offset += 12
        for _ in range(items):
            index, = struct.unpack_from(">I", payload, offset)
            value = payload[offset + 4:offset + 24]
            offset += 24
            if (value[0], value[8]) == (10, 5):
                ref, = struct.unpack_from(">I", value, 10)
                if ref in targets:
                    hits.setdefault(ref, []).append((owner, index))
    assert offset == len(payload)
    return count, len(payload), hits


def check_array_projection(database):
    with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as conn:
        exported = database.with_suffix(".canonical.arry")
        if exported.exists():
            payload = exported.read_bytes()
        else:
            payload, = conn.execute("SELECT bytes FROM small_sections WHERE id = 6").fetchone()
        # Small-state section 15 is ARGB: a count followed by branded owners.
        brands, = conn.execute("SELECT bytes FROM small_sections WHERE id = 15").fetchone()
        brand_count, = struct.unpack_from(">I", brands)
        branded = set(struct.unpack(f">{brand_count}I", brands[4:]))
        count, = struct.unpack_from(">I", payload)
        offset = 4
        headers = []
        records = []
        for _ in range(count):
            owner, length, item_count = struct.unpack_from(">III", payload, offset)
            offset += 12
            if owner not in branded:
                headers.append((owner, length, item_count))
            for _ in range(item_count):
                if owner not in branded:
                    index, = struct.unpack_from(">I", payload, offset)
                    records.append((owner, index, payload[offset + 4:offset + 24]))
                offset += 24
        assert offset == len(payload)
        assert headers == conn.execute(
            "SELECT owner, length, item_count FROM indexed_array_header ORDER BY owner"
        ).fetchall(), "Array headers disagree with canonical ARRY"
        assert records == conn.execute(
            "SELECT owner, idx, record FROM indexed_array_item ORDER BY owner, idx"
        ).fetchall(), "Array items disagree with canonical ARRY"
        return len(headers)


def run_variant(directory, producer, consumer, inputs, sequential):
    directory.mkdir()
    combined = trial["prepare"](
        directory, producer, trial["frozen_json"]("combined-inputs.json"),
    )
    bindings = bytearray()
    for name in closure["DRIVERS"]:
        source = inputs[name]["source"]
        artifact = inputs[name]["artifact_sha256"]
        if sequential and name == "closureSeed":
            assert source.count(PAIR_ARRAYS) == 1
            source = source.replace(PAIR_ARRAYS, SEQUENTIAL_SETS)
            artifact = SEQUENTIAL_ARTIFACT
            assert hashlib.sha256(source.encode("utf-16le")).hexdigest() == SEQUENTIAL_SOURCE
        row = trial["compile_binding"](directory, producer, name, source.encode("utf-16le"), 2)
        assert row[:32].hex() == artifact, name
        bindings.extend(row)
    trusted = hashlib.sha256(bindings).hexdigest()
    expected = SEQUENTIAL_BINDING if sequential else (HERE / "bindings.sha256").read_text().split()[0]
    assert trusted == expected
    (directory / "indexed-closure-bindings.bin").write_bytes(bindings)

    database = directory / "point.sqlite"
    mode = ("indexed-closure", trusted, "2")
    rows, output = trial["consume"](consumer, database, directory, "fulfill", 0, 0, combined, mode=mode)
    assert not rows
    setup = closure["point_trace"](output, 0, 0)
    arrays = array_references(database, {setup["selected"], setup["cold"]})
    rows, output = trial["consume"](consumer, database, directory, "fulfill", 0, 1, combined, mode=mode)
    point = closure["point_trace"](output, 1, 1)
    assert all(point[key] == setup[key] for key in ("map", "selected", "cold", "cold_property"))
    return arrays, setup, point, closure["logical"](rows)


def array_fill_source(size):
    # Eight references per temporary Array keep the approved 64-entry
    # batch within the existing setup dispatch limit.
    variables = "abcdefgh"
    lines = ["let k = kept.size, " + ", ".join(variables) + ";"]
    for start in range(0, size, len(variables)):
        group = variables[:size - start]
        lines.extend(f"k += 1; kept.set(k, {name} = {{ marker: k }});" for name in group)
        lines.append("[" + ", ".join(group) + "];")
    return "\n".join([*lines, "0;", ""]).encode("utf-16le")


def filler_bitmaps(database, size, phase="0-1"):
    with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as conn:
        owners = {
            closure["reference_slot"](value)
            for value, in conn.execute("SELECT value_slot FROM mutable_map_row WHERE ordinal >= 2")
        }
        assert len(owners) == size - 2
        properties = {}
        for owner in owners:
            record, = conn.execute(
                "SELECT bytes FROM trial_slot_record WHERE slot = ?", (owner,),
            ).fetchone()
            assert record[0] == 6
            properties[owner] = int.from_bytes(record[4:8], "big")

    records = database.with_suffix(f".{phase}.reads").read_bytes()
    pages = database.with_suffix(f".{phase}.pages").read_bytes()

    def was_read(bitmap, index):
        return (bitmap[index // 8] >> (index % 8)) & 1

    return owners, (
        sum(was_read(records, owner) for owner in owners),
        sum(was_read(records, prop) for prop in properties.values()),
        sum(
            was_read(pages, owner // 256) | was_read(pages, prop // 256)
            for owner, prop in properties.items()
        ),
    )


def framed_small_bytes(database):
    with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as conn:
        total, = conn.execute("SELECT sum(4 + length(bytes)) FROM small_sections").fetchone()
    return total


def run_fill(directory, producer, consumer, array_fill, *, projection=False, size=1024,
             check_scale=False, expect_refusal=False, on_seed=None, owner_proof=False):
    directory.mkdir()
    combined = trial["prepare"](
        directory, producer, trial["frozen_json"]("combined-inputs.json"),
    )
    trusted = closure["prepare"](directory, producer)
    drivers = ("closureObjectFill62", "closureObjectFill64")
    binding_file = "indexed-closure-object-bindings.bin"
    if array_fill:
        rows = []
        for batch_size, name in zip(ARRAY_FILL, drivers, strict=True):
            source = array_fill_source(batch_size)
            row = trial["compile_binding"](directory, producer, name, source, 2)
            assert (hashlib.sha256(source).hexdigest(), row[:32].hex()) == ARRAY_FILL[batch_size]
            rows.append(row)
        bindings = b"".join(rows)
        assert hashlib.sha256(bindings).hexdigest() == ARRAY_FILL_BINDING
        (directory / binding_file).write_bytes(bindings)
        object_trust = ARRAY_FILL_BINDING
    else:
        object_trust = closure["prepare"](
            directory, producer, fixture=OBJECTS, drivers=drivers, binding_file=binding_file,
        )

    database = directory / "point.sqlite"
    reader = "proof-closure" if owner_proof else "projected-closure" if projection else "indexed-closure"
    mode = (reader, trusted, str(size), "objects", object_trust)
    if expect_refusal:
        result = subprocess.run(
            [consumer, database, directory, "fulfill", "0", "0", combined, *mode],
            env={**os.environ, "RUST_MIN_STACK": "33554432"}, text=True, capture_output=True,
        )
        assert result.returncode != 0, result
        assert f"indexed closure fill entries={size} " in result.stdout, result
        assert "validated combined frontier=" not in result.stdout, result
        refusal = (
            f"bootstrap closure point size {size}: "
            'Unsupported("mutable publication control or geometry limit")'
        )
        assert refusal in result.stderr, result
        with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as conn:
            assert conn.execute("SELECT name FROM sqlite_schema WHERE type = 'table'").fetchall() == []
        print(f"size={size} refused after filling the Map and before committing bootstrap", flush=True)
        return
    setup_rows, setup_output = trial["consume"](
        consumer, database, directory, "fulfill", 0, 0, combined, mode=mode,
    )
    assert setup_rows == []
    if on_seed is not None:
        on_seed(database)
    setup = closure["point_trace"](setup_output, 0, 0)
    array_inventory, arry_bytes, _ = array_references(database, set())
    small_bytes = framed_small_bytes(database)
    if check_scale:
        ordinary_before = check_array_projection(database)
    rows, output = trial["consume"](
        consumer, database, directory, "fulfill", 0, 1, combined, mode=mode,
    )
    point = closure["point_trace"](output, 1, 1)
    assert all(point[key] == setup[key] for key in ("map", "selected", "cold", "cold_property"))
    point_io, = closure["phase_trace"](output, 0, 1, point)
    attach, = re.findall(r"^indexed attach frontier=0 .* slot_records=(\d+) ", output, re.M)
    owners, reads = filler_bitmaps(database, size)
    count, _, array_refs = array_references(database, owners)
    # Keep page overlap as independent measured evidence, including where
    # a direct record isn't fetched but its containing page is fetched.
    print(f"array_fill={array_fill} arrays={count} attach_records={attach} filler_refs={len(array_refs)} "
          f"filler_owner/property/page_reads={reads}")
    if check_scale:
        assert closure["logical"](rows) == POINT
        assert point_io == (1, 1, 1, 0, 0, 0, 107), point_io
        assert (point["selected_records"], point["cold_records"], point["cold_pages"]) == (1, 0, 0), point
        assert set(array_refs) == owners and all(len(hits) == 1 for hits in array_refs.values())
        if owner_proof:
            _, before_publish = filler_bitmaps(database, size, "0-1-before-publish")
            assert before_publish == (0, 0, 0), before_publish
        assert reads == (0, 0, 0), reads
        closure["read_durable_points"](database, size, [rows[0]["effects"]], point, scalar_fill=False)
        with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as conn:
            record, = conn.execute(
                "SELECT bytes FROM trial_slot_record WHERE slot = ?", (point["cold_property"],),
            ).fetchone()
            assert record[8] == 2 and struct.unpack_from(">i", record, 10) == (99,)
        transfers = {
            stage: (int(events), int(nbytes))
            for stage, events, nbytes in ARRAY_TRANSFER.findall(output)
        }
        assert transfers == {
            "before-attach": (0, 0),
            "attach": (0, 0) if owner_proof else (1, arry_bytes),
            "validate-attach": (0, 0),
            "map": (0, 0),
            "validate-point": (0, 0),
            "publish": (0, 0),
            "release": (0, 0),
        }, transfers
        if owner_proof:
            fields, = re.findall(
                r"^closure Array attach directory_queries=(\d+) header_rows=(\d+) "
                r"item_rows=(\d+) proof_rows=(\d+) summary_rows=(\d+) summary_bytes=(\d+)$", output, re.M,
            )
            directory, headers, items, occupancy, summary, summary_bytes = map(int, fields)
            assert (directory, headers, items, occupancy) == (0, 0, 0, 14), fields
            assert summary_bytes == 4 + 8 * summary, fields
            print(f"before_publish={before_publish} summary_rows={summary} summary_bytes={summary_bytes}", flush=True)
            assert int(attach) == 3387, output
        assert check_array_projection(database) > ordinary_before
        assert small_bytes <= 1_048_576 and framed_small_bytes(database) <= 1_048_576
        print(f"size={size} pre_delivery_arrays={array_inventory} framed_small_bytes={small_bytes} "
              f"canonical_transfers={transfers}", flush=True)
        return arry_bytes
    return closure["logical"](rows), count, int(attach), len(array_refs), reads


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    scale = parser.add_mutually_exclusive_group()
    scale.add_argument("--projected-scale", action="store_true")
    scale.add_argument("--owner-proof-scale", action="store_true")
    args = parser.parse_args()
    common = trial["COMMON"]
    common["check_consumer_dependencies"]()
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](
        trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart", trial["NATIVE_FEATURE"],
    )
    inputs = json.loads((HERE / "inputs.json").read_text())
    with tempfile.TemporaryDirectory(prefix="ih-indexed-cold-owner-ab-") as name:
        root = Path(name)
        if args.projected_scale or args.owner_proof_scale:
            sizes = [
                run_fill(root / str(size), producer, consumer, True,
                         projection=True, size=size, check_scale=True, owner_proof=args.owner_proof_scale)
                for size in PROJECTED_SIZES
            ]
            assert sizes == [184, 26_248, 1_026_664]
            run_fill(root / str(FIRST_REFUSED_SIZE), producer, consumer, True,
                     projection=True, size=FIRST_REFUSED_SIZE, expect_refusal=True, owner_proof=args.owner_proof_scale)
            return
        paired = run_variant(root / "pair-arrays", producer, consumer, inputs, False)
        sequential = run_variant(root / "sequential-sets", producer, consumer, inputs, True)
        direct_fill = run_fill(root / "direct-fill", producer, consumer, False)
        array_fill = run_fill(root / "array-fill", producer, consumer, True)
        projected = run_fill(root / "projected-array-fill", producer, consumer, True, projection=True)
    a, a_setup, a_point, a_logical = paired
    b, b_setup, b_point, b_logical = sequential
    assert a[:2] == (3, 184) and b == (0, 4, {})
    assert set(a[2]) == {a_setup["selected"], a_setup["cold"]}
    assert all(len(refs) == 1 and refs[0][1] == 1 for refs in a[2].values())
    assert a_setup["cold_records"] == a_point["cold_records"] == 1
    assert b_setup["cold_records"] == b_point["cold_records"] == 0
    assert a_point["cold_pages"] == b_point["cold_pages"] == 0
    assert a_point["selected_records"] == b_point["selected_records"] == 1
    assert a_logical == b_logical
    print(f"pair-arrays references={a[2]} point={a_point}")
    print(f"sequential-sets references={b[2]} point={b_point}")
    print(f"matched point outcome={a_logical}")
    assert direct_fill[0] == array_fill[0]
    assert array_fill[1] - direct_fill[1] == 128
    assert array_fill[2] - direct_fill[2] == 1150
    assert direct_fill[3:] == (0, (0, 0, 0))
    assert array_fill[3:] == (1022, (1022, 0, 0))
    assert projected[0] == array_fill[0] and projected[1] == array_fill[1]
    assert projected[3] == 1022
    assert projected[4] == (0, 0, 0), projected


if __name__ == "__main__":
    main()
