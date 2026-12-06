"""Check the unpublished prefix across a resumed-job fuel refusal."""

from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import re
import sqlite3
import struct
import subprocess

BATCH_KEY = "native-publication:fixture-v1:batch:"
STATE_KEY = "native-publication:fixture-v1:state"
STATE_HEADER = struct.Struct(">13s16sQ32sQ")
PROOF = struct.Struct(">16s16sQ16sQ32s")
EFFECT = struct.Struct(">IQ")
REFUSAL = re.compile(
    r"combined staged refusal Err\(Fuel \{ attempted_raw: Some\((\d+)\),"
    r" attempted_whole: Some\((\d+)\), last_settled_raw: (\d+) \}\)"
)
GROUPED_COMMIT = "combined grouped publication before=1 after=3 inputs=2 batches=2"
FAILURE_DISPATCH = re.compile(r"combined staged failure dispatch=(\d+)")
PROCESS_TIMEOUT = 60


def read_tables(database):
    """Snapshot every table and the schema from an independent read transaction."""
    with closing(sqlite3.connect(f"{database.as_uri()}?mode=ro", uri=True)) as conn:
        conn.execute("BEGIN")
        schema = conn.execute(
            "SELECT * FROM sqlite_schema ORDER BY type, name"
        ).fetchall()
        tables = {}
        for kind, name, *_ in schema:
            if kind == "table":
                quoted = name.replace('"', '""')
                tables[name] = sorted(conn.execute(f'SELECT * FROM "{quoted}"'))
        return schema, tables


def check_outbox(tables, frontier, groups):
    """Read the committed effect records and validate the proof chain."""
    meta = dict(tables["meta"])
    magic, heap, revision, _, cursor = STATE_HEADER.unpack_from(meta[STATE_KEY])
    assert magic == b"M3-fixture-v1"
    assert revision == len(groups) and cursor == frontier
    rows = [(key, wire) for key, wire in tables["meta"] if key.startswith(BATCH_KEY)]
    assert len(rows) == len(groups)
    ids = set()
    previous_heap = None
    for ordinal, ((key, wire), expected) in enumerate(zip(rows, groups), 1):
        marker, before, prior_revision, after, committed_revision, _ = PROOF.unpack_from(wire)
        assert key == f"{BATCH_KEY}{ordinal:016x}"
        assert (prior_revision, committed_revision) == (ordinal - 1, ordinal)
        assert before != after and (previous_heap is None or previous_heap == before)
        assert marker != bytes(16) and marker not in ids
        ids.add(marker)
        previous_heap = after
        effects = []
        offset = PROOF.size
        while offset < len(wire):
            tag, size = EFFECT.unpack_from(wire, offset)
            offset += EFFECT.size
            assert offset + size <= len(wire)
            effects.append((tag, list(wire[offset:offset + size])))
            offset += size
        assert effects == [(7, value) for value in expected]
    assert previous_heap == heap
    return rows


def inspect_refusal(args, env, inspect):
    """Pause the consumer before retry while a separate SQLite reader checks it."""
    with subprocess.Popen(
        args,
        text=True,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        env={**env, "IH_COMBINED_STAGED_PAUSE": "1"},
    ) as process, ThreadPoolExecutor(max_workers=1) as reader:
        def read_until_refusal():
            lines = []
            for line in process.stdout:
                lines.append(line)
                if line.startswith("combined staged refusal "):
                    assert REFUSAL.fullmatch(line.rstrip()), line
                    return "".join(lines)
            raise AssertionError("missing paused refusal\n" + "".join(lines))

        try:
            trace = reader.submit(read_until_refusal).result(timeout=PROCESS_TIMEOUT)
            inspect()
            tail, _ = process.communicate("\n", timeout=PROCESS_TIMEOUT)
            return subprocess.CompletedProcess(args, process.returncode, trace + tail, "")
        finally:
            if process.poll() is None:
                process.kill()


def read_short_check(output, budget, successful_raw):
    checks = REFUSAL.findall(output)
    assert len(checks) == 1
    attempted_raw, attempted_whole, last_settled_raw = map(int, checks[0])
    assert 0 < last_settled_raw < attempted_raw <= successful_raw
    assert attempted_whole > budget
    dispatches = FAILURE_DISPATCH.findall(output)
    assert len(dispatches) == 1
    return attempted_raw, attempted_whole, last_settled_raw, int(dispatches[0])


def verify_short_check(observed, success, oracle):
    attempted_raw, attempted_whole, last_settled_raw, failed_dispatch = observed
    if oracle is None:
        assert attempted_raw == success["raw"] and attempted_whole == success["whole"]
        assert failed_dispatch == success["dispatches"]
        return
    assert attempted_raw < success["raw"]
    actual = {
        "dispatch_ordinal": failed_dispatch,
        "attempted_raw": attempted_raw,
        "attempted_whole": attempted_whole,
        "last_settled_raw": last_settled_raw,
        "settled_delta_raw": attempted_raw - last_settled_raw,
    }
    assert actual == {key: oracle[key] for key in actual}, (actual, oracle)


def check_grouped(consume, consumer, directory, atoms, branch, binding, expected, ordinary, oracles):
    def run(db, begin, end, *, mode=(), inspect=None):
        return consume(
            consumer, db, atoms, branch, begin, end, binding, mode=mode, inspect=inspect,
        )

    uninterrupted = directory / f"{branch}-grouped-uninterrupted.sqlite"
    reference, output = run(uninterrupted, 0, 6, mode=("grouped",))
    assert output.count(GROUPED_COMMIT) == 1 and not REFUSAL.search(output)
    assert [row["name"] for row in reference] == [
        "seed", "prefix", branch, "finish", "observe", "mappedReopen",
    ]
    effects = [expected[name] for name in (
        "seed", "prefix", branch, f"finish{branch.capitalize()}", "observe", "mappedReopen",
    )]
    assert [row["effects"] for row in reference] == effects
    delivery_fields = ("raw", "whole", "remaining", "dispatches", "effects")
    for ordinal in (1, 2):
        assert tuple(reference[ordinal][key] for key in delivery_fields) == tuple(
            ordinary[ordinal][key] for key in delivery_fields
        )
    exact = reference[2]["whole"]
    one_short = directory / f"{branch}-grouped-one-short.sqlite"
    check_staged(run, one_short, uninterrupted, reference, effects, exact - 1)
    for oracle in oracles:
        interior = directory / f"{branch}-{oracle['budget_whole']}-interior.sqlite"
        check_staged(run, interior, uninterrupted, reference, effects, oracle["budget_whole"], oracle)


def check_staged(run, restarted, uninterrupted, reference, effects, budget, oracle=None):
    exact = reference[2]["whole"]
    mode = ("staged", str(budget), str(exact))
    exact_reference = [*reference[:2], {**reference[2], "remaining": 0}, *reference[3:]]

    memory, output = run(":memory:", 0, 6, mode=mode)
    assert output.count(GROUPED_COMMIT) == 1
    assert output.count("combined replayed prefix frontier=1") == 1
    memory_refusal = read_short_check(output, budget, reference[2]["raw"])
    assert memory == exact_reference

    seed, _ = run(restarted, 0, 1)
    assert seed == reference[:1]
    before = read_tables(restarted)
    batches = check_outbox(before[1], 1, effects[:1])

    def inspect():
        assert read_tables(restarted) == before

    rebuilt, output = run(restarted, 1, 3, mode=mode, inspect=inspect)
    assert output.count(GROUPED_COMMIT) == 1
    assert output.count("combined replayed prefix frontier=1") == 1
    sqlite_refusal = read_short_check(output, budget, reference[2]["raw"])
    assert sqlite_refusal == memory_refusal
    assert rebuilt == exact_reference[1:3]
    midpoint = read_tables(restarted)
    groups = [effects[0], effects[1] + effects[2]]
    assert check_outbox(midpoint[1], 3, groups)[:1] == batches

    for begin in range(3, 6):
        suffix, _ = run(restarted, begin, begin + 1)
        assert suffix == reference[begin:begin + 1]
    assert run(restarted, 6, 6)[0] == []
    final_schema, final_tables = read_tables(restarted)
    reference_schema, reference_tables = read_tables(uninterrupted)
    assert final_schema == reference_schema
    groups.extend(effects[3:])
    pending = check_outbox(final_tables, 6, groups)
    assert pending[:2] == check_outbox(midpoint[1], 3, groups[:2])
    check_outbox(reference_tables, 6, groups)
    # Store incarnation and publication proofs differ across independent databases.
    assert {k: v for k, v in final_tables.items() if k != "meta"} == {
        k: v for k, v in reference_tables.items() if k != "meta"
    }
    verify_short_check(sqlite_refusal, reference[2], oracle)
