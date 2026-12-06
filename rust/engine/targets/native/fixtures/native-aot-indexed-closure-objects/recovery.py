#!/usr/bin/env python3
"""Interrupt a verified child closure on a Map of distinct objects and reopen in a new process."""

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import sqlite3
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
closure = runpy.run_path(str(HERE.parent / "native-aot-indexed-closure" / "run.py"))
trial = closure["trial"]
from grouped import PROOF, STATE_HEADER, STATE_KEY, check_outbox


def connect(db):
    return sqlite3.connect(db.resolve().as_uri() + "?mode=ro", uri=True)


def comparison_metadata(conn, effects):
    """Two writers forking one frontier mint different tokens for the final checkpoint."""
    rows = list(conn.execute("SELECT key, value FROM meta ORDER BY key"))
    meta = dict(rows)
    batches = check_outbox({"meta": rows}, len(effects), effects)
    key, body = batches[-1]
    token = PROOF.unpack_from(body)[3]
    # Match only documented token fields. Earlier tokens, transition digests, ordered effects,
    # geometry, heap, consumer bytes and every table outside meta must compare exactly.
    def blank(key, offset):
        value = meta[key]
        assert value[offset:offset + 16] == token, key
        meta[key] = value[:offset] + bytes(16) + value[offset + 16:]

    blank("manifest", len(meta["manifest"]) - 16)
    # The batch starts with its 16-byte ID, predecessor token and 8-byte revision.
    committed_token_offset = 16 + 16 + 8
    blank(key, committed_token_offset)
    state = meta[STATE_KEY]
    assert state.endswith(bytes([1]) + body[:PROOF.size] + bytes([0]))
    assert STATE_HEADER.unpack_from(state)[1] == token
    blank(STATE_KEY, len(b"M3-fixture-v1"))
    blank(STATE_KEY, len(state) - PROOF.size - 1 + committed_token_offset)
    for generation in ("native-publication:indexed-v1:generation",
                       "native-publication:empty-chunk-free-list:v1",
                       "native-publication:ordered-free-inventory:v1"):
        if generation in meta:
            blank(generation, 8)
    return token, meta


def same_store(actual, expected, *, committed_effects=None):
    """Compare schema and all logical rows without holding the large tables in memory."""
    with closing(connect(actual)) as a, closing(connect(expected)) as b:
        a.execute("BEGIN")
        b.execute("BEGIN")
        schema = "SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name"
        rows = list(a.execute(schema))
        assert rows == list(b.execute(schema)), "SQLite schemas differ"
        for kind, table, _, _ in rows:
            if kind != "table":
                continue
            if table == "meta" and committed_effects is not None:
                token, recovered = comparison_metadata(a, committed_effects)
                other, acknowledged = comparison_metadata(b, committed_effects)
                assert token != other, "independent successful commits must mint fresh tokens"
                assert recovered == acknowledged, "publication metadata differs beyond the final token"
                continue
            ident = '"' + table.replace('"', '""') + '"'
            columns = list(a.execute(f"PRAGMA table_info({ident})"))
            keys = sorted((pk, cid + 1) for cid, _, _, _, _, pk in columns if pk)
            # All current store tables have primary keys. Order by all fields if one is added
            # without a key, so the comparison still includes duplicate rows.
            order = [i for _, i in keys] or list(range(1, len(columns) + 1))
            query = f"SELECT * FROM {ident} ORDER BY " + ",".join(map(str, order))
            left, right = a.execute(query), b.execute(query)
            while True:
                chunk = left.fetchmany(256)
                other = right.fetchmany(256)
                if chunk != other:
                    for row, peer in zip(chunk, other):
                        if row != peer:
                            raise AssertionError(f"row differs in {table} at key {row[0]!r}")
                    raise AssertionError((table, len(chunk), len(other)))
                if not chunk:
                    break


def backup(source, dest):
    with closing(connect(source)) as conn, closing(sqlite3.connect(dest)) as out:
        conn.backup(out)


def check_size(directory, size, consumer, atoms, combined, binding, objects, expected):
    directory.mkdir()
    mode = ("indexed-closure", binding, str(size), "objects", objects)
    seed, control, attempt = (directory / f"{name}.sqlite" for name in ("seed", "control", "attempt"))

    def run(db, begin, end):
        return trial["consume"](consumer, db, atoms, "fulfill", begin, end, combined, mode=mode)

    def interrupt(begin, end, settings, status):
        result = subprocess.run(
            [consumer, attempt, atoms, "fulfill", str(begin), str(end), combined, *mode],
            env={**os.environ, "RUST_MIN_STACK": "33554432", **settings},
            capture_output=True, text=True, timeout=120,
        )
        assert result.returncode == status, (result.returncode, result.stdout, result.stderr)
        assert "combined closureObserve raw=" not in result.stdout
        return result.stdout

    _, seeded = run(seed, 0, 0)
    identity = closure["point_trace"](seeded, 0, 0)
    closure["read_durable_points"](seed, size, [], identity, scalar_fill=False)
    with closing(connect(seed)) as conn:
        rows, distinct = conn.execute(
            "SELECT count(*), count(DISTINCT substr(value_slot,11,4)) FROM mutable_map_row"
        ).fetchone()
        assert rows == distinct == size, (rows, distinct, size)
    backup(seed, control)
    backup(seed, attempt)
    funded, _ = run(control, 0, 2)
    assert [r["effects"] for r in funded] == expected
    short = funded[0]["whole"] - 1
    output = interrupt(0, 1, {"IH_CLOSURE_REFUSAL_FUEL": str(short)}, 83)
    match = re.search(
        r"closure fuel refusal budget=(\d+) attempted_raw=(\d+) attempted_whole=(\d+) settled=(\d+)", output,
    )
    assert match and int(match[1]) == short and int(match[3]) == short + 1, output
    assert int(match[4]) < int(match[2]) <= funded[0]["raw"]
    assert "stage=fuel-refusal frontier=1 selected_rows=1 cold_rows=0 other_rows=0" in output
    assert run(attempt, 0, 0)[0] == []
    same_store(attempt, seed)

    interrupt(0, 1, {"IH_COMBINED_COMMIT_EXIT": "before"}, 81)
    assert run(attempt, 0, 0)[0] == []
    same_store(attempt, seed)
    replay, replay_output = run(attempt, 0, 1)
    assert replay == funded[:1], (replay, funded)
    closure["point_trace"](replay_output, 1, 1)
    closure["read_durable_points"](attempt, size, expected[:1], identity, scalar_fill=False)

    # Fork the exact stored predecessor. This keeps the expected head and transition
    # digest identical across the interrupted and acknowledged last publication.
    acknowledged = directory / "acknowledged.sqlite"
    backup(attempt, acknowledged)
    assert run(acknowledged, 1, 2)[0] == funded[1:]
    interrupt(1, 2, {"IH_COMBINED_COMMIT_EXIT": "after"}, 82)
    empty, reopened = run(attempt, 2, 2)
    assert empty == []
    closure["point_trace"](reopened, 2, 0)
    same_store(attempt, acknowledged, committed_effects=expected)
    closure["read_durable_points"](attempt, size, expected, identity, scalar_fill=False)
    print(f"size={size} short={short} attempted_raw={match[2]} settled={match[4]} "
          f"replay_raw={replay[0]['raw']} outputs={expected} recovered_frontier=2", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sizes", type=int, choices=(1024, 1_000_000), nargs="+", default=(1024, 1_000_000))
    args = parser.parse_args()
    common = trial["COMMON"]
    common["check_consumer_dependencies"]()
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](
        trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart",
        trial["NATIVE_FEATURE"] + ",publication-test-hooks",
    )
    expected = json.loads((HERE / "expected.json").read_text())["effects"]
    with tempfile.TemporaryDirectory(prefix="ih-closure-recovery-") as name:
        directory = Path(name)
        # The shared Cargo bin path is replaced when another fixture builds a different
        # feature set. Every child here must execute the exact writer built for this run.
        writer = directory / "checkpoint-writer"
        shutil.copy2(consumer, writer)
        atoms = directory / "atoms"
        atoms.mkdir()
        combined = trial["prepare"](atoms, producer, trial["frozen_json"]("combined-inputs.json"))
        binding = closure["prepare"](atoms, producer)
        objects = closure["prepare"](
            atoms, producer, fixture=HERE, drivers=("closureObjectFill62", "closureObjectFill64"),
            binding_file="indexed-closure-object-bindings.bin",
        )
        for size in dict.fromkeys(args.sizes):
            check_size(directory / str(size), size, writer, atoms, combined, binding, objects, expected)


if __name__ == "__main__":
    main()
