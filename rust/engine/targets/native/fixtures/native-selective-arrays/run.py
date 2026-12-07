#!/usr/bin/env python3
"""Exercise the same retained sparse Array across native publication layouts."""

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import sqlite3
import struct
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
CLOSURE = HERE.parent / "native-aot-indexed-closure"
closure = runpy.run_path(str(CLOSURE / "run.py"))
trial = closure["trial"]
read_tables = closure["read_tables"]
DRIVERS = (
    "arraySeed", "arrayObserve", "arrayTail", "arrayEdit", "arrayTruncate", "arrayGrow",
)
PHASE_FIELDS = (
    "frontier", "owner", "selected", "cold", "cold_property", "cold_owner_records",
    "cold_property_records", "cold_pages", "array_bytes", "slot_records", "slot_pages",
    "logical_bytes",
)
PROJECTION_FIELDS = (
    "array_header_rows", "array_reference_rows", "array_item_rows", "array_projection_bytes",
    "array_directory_queries", "array_scalar_queries", "array_owner_queries",
    "array_aggregate_queries", "array_aggregate_items", "array_vm_steps", "array_full_scan_steps",
)
PHASE = re.compile(
    r"array phase stage=([\w-]+)"
    + "".join(rf" {name}=(\d+)" for name in PHASE_FIELDS + PROJECTION_FIELDS)
)
ID_FIELDS = ("owner", "selected", "cold", "cold_property")
PROJECTION_HEADER = re.compile(
    r"array projection frontier=(\d+) owner=(\d+) length=(\d+) items=(\d+) attributed=(\d+)"
)
PROJECTION_POINT = re.compile(r"array point frontier=(\d+) index=(\d+) kind=(\w+) target=(\d+)")


def check_guest(rows, expected, begin):
    for row, step in zip(rows, expected[begin:begin + len(rows)], strict=True):
        assert (row["name"], row["effects"]) == (step["name"], step["effects"]), (row, step)
    return closure["logical"](rows)


def trace(output, begin, end):
    phases = [
        {"stage": row[1], **dict(zip(PHASE_FIELDS + PROJECTION_FIELDS,
                                     map(int, row.groups()[1:]), strict=True))}
        for row in map(PHASE.fullmatch, output.splitlines())
        if row
    ]
    expected = [(stage, begin) for stage in ("before-attach", "attach", "validate-attach")]
    for frontier in range(begin + 1, end + 1):
        expected.extend((stage, frontier) for stage in (
            "delivery", "validate-delivery", "publish", "validate-publish",
        ))
    expected.append(("release", end))
    assert [(phase["stage"], phase["frontier"]) for phase in phases] == expected
    identity = {field: phases[0][field] for field in ID_FIELDS}
    assert all({field: row[field] for field in ID_FIELDS} == identity for row in phases)
    return identity, phases


def check_array(database, identity, expected):
    # Read the legacy ARRY payload from a closed store, outside the measured process.
    with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as conn:
        payload, = conn.execute("SELECT bytes FROM small_sections WHERE id = 6").fetchone()
    headers, = struct.unpack_from(">I", payload)
    offset = 4
    count = 0
    retained = None
    for _ in range(headers):
        owner, length, items = struct.unpack_from(">III", payload, offset)
        offset += 12
        count += items
        if owner == identity["owner"]:
            assert retained is None
            retained = {}
            for index in range(items):
                item_offset = offset + index * 24
                key, = struct.unpack_from(">I", payload, item_offset)
                retained[key] = closure["reference_slot"](payload[item_offset + 4:item_offset + 24])
            assert length == expected["length"]
        offset += items * 24
    assert offset == len(payload)
    assert retained is not None and list(retained) == expected["indices"], (retained, expected)
    assert retained[0] == identity["selected"]
    if 6 in retained:
        assert retained[6] == identity["cold"]
    if 4 in retained and 7 not in retained:
        assert retained[4] == retained[0]
    if 7 in retained:
        assert retained[7] == retained[0] and retained[4] not in (retained[0], retained[6])
    print(f"array stored headers={headers} items={count} bytes={len(payload)}", flush=True)
    return len(payload), retained


def check_projection(output, frontier, identity, expected, stored):
    (header,) = (
        tuple(map(int, row.groups()))
        for row in map(PROJECTION_HEADER.fullmatch, output.splitlines())
        if row
    )
    assert header[:4] == (frontier, identity["owner"], expected["length"], len(stored))
    points = [
        (int(row[1]), int(row[2]), row[3], int(row[4]))
        for row in map(PROJECTION_POINT.fullmatch, output.splitlines())
        if row
    ]
    wanted = []
    for index in (0, 1, 2, 4, 6, 7, 8):
        if index >= expected["length"]:
            kind, target = "outside", 0
        elif index in stored:
            kind, target = "reference", stored[index]
        else:
            kind, target = "hole", 0
        wanted.append((frontier, index, kind, target))
    assert points == wanted, (points, wanted)


def projection_inventory(database):
    # Cross-check directory scans from a separate, read-only connection.
    with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as conn:
        return conn.execute(
            "SELECT (SELECT count(*) FROM indexed_array_header), "
            "(SELECT count(*) FROM indexed_array_ref)"
        ).fetchone()


def check_projection_phases(phases, begin, inventory, array_bytes, *, cold_owners=False):
    stage = {phase["stage"]: phase for phase in phases}
    attach, delivery, publish = (stage[name] for name in ("attach", "delivery", "publish"))
    if cold_owners:
        assert attach["array_header_rows"] == attach["array_reference_rows"] == 0, attach
        assert attach["array_directory_queries"] == attach["array_scalar_queries"] == 0, attach
    else:
        assert (attach["array_header_rows"], attach["array_reference_rows"]) == inventory, attach
        assert attach["array_directory_queries"] == 2, attach
        assert attach["array_projection_bytes"] == 16 * inventory[0] + 12 * inventory[1], attach
    assert attach["array_item_rows"] == 0, attach
    assert attach["array_bytes"] == (0 if cold_owners else array_bytes), attach
    assert delivery["array_directory_queries"] == 0, delivery
    if not cold_owners:
        assert publish["array_directory_queries"] == 0, publish
    assert delivery["array_full_scan_steps"] == 0, delivery
    if not cold_owners:
        assert publish["array_full_scan_steps"] == 0, publish
    assert delivery["array_bytes"] == publish["array_bytes"] == 0, (delivery, publish)
    for name in ("validate-attach", "validate-delivery", "validate-publish", "release"):
        assert all(stage[name][field] == 0 for field in PROJECTION_FIELDS), stage[name]

    if begin in (0, 1):
        seeks, item_reads = ((10, 4), (2, 2))[begin]
        header_loads = delivery["array_header_rows"] - seeks
        assert 0 <= header_loads <= int(cold_owners), delivery
        assert delivery["array_scalar_queries"] == delivery["array_header_rows"], delivery
        assert delivery["array_item_rows"] == item_reads, delivery
        assert delivery["array_owner_queries"] == delivery["array_reference_rows"] == int(cold_owners), delivery
        assert delivery["array_projection_bytes"] == 4 * seeks + 20 * item_reads + 20 * header_loads, delivery
        assert 0 < delivery["array_vm_steps"] <= 24 * (seeks + header_loads) + 16 * header_loads, delivery
        if cold_owners:
            assert publish["array_item_rows"] > 0 and publish["array_directory_queries"] == 2, publish
        else:
            assert publish["array_item_rows"] == publish["array_reference_rows"] == 0, publish
    elif begin in (2, 4, 6):
        assert delivery["array_owner_queries"] == 2 + int(cold_owners), delivery
        assert delivery["array_reference_rows"] > 0 and delivery["array_item_rows"] > 0, delivery
        if begin == 4:
            assert publish["array_aggregate_queries"] == 2, publish
            assert publish["array_aggregate_items"] == 6, publish
            if not cold_owners:
                assert publish["array_item_rows"] == 0, publish


def check_delivery_refusal(consumer, db, atoms, combined, mode, begin, end):
    before = read_tables(db)
    refused = subprocess.run(
        [consumer, db, atoms, "fulfill", str(begin), str(end), combined, *mode],
        env={**os.environ, "RUST_MIN_STACK": "33554432"},
        text=True,
        capture_output=True,
        timeout=30,
    )
    assert refused.returncode != 0 and "combined array" not in refused.stdout, refused
    assert "validated combined frontier=" in refused.stdout, refused
    assert "indexed Array store fault" in refused.stderr, refused
    assert read_tables(db) == before
    return next(line for line in refused.stderr.splitlines() if "indexed Array store fault" in line)


def check_projection_refusals(directory, consumer, seed, atoms, combined, binding, expected, owner, layout):
    mode = (f"{layout}-arrays", binding, "guest-only")
    if layout == "proof":
        # The first turn publishes a result Array. Prepare its healthy
        # predecessor so corruption is exercised on the later guest point.
        healthy = directory / "array-proof-ready-for-corruption.sqlite"
        shutil.copyfile(seed, healthy)
        trial["consume"](consumer, healthy, atoms, "fulfill", 0, 1, combined, mode=mode)
        seed = healthy
    for name in ("payload-tag", "target-slot", "missing-row"):
        db = directory / f"array-{layout}-corrupt-{name}.sqlite"
        shutil.copyfile(seed, db)
        with closing(sqlite3.connect(db)) as conn, conn:
            (original,) = conn.execute(
                "SELECT record FROM indexed_array_item WHERE owner = ? AND idx = 6", (owner,),
            ).fetchone()
            record = bytearray(original)
            if name == "payload-tag":
                record[8] = 255
            elif name == "target-slot":
                # Keep the reference kind and tag and the published locator and header.
                record[10:14] = (2**32 - 2).to_bytes(4, "big")
            if name == "missing-row":
                conn.execute("DELETE FROM indexed_array_item WHERE owner = ? AND idx = 6", (owner,))
            else:
                conn.execute(
                    "UPDATE indexed_array_item SET record = ? WHERE owner = ? AND idx = 6",
                    (record, owner),
                )
        if layout != "proof":
            rows, output = trial["consume"](consumer, db, atoms, "fulfill", 0, 1, combined, mode=mode)
            check_guest(rows, expected["steps"], 0)
            _, phases = trace(output, 0, 1)
            assert all(phase["cold_owner_records"] == phase["cold_property_records"] == 0
                       for phase in phases)
        with closing(sqlite3.connect(db.resolve().as_uri() + "?mode=ro", uri=True)) as conn:
            present = conn.execute(
                "SELECT record FROM indexed_array_item WHERE owner = ? AND idx = 6", (owner,),
            ).fetchone()
            assert present == (None if name == "missing-row" else (record,))
        refused = check_delivery_refusal(consumer, db, atoms, combined, mode, 1, 2)
        print(f"array {name} refused when index 6 was consumed: {refused}", flush=True)


def check_layout(directory, consumer, atoms, combined, binding, expected, layout):
    mode = (f"{layout}-arrays", binding)
    projected = layout in ("projection", "proof")
    steps = expected["steps"]
    end = len(steps)

    def run(db, begin, end):
        rows, output = trial["consume"](
            consumer, db, atoms, "fulfill", begin, end, combined, mode=mode,
        )
        return check_guest(rows, steps, begin), output

    warm_db = directory / f"{layout}-warm.sqlite"
    warm, output = run(warm_db, 0, end)
    identity, _ = trace(output, 0, end)
    _, stored = check_array(warm_db, identity, steps[-1])
    if projected:
        check_projection(output, end, identity, steps[-1], stored)
    else:
        memory, _ = run(":memory:", 0, end)
        assert memory == warm

    db = directory / f"{layout}-restarted.sqlite"
    rows, output = run(db, 0, 0)
    assert rows == []
    identity, _ = trace(output, 0, 0)
    section_bytes, stored = check_array(db, identity, expected["seed"])
    if projected:
        check_projection(output, 0, identity, expected["seed"], stored)
        check_projection_refusals(
            directory, consumer, db, atoms, combined, binding, expected, identity["owner"], layout,
        )
    split = []
    for begin in range(end):
        inventory = projection_inventory(db) if projected else None
        rows, output = run(db, begin, begin + 1)
        current, phases = trace(output, begin, begin + 1)
        assert current == identity
        if inventory is not None:
            check_projection_phases(phases, begin, inventory, section_bytes, cold_owners=layout == "proof")
        if layout == "indexed":
            attach = phases[1]
            assert attach["array_bytes"] == section_bytes, (attach, section_bytes)
            if begin in (0, 1):
                assert attach["cold_owner_records"] == 1, attach
        if projected and begin in (0, 1):
            attached, delivered = phases[1], phases[3]
            assert attached["cold_owner_records"] == attached["cold_property_records"] == 0
            cold = (delivered["cold_owner_records"], delivered["cold_property_records"])
            if begin == 0:
                assert cold == (0, 0), delivered
            else:
                assert min(cold) > 0, delivered
        section_bytes, stored = check_array(db, identity, steps[begin])
        if projected:
            check_projection(output, begin + 1, identity, steps[begin], stored)
        split.extend(rows)
    assert warm == split, (warm, split)
    return split


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    layouts = ("resident", "indexed", "projection")
    parser.add_argument("--layouts", nargs="+", choices=(*layouts, "proof"), default=layouts)
    args = parser.parse_args()
    expected = json.loads((HERE / "expected.json").read_text())
    common = trial["COMMON"]
    common["check_consumer_dependencies"]()
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](
        trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart", trial["NATIVE_FEATURE"],
    )
    with tempfile.TemporaryDirectory(prefix="ih-selective-arrays-") as name:
        directory = Path(name)
        atoms = directory / "atoms"
        atoms.mkdir()
        combined = trial["prepare"](atoms, producer, trial["frozen_json"]("combined-inputs.json"))
        binding = closure["prepare"](
            atoms, producer, fixture=HERE, drivers=DRIVERS, binding_file="indexed-array-bindings.bin",
        )
        results = [
            check_layout(directory, consumer, atoms, combined, binding, expected, layout)
            for layout in dict.fromkeys(args.layouts)
        ]
        assert all(rows == results[0] for rows in results[1:]), results


if __name__ == "__main__":
    main()
