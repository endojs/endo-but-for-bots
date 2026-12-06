#!/usr/bin/env python3
"""Run the verified async guest and an indexed Map on the same native history."""

import hashlib
import json
from pathlib import Path
import re
import runpy
import sys
import tempfile

HERE = Path(__file__).resolve().parent
COMBINED = HERE.parent / "native-aot-combined-restart"
sys.path.insert(0, str(COMBINED))
from grouped import BATCH_KEY, EFFECT, PROOF, read_tables

trial = runpy.run_path(str(COMBINED / "run.py"))
MAP_DRIVERS = (("bootstrap", "bootstrap"), ("observe", "mapObserve"), ("edit", "mapEdit"))
MAP_TABLES = {"mutable_map_header", "mutable_map_row", "mutable_map_control"}
READS = re.compile(
    r"^indexed (attach|map|close) frontier=(\d+) header_rows=(\d+) key_reads=(\d+) rows=(\d+)"
    r" slot_records=\d+ slot_pages=\d+ chunk_extents=\d+ logical_bytes=\d+$",
    re.MULTILINE,
)


def prepare_map(directory, producer):
    inputs = json.loads((HERE / "inputs.json").read_text())
    bindings = bytearray()
    for key, name in MAP_DRIVERS:
        source = inputs[key]["source"].encode("utf-16le")
        row = trial["compile_binding"](directory, producer, name, source, 2)
        assert row[:32].hex() == inputs[key]["artifact_sha256"], name
        bindings.extend(row)
    (directory / "indexed-bindings.bin").write_bytes(bindings)
    return hashlib.sha256(bindings).hexdigest()


def logical(rows):
    fields = ("name", "frontier", "raw", "whole", "remaining", "dispatches", "effects")
    return [tuple(row[key] for key in fields) for row in rows]


def check_sqlite_reads(output, begin, end, *, retry=False):
    observations = [
        (phase, int(frontier), int(headers), int(keys), int(rows))
        for phase, frontier, headers, keys, rows in READS.findall(output)
    ]
    attachments = 2 if retry else 1
    maps = [frontier for frontier in range(begin + 1, end + 1) if frontier >= 7]
    expected = [("attach", begin, 1, 0, 0)] * attachments
    expected.extend(("map", frontier, 1, 1, 1) for frontier in maps)
    expected.append(("close", end, attachments + len(maps), len(maps), len(maps)))
    assert observations == expected, (observations, expected)


def check_final_state(warm_db, restarted_db, deliveries):
    warm_schema, warm_tables = read_tables(warm_db)
    restart_schema, restart_tables = read_tables(restarted_db)
    assert warm_schema == restart_schema
    emitted = [row for row in deliveries if row["effects"]]
    for tables in (warm_tables, restart_tables):
        for table in MAP_TABLES:
            assert len(tables[table]) == 1, table
        batches = [(key, body) for key, body in tables.pop("meta") if key.startswith(BATCH_KEY)]
        assert len(batches) == len(emitted)
        for (key, body), row in zip(batches, emitted):
            frontier = row["frontier"]
            marker, _, previous, _, committed, _ = PROOF.unpack_from(body)
            assert key == f"{BATCH_KEY}{frontier:016x}"
            assert marker == bytes([frontier]) * 16
            assert (previous, committed) == (frontier - 1, frontier)
            assert body[PROOF.size:] == b"".join(
                EFFECT.pack(7, len(effect)) + bytes(effect) for effect in row["effects"]
            )
    for table in warm_tables:
        assert warm_tables[table] == restart_tables[table], table


def check_history(directory, consumer, atoms, bindings, map_bindings, expected, branch):
    mode = ("indexed", map_bindings)

    def run(db, begin, end, *, selection=mode, exact=None):
        return trial["consume"](
            consumer, db, atoms, branch, begin, end, bindings, exact, mode=selection,
        )

    memory, _ = run(":memory:", 0, 9)
    keys = ("seed", "prefix", branch, f"finish{branch.capitalize()}", "observe", "mappedReopen")
    assert [row["effects"] for row in memory] == [expected[key] for key in keys] + [[[41]], [], [[42]]]
    assert [row["name"] for row in memory[6:]] == ["mapObserve", "mapEdit", "mapObserve"]
    resident, _ = run(directory / f"{branch}-resident.sqlite", 0, 6, selection=())
    assert logical(resident) == logical(memory[:6]), (resident, memory[:6])
    warm_db = directory / f"{branch}-indexed.sqlite"
    warm, output = run(warm_db, 0, 9)
    assert logical(warm) == logical(memory)
    check_sqlite_reads(output, 0, 9)

    restarted = directory / f"{branch}-restarted.sqlite"
    for begin in range(9):
        exact = warm[begin]["whole"] if begin == 2 else None
        rows, output = run(restarted, begin, begin + 1, exact=exact)
        check_sqlite_reads(output, begin, begin + 1, retry=exact is not None)
        reference = dict(warm[begin])
        if exact is not None:
            reference["remaining"] = 0
        assert rows == [reference], (rows, reference)
    before_empty_reopen = read_tables(restarted)
    rows, output = run(restarted, 9, 9)
    assert rows == []
    check_sqlite_reads(output, 9, 9)
    assert read_tables(restarted) == before_empty_reopen
    check_final_state(warm_db, restarted, warm)


def main():
    common = trial["COMMON"]
    common["check_consumer_dependencies"]()
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](
        trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart", trial["NATIVE_FEATURE"],
    )
    with tempfile.TemporaryDirectory(prefix="ih-indexed-child-") as name:
        directory = Path(name)
        atoms = directory / "atoms"
        atoms.mkdir()
        bindings = trial["prepare"](atoms, producer, trial["frozen_json"]("combined-inputs.json"))
        map_bindings = prepare_map(atoms, producer)
        expected = trial["frozen_json"]("combined-expected.json")
        for branch in ("fulfill", "reject"):
            check_history(directory, consumer, atoms, bindings, map_bindings, expected, branch)


if __name__ == "__main__":
    main()
