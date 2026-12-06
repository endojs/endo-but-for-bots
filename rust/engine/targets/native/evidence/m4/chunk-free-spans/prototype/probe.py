#!/usr/bin/env python3
"""Measure a sparse span prefix directory on native SQLite."""
from contextlib import ExitStack, closing
from pathlib import Path
import sqlite3
import sys
import tempfile

ROOT = 1
LEAVES = 1 << 32
HEADER = 4
ADDRESS_END = LEAVES - 1
CHUNK_CEILING = 512 * 1024 * 1024
SCALES = (32, 512, 4096, 8192)

SCHEMA = """
CREATE TABLE span(
    size INTEGER NOT NULL,
    address INTEGER NOT NULL,
    PRIMARY KEY(size,address)
) WITHOUT ROWID;
CREATE INDEX span_by_address ON span(address,size);
"""

EXACT = """
SELECT size,address FROM span
WHERE size = ? AND address <= ?
ORDER BY address LIMIT 1
"""

SUFFIX = {
    "sql-auto": """
SELECT size,address FROM span
WHERE size >= ? AND address <= ?
ORDER BY size,address LIMIT 1
""",
    "sql-span": """
SELECT size,address FROM span
WHERE size >= ? AND address <= ?
ORDER BY size,address LIMIT 1
""",
    "sql-address": """
SELECT size,address FROM span INDEXED BY span_by_address
WHERE size >= ? AND address <= ?
ORDER BY size,address LIMIT 1
""",
}

# The WITHOUT ROWID primary index can also be explicitly selected.
SUFFIX["sql-span"] = SUFFIX["sql-span"].replace(
    "FROM span", "FROM span INDEXED BY sqlite_autoindex_span_1"
)

FIELDS = (
    "statements", "returned_rows", "vm_steps", "changed_rows", "wal_growth",
    "aux_read_statements", "directory_writes", "directory_size", "result_size", "result_address",
)


def query_bound(need, host_limit, address_end):
    return min(host_limit, address_end - 1) - need


def oracle(rows, need, host_limit, address_end):
    """Exhaustive eligible-span ordering independent of the SQL or prefix search."""
    limit = query_bound(need, host_limit, address_end)
    return min(
        ((size, start) for size, start in rows
         if start <= limit and (size == need or size >= need + HEADER)),
        default=None,
    )


def verify_geometry(rows):
    intervals = sorted((address, address + size) for size, address in rows)
    assert all(0 <= start < end <= CHUNK_CEILING
               and end - start >= 8 for start, end in intervals)
    assert all(end == start or end + HEADER <= start
               for (_, end), (start, _) in zip(intervals, intervals[1:]))
    assert len(intervals) == len(set(rows))


def fixture(groups, geometry):
    # Low addresses with unusably small spans challenge the address-first plan.
    # Smaller qualifying sizes at higher addresses challenge the span-first plan.
    shorts = []
    small_start = 64
    need = 12 if geometry == "narrow" else groups + 32
    for i in range(groups):
        if geometry == "narrow":
            size = 15 if i % 2 == 0 else 11
        else:
            size = need + 3 if i == groups - 1 else 8 + i
        shorts.append((size, small_start))
        small_start += size + HEADER
    first = small_start + 64
    big = need + HEADER + groups + 8
    ties = [(big, first), (big, first + big + HEADER)]
    high = ties[-1][1] + big + 8 * 1024 * 1024
    rejected = []
    for i in range(groups):
        size = need + HEADER + i
        rejected.append((size, high))
        high += size + HEADER
    rows = shorts + ties + rejected
    verify_geometry(rows)
    return rows, shorts, ties, need


def minima(rows):
    result = {}
    for size, address in rows:
        node = LEAVES + size
        while node:
            if node in result and result[node] <= address:
                break
            result[node] = address
            node //= 2
    return result


class Database:
    def __init__(self, conn, mode):
        self.conn = conn
        self.mode = mode
        self.statements = 0
        self.returned = 0
        self.steps = 0
        self.aux_read_statements = 0
        self.directory_writes = 0
        self.directory_size = 0
        conn.execute("PRAGMA page_size=4096")
        assert conn.execute("PRAGMA journal_mode=WAL").fetchone()[0] == "wal"
        conn.execute("PRAGMA synchronous=FULL")
        conn.execute("PRAGMA temp_store=MEMORY")
        conn.execute("PRAGMA wal_autocheckpoint=0")
        filename = conn.execute("PRAGMA database_list").fetchone()[2]
        self.wal_path = Path(filename + "-wal")
        conn.executescript(SCHEMA)
        if mode == "synopsis":
            conn.executescript("""
CREATE TABLE span_min(size INTEGER PRIMARY KEY,address INTEGER NOT NULL);
CREATE INDEX span_min_by_address ON span_min(address,size);
""")
        if mode == "prefix":
            conn.execute("""
CREATE TABLE directory(
    node INTEGER PRIMARY KEY,
    min_address INTEGER NOT NULL
)
""")

    def sql(self, command, args=(), many=False):
        self.statements += len(args) if many else 1
        cursor = (self.conn.executemany if many else self.conn.execute)(command, args)
        records = cursor.fetchall()
        self.returned += len(records)
        return records

    def measure(self, operation):
        self.statements = self.returned = self.steps = 0
        self.aux_read_statements = self.directory_writes = 0
        before = self.conn.total_changes
        before_wal = self.wal_path.stat().st_size

        def progress():
            self.steps += 1
            return 0

        self.conn.set_progress_handler(progress, 1)
        try:
            selection = operation()
        finally:
            self.conn.set_progress_handler(None, 0)
        return selection, (
            self.statements, self.returned, self.steps, self.conn.total_changes - before,
            self.wal_path.stat().st_size - before_wal,
            self.aux_read_statements, self.directory_writes, self.directory_size,
            *(selection or ("-", "-")),
        )

    def bulk_load(self, rows, nodes, synopsis):
        self.sql("BEGIN IMMEDIATE")
        self.sql("INSERT INTO span VALUES (?,?)", rows, many=True)
        if self.mode == "prefix":
            self.sql("INSERT INTO directory VALUES (?,?)", nodes, many=True)
            self.directory_writes = len(nodes)
            self.directory_size = len(nodes)
        if self.mode == "synopsis":
            self.sql("INSERT INTO span_min VALUES (?,?)", synopsis, many=True)
            self.directory_writes = len(synopsis)
            self.directory_size = len(synopsis)
        self.sql("COMMIT")

    def sql_find(self, plan, need, host_limit, address_end):
        limit = query_bound(need, host_limit, address_end)
        if limit < 0:
            return None
        self.aux_read_statements += int(self.mode == "synopsis")
        exact = self.sql(self.sql_relation(EXACT), (need, limit))
        if exact:
            return exact[0]
        self.aux_read_statements += int(self.mode == "synopsis")
        suffix = self.sql_relation(SUFFIX[plan])
        return next(iter(self.sql(suffix, (need + HEADER, limit))), None)

    def sql_relation(self, statement):
        if self.mode == "synopsis":
            return (statement.replace("FROM span", "FROM span_min")
                    .replace(" INDEXED BY sqlite_autoindex_span_1", " NOT INDEXED")
                    .replace(" BY span_by_address", " BY span_min_by_address"))
        return statement

    def node_min(self, node):
        self.aux_read_statements += 1
        return next(iter(self.sql("SELECT min_address FROM directory WHERE node=?", (node,))),
                    (None,))[0]

    def prefix_find(self, need, host_limit, address_end):
        limit = query_bound(need, host_limit, address_end)
        if limit < 0 or need >= LEAVES:
            return None
        exact = self.node_min(LEAVES + need)
        if exact is not None and exact <= limit:
            return need, exact

        # Canonical disjoint prefixes of the suffix, ordered by span size.
        # A candidate count or an address ceiling cannot increase the width
        # of this decomposition beyond the fixed address bits.
        lower, upper = LEAVES + need + HEADER, 2 * LEAVES
        while lower < upper:
            if lower % 2:
                start = self.node_min(lower)
                if start is not None and start <= limit:
                    node = lower
                    while node < LEAVES:
                        node *= 2
                        left = self.node_min(node)
                        if left is None or left > limit:
                            node += 1
                    found = self.node_min(node)
                    assert found is not None and found <= limit
                    return node - LEAVES, found
                lower += 1
            lower //= 2
            upper //= 2
        return None

    def change_directory_min(self, node, known, value):
        if value == known:
            return False
        if value is None:
            self.sql("DELETE FROM directory WHERE node=?", (node,))
            self.directory_size -= 1
        else:
            self.sql("INSERT INTO directory VALUES (?,?) "
                     "ON CONFLICT(node) DO UPDATE SET min_address=excluded.min_address",
                     (node, value))
            if known is None:
                self.directory_size += 1
        self.directory_writes += 1
        return True

    def update(self, removed, added):
        self.sql("BEGIN IMMEDIATE")
        self.sql("DELETE FROM span WHERE size=? AND address=?", removed, many=True)
        self.sql("INSERT INTO span VALUES (?,?)", added, many=True)
        if self.mode != "sql":
            for size in sorted({size for size, _ in (*removed, *added)}):
                min_row = self.sql(
                    "SELECT address FROM span WHERE size=? ORDER BY address LIMIT 1", (size,)
                )
                value = min_row[0][0] if min_row else None
                if self.mode == "synopsis":
                    self.update_synopsis(size, value)
                    continue
                node = LEAVES + size
                while self.change_directory_min(node, self.node_min(node), value) and node > ROOT:
                    node //= 2
                    self.aux_read_statements += 1
                    value = self.sql(
                        "SELECT min(min_address) FROM directory WHERE node IN (?,?)",
                        (node * 2, node * 2 + 1),
                    )[0][0]
        self.sql("COMMIT")

    def update_synopsis(self, size, value):
        self.aux_read_statements += 1
        old = self.sql("SELECT address FROM span_min WHERE size=?", (size,))
        known = old[0][0] if old else None
        if known == value:
            return
        self.directory_writes += 1
        if value is None:
            self.sql("DELETE FROM span_min WHERE size=?", (size,))
            self.directory_size -= 1
        else:
            self.sql("INSERT INTO span_min VALUES (?,?) "
                     "ON CONFLICT(size) DO UPDATE SET address=excluded.address", (size, value))
            self.directory_size += int(known is None)


def output(geometry, groups, operation, method, metrics):
    print(geometry, groups, operation, method, *metrics, sep="\t")


def compare_queries(geometry, groups, operation, db, synopsis, idx, rows, request):
    expected = oracle(rows, *request)
    for target, name in [(db, "sql"), (synopsis, "synopsis")]:
        for method in SUFFIX:
            actual, metrics = target.measure(lambda: target.sql_find(method, *request))
            assert actual == expected, (geometry, groups, operation, name, method, actual, expected)
            output(geometry, groups, operation, name + method[3:], metrics)
    actual, metrics = idx.measure(lambda: idx.prefix_find(*request))
    assert actual == expected, (groups, operation, actual, expected)
    assert metrics[FIELDS.index("aux_read_statements")] <= 2 * 32 + 2
    output(geometry, groups, operation, "prefix", metrics)


def run(directory):
    print(f"# sqlite={sqlite3.sqlite_version} page_size=4096 journal=WAL synchronous=FULL autocheckpoint=0")
    print("geometry", "groups", "operation", "method", *FIELDS, sep="\t")
    for geometry in ("narrow", "wide"):
        for groups in SCALES:
            with ExitStack() as opened:
                probe_scale(geometry, groups, open_databases(directory, opened, geometry, groups))
    groups = 65536
    with ExitStack() as opened:
        probe_ties(groups, open_databases(directory, opened, "tied", groups))


def open_databases(directory, opened, geometry, groups):
    result = []
    for name in ("sql", "synopsis", "prefix"):
        path = directory / f"{name}-{geometry}-{groups}.sqlite"
        db = opened.enter_context(closing(sqlite3.connect(path, isolation_level=None)))
        result.append((name, Database(db, name)))
    return result


def load(geometry, groups, implementations, rows):
    print(f"# fixture {geometry} groups={groups} used_end={max(size + addr for size, addr in rows)}")
    nodes = sorted(minima(rows).items())
    per_size = [(node - LEAVES, address) for node, address in nodes if node >= LEAVES]
    for name, target in implementations:
        _, metrics = target.measure(lambda: target.bulk_load(rows, nodes, per_size))
        output(geometry, groups, "bulk-load", name, metrics)
        target.conn.execute("ANALYZE")


def check_updated(implementations, rows):
    expected_nodes = minima(rows)
    _, synopsis = implementations[1]
    _, idx = implementations[2]
    assert dict(idx.conn.execute("SELECT * FROM directory")) == expected_nodes
    assert dict(synopsis.conn.execute("SELECT * FROM span_min")) == {
        node - LEAVES: address for node, address in expected_nodes.items() if node >= LEAVES
    }
    assert all(set(target.conn.execute("SELECT * FROM span")) == set(rows)
               for _, target in implementations)


def probe_scale(geometry, groups, implementations):
    db, synopsis, idx = [target for _, target in implementations]
    rows, shorts, ties, need = fixture(groups, geometry)
    low, high = ties
    host_hit = high[1] + need
    host_miss = low[1] + need - 1
    load(geometry, groups, implementations, rows)
    if groups == SCALES[-1]:
        for target in (db, synopsis):
            for method, query in SUFFIX.items():
                plan = target.conn.execute(
                    "EXPLAIN QUERY PLAN " + target.sql_relation(query),
                    (need + HEADER, host_hit - need),
                )
                for row in plan:
                    print(f"# plan {geometry} {target.mode} {method}: {row[-1]}")
    cases = [
        ("adversarial-hit", (need, host_hit, ADDRESS_END)),
        ("adversarial-miss", (need, host_miss, ADDRESS_END)),
        ("exclusive-end-miss", (need, host_hit, low[1] + need)),
        ("open-ceiling", (need, CHUNK_CEILING, ADDRESS_END)),
        ("exact-hit", (low[0], low[1] + low[0], ADDRESS_END)),
        ("remainder-gap-q-plus-1", (need + 1, CHUNK_CEILING, ADDRESS_END)),
        ("remainder-gap-q-plus-2", (need + 2, CHUNK_CEILING, ADDRESS_END)),
    ]
    for operation, request in cases:
        if operation.startswith("remainder-gap"):
            assert oracle(rows, *request)[0] == request[0] + HEADER
        compare_queries(geometry, groups, operation, db, synopsis, idx, rows, request)

    left, right = shorts[1:3]
    merged = (right[1] + right[0] - left[1], left[1])
    operations = [
        ("drop-nonminimum", [high], []),
        ("add-nonminimum", [], [high]),
        ("split-minimum", [low], [(low[0] - need, low[1] + need)]),
        ("coalesce", [left, right], [merged]),
    ]
    for operation, removed, added in operations:
        for method, target in implementations:
            _, metrics = target.measure(lambda: target.update(removed, added))
            output(geometry, groups, operation, method, metrics)
        rows = [row for row in rows if row not in removed] + added
        verify_geometry(rows)
        check_updated(implementations, rows)
        compare_queries(geometry, groups, operation + "-query", db, synopsis, idx,
                        rows, (need, host_hit, ADDRESS_END))

    if groups == SCALES[-1]:
        for method, target in implementations:
            pages = target.conn.execute("PRAGMA page_count").fetchone()[0]
            print(f"# logical-pages {geometry} {method} {pages}")


def probe_ties(groups, implementations):
    geometry = "tied"
    db, synopsis, idx = [target for _, target in implementations]
    winner, larger = (16, 128), (32, 64)
    rows = [larger] + [(16, 128 + i * 32) for i in range(groups)]
    verify_geometry(rows)
    load(geometry, groups, implementations, rows)
    compare_queries(geometry, groups, "all-ties-rejected", db, synopsis, idx,
                    rows, (12, 64 + 12, ADDRESS_END))
    compare_queries(geometry, groups, "lowest-tie", db, synopsis, idx,
                    rows, (12, CHUNK_CEILING, ADDRESS_END))
    for name, target in implementations:
        _, metrics = target.measure(lambda: target.update([winner], []))
        output(geometry, groups, "remove-lowest-tie", name, metrics)
    rows.remove(winner)
    check_updated(implementations, rows)
    compare_queries(geometry, groups, "next-lowest-tie", db, synopsis, idx,
                    rows, (12, CHUNK_CEILING, ADDRESS_END))


if __name__ == "__main__":
    if len(sys.argv) != 1:
        sys.exit("usage: python3 -B probe.py")
    with tempfile.TemporaryDirectory(prefix="ih-chunk-prefix-") as scratch:
        run(Path(scratch))
