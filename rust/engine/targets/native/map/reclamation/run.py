#!/usr/bin/env python3
"""Measure bounded M6P1 DELETE work against the locked SQLite library."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import sqlite3
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
STORE = HERE.parents[4] / "endo/ironhorse-store-sqlite/src"
AMALGAMATION_SHA = "7956a38f236a6be6c0bb30c96ba4f85f19e5a69f6beb6d2c62c9d246972a6775"


def sql_constant(source, name):
    return re.search(rf'const {name}: &str =\s*"([^"]+)"', source)[1]


def seed(path, schema, namespace, row_bytes, stale, live):
    with sqlite3.connect(path, isolation_level=None) as db:
        assert db.execute("PRAGMA journal_mode=WAL").fetchone() == ("wal",)
        page_size, = db.execute("PRAGMA page_size").fetchone()
        db.executescript(";".join(schema))
        db.execute("BEGIN IMMEDIATE")
        owner = 1 if live is not None else None
        current = live or 0
        charged = stale + current
        db.execute("INSERT INTO mutable_map_control VALUES (1, ?, ?, ?, ?)",
                   (owner, namespace, charged, charged * row_bytes))
        if owner:
            db.execute("INSERT INTO mutable_map_header VALUES (1, ?, 1, ?, ?)",
                       (namespace, current, stale + current))
        insert = "INSERT INTO mutable_map_row VALUES (?, ?, ?, ?, zeroblob(20), zeroblob(20))"
        for generation, start, count in ((0, 0, stale), (1, stale, current)):
            db.executemany(insert, (
                (namespace, generation, i, b"\0" + i.to_bytes(8, "big"))
                for i in range(start, start + count)
            ))
        db.execute("COMMIT")
    db.close()
    return page_size


def measure(executable, path, sql, schema, namespace, row_bytes, cap, stale, live,
            negative=False):
    page_size = seed(path, schema, namespace, row_bytes, stale, live)
    parameters = (namespace, cap) if live is None else (namespace, 1, cap)
    lines = subprocess.check_output(
        [str(executable), str(path), sql, *map(str, parameters)], text=True,
    ).splitlines()
    version, *plan, counters = lines
    removed, steps, scans, wal_bytes, hits, misses, writes, spills = map(int, counters.split())
    assert "SEARCH mutable_map_row USING PRIMARY KEY (namespace=? AND generation=? AND ordinal=?)" in plan
    bound = "(namespace=?)" if live is None or negative else "(namespace=? AND generation<?)"
    assert any("SEARCH mutable_map_row USING PRIMARY KEY " + bound == item for item in plan)
    assert all("USE TEMP B-TREE FOR ORDER BY" not in item for item in plan)
    frames, remainder = divmod(max(0, wal_bytes - 32), page_size + 24)
    assert remainder == 0
    assert (wal_bytes == 0) == (removed == 0)

    with sqlite3.connect(path) as db:
        physical, = db.execute("SELECT COUNT(*) FROM mutable_map_row").fetchone()
        logical, logical_bytes = db.execute(
            "SELECT retained_rows, retained_bytes FROM mutable_map_control"
        ).fetchone()
        current, = db.execute("SELECT COUNT(*) FROM mutable_map_row WHERE generation = 1").fetchone()
    db.close()
    assert removed == min(cap, stale)
    assert logical == stale + (live or 0)
    assert logical_bytes == logical * row_bytes
    assert physical == logical - removed
    assert current == (live or 0)
    return {
        "sqlite": version, "journal_mode": "wal", "synchronous": "full",
        "locking_mode": "exclusive", "page_size": page_size,
        "limit": cap, "stale_before": stale, "current_before": live,
        "removed": removed, "physical_after": physical, "logical_after": logical,
        "delete_vm_steps": steps, "delete_fullscan_steps": scans,
        "wal_frames": frames, "wal_bytes": wal_bytes, "pager_cache_hits": hits,
        "pager_cache_misses": misses, "pager_cache_writes": writes,
        "pager_cache_spills": spills, "query_plan": plan,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sqlite", type=Path, help="bundled SQLite amalgamation directory")
    parser.add_argument("--cc", default="cc")
    args = parser.parse_args()

    amalgamation = args.sqlite / "sqlite3.c"
    assert hashlib.sha256(amalgamation.read_bytes()).hexdigest() == AMALGAMATION_SHA
    source = (STORE / "mutable_map.rs").read_text()
    entry = (STORE / "lib.rs").read_text()
    namespace = int(re.search(r"const INITIAL_NAMESPACE: u64 = (\d+);", source)[1])
    row_bytes = int(re.search(r"const ROW_BYTES: usize = (\d+);", source)[1])
    prune_method = entry.split("pub fn prune_retired_map_rows", 1)[1]
    cap = int(re.search(r"1\.\.=([0-9_]+)\)\.contains\(&limit\)", prune_method)[1])
    schema = [sql_constant(source, name) for name in (
        "HEADER_TABLE", "ROW_TABLE", "COLLECTION_CONTROL_TABLE", "KEY_INDEX",
    )]
    live_sql = sql_constant(source, "PRUNE_OLDER_GENERATIONS")
    retired_sql = sql_constant(source, "PRUNE_RETIRED_NAMESPACE")
    assert "AND generation < ?2" in live_sql
    negative_sql = live_sql.replace("AND generation < ?2", "AND +generation < ?2")

    cases = {
        "live_only": (0, (16, 131_072), live_sql),
        "short_prefix": (17, (16, 131_072), live_sql),
        "full_batch": (cap + 1, (16, 131_072), live_sql),
        "retired_owner": ((cap + 1, 131_072), (None, None), retired_sql),
        "negative": (17, (16, 131_072), negative_sql),
    }
    with tempfile.TemporaryDirectory(prefix="endo-m6p1-probe-") as directory:
        executable = Path(directory) / "probe"
        subprocess.run([args.cc, "-O2", "-DSQLITE_ENABLE_STAT4", "-DSQLITE_THREADSAFE=1",
                        f"-I{args.sqlite}", str(HERE / "probe.c"), str(amalgamation),
                        "-lpthread", "-ldl", "-lm", "-o", str(executable)], check=True)
        results = {}
        for name, (stale, live_sizes, sql) in cases.items():
            stale_sizes = stale if isinstance(stale, tuple) else (stale, stale)
            results[name] = [
                measure(executable, Path(directory) / f"{name}-{i}.sqlite", sql, schema,
                        namespace, row_bytes, cap, historical, live, negative=name == "negative")
                for i, (historical, live) in enumerate(zip(stale_sizes, live_sizes))
            ]
            small, large = [case["delete_vm_steps"] for case in results[name]]
            if name == "negative":
                assert large > small * 100
            else:
                assert small == large
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
