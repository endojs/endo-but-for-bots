#!/usr/bin/env python3
"""Observe grouped publication against a live object-valued indexed Map."""

import argparse
import json
import os
import shutil
import struct
import subprocess
import tempfile
from pathlib import Path

from collection import HERE, closure, trial
from grouped import BATCH_KEY, EFFECT, PROOF, STATE_HEADER, STATE_KEY, read_short_check
from pruning import READS, compare_tables, copy_closed, header, prepare_maintenance, reader
from recovery import same_store
from store_shape import check_store

SIZES = (1024, 1_000_000)
GROUPED = "combined grouped publication before=0 after=2 inputs=2 batches=1"
REPLAYED = "combined replayed prefix frontier=1"
LIVE = HERE.parent / "native-aot-indexed-closure-live"
LIVE_DRIVERS = ("closureLiveSeed", "closureLiveA", "closureLiveProbe")
MANIFEST_TAIL = struct.Struct(">IIQIQQIQ16s")


def checkpoint(database, frontier, commits):
    """Read the authoritative cursor and ordered outbox independently of the writer."""
    with reader(database) as conn:
        conn.execute("BEGIN")
        manifest, = conn.execute("SELECT value FROM meta WHERE key = 'manifest'").fetchone()
        rows = dict(conn.execute(
            "SELECT key, value FROM meta WHERE key GLOB ? ORDER BY key",
            ("native-publication:fixture-v1:*",),
        ))
    state = rows.pop(STATE_KEY)
    magic, head, revision, profile, cursor = STATE_HEADER.unpack_from(state)
    assert (magic, revision, cursor) == (b"M3-fixture-v1", len(commits), frontier)
    # Current StoreManifest holds VERS, schema, length-prefixed signature and
    # an eight-byte creation record before the fixed heap and checkpoint fields.
    schema, signature_size = struct.unpack_from(">II", manifest, 10)
    assert schema >= 36
    _, _, _, _, _, cranks, _, collections, token = MANIFEST_TAIL.unpack(
        manifest[26 + signature_size:]
    )
    assert (cranks, collections, token) == (frontier, int(frontier >= 3), head)
    if frontier == 0:
        print(f"checkpoint profile={profile.hex()} cranks={cranks} collections={collections}", flush=True)
    size, = struct.unpack_from(">Q", state, STATE_HEADER.size)
    start = STATE_HEADER.size + 8
    transaction = state[start:start + size]
    offset = start + size
    assert state[offset] == bool(commits)
    if not commits:
        assert not rows and state[offset:] == b"\0\0"
        return head, transaction, None
    state_proof = state[offset + 1:offset + 1 + PROOF.size]
    assert state[offset + 1 + PROOF.size:] == b"\0"

    expected = {}
    transition = None
    for index, (last_input, predecessor, old_head, effects) in enumerate(commits, start=1):
        key = f"{BATCH_KEY}{index:016x}"
        if effects:
            wire = rows[key]
            expected[key] = wire
            assert wire[PROOF.size:] == b"".join(
                EFFECT.pack(7, len(record)) + bytes(record) for record in effects
            )
        elif index == revision:
            wire = state_proof
        else:
            continue
        marker, before, base, after, committed, transition = PROOF.unpack_from(wire)
        assert marker == bytes([last_input]) * 16
        assert before == predecessor and after == (head if index == revision else old_head)
        assert before != after and (base, committed) == (index - 1, index)
        if index == revision:
            assert state_proof == wire[:PROOF.size]
    assert rows == expected
    return head, transaction, transition


def one_group(database, predecessor, effects):
    return checkpoint(database, 2, [(2, predecessor, None, effects)])


def check_group_report(rows, output, expected):
    assert output.count(GROUPED) == 1
    assert [row["name"] for row in rows] == ["closureLiveA", "fulfill"]
    assert [row["effects"] for row in rows] == expected
    assert all(row["raw"] > 0 and row["whole"] > 0 and row["dispatches"] > 0 for row in rows)


def check_size(
    directory, writer, atoms, combined, binding, objects, maintenance, live, size, *, through_group,
):
    directory.mkdir()
    mode = (
        "staged-live-closure", binding, str(size), "objects", objects, "maintenance",
        maintenance, live,
    )
    seed, funded, attempt = (directory / f"{name}.sqlite" for name in ("seed", "funded", "attempt"))
    expected = [
        [[2, 2, 0, 7, 1], [17, 19, 31], [19, 31]],
        trial["frozen_json"]("combined-expected.json")["fulfill"],
    ]
    group_effects = expected[0] + expected[1]

    def run(db, begin, end, *, extra=(), inspect=None):
        return trial["consume"](
            writer, db, atoms, "fulfill", begin, end, combined, mode=(*mode, *extra),
            inspect=inspect,
        )

    def interrupt(phase, status, *, extra=()):
        args = [writer, attempt, atoms, "fulfill", "0", "2", combined, *mode, *extra]
        result = subprocess.run(
            args, text=True, capture_output=True, timeout=120,
            env={**os.environ, "RUST_MIN_STACK": "33554432", "IH_COMBINED_COMMIT_EXIT": phase},
        )
        assert result.returncode == status, (phase, result.returncode, result.stdout, result.stderr)
        assert GROUPED not in result.stdout
        assert not any(trial["DELIVERY"].fullmatch(line) for line in result.stdout.splitlines())
        print(f"size={size} group writer exited {phase} commit status={status}", flush=True)

    empty, _ = run(seed, 0, 0)
    assert empty == []
    initial = checkpoint(seed, 0, [])
    check_store(seed, size, point_frontiers=())
    with reader(seed) as conn:
        application_id, = conn.execute("PRAGMA application_id").fetchone()
        assert application_id.to_bytes(4, "big") == b"M6A1"
        seeded_header = header(conn)
        owner, namespace, generation, count, next_ordinal = seeded_header
        assert count == next_ordinal == size
    print(f"size={size} backend=M6A1 owner={owner} namespace={namespace} "
          f"generation={generation} live_rows={count}", flush=True)
    copy_closed(seed, funded)
    copy_closed(seed, attempt)

    reference, reference_output = run(funded, 0, 2)
    check_group_report(reference, reference_output, expected)
    assert REPLAYED not in reference_output
    funded_head = one_group(funded, initial[0], group_effects)
    check_store(funded, size, point_frontiers=())

    exact = reference[1]["whole"]
    recovery = (str(exact - 1), str(exact))
    retry_reference = [reference[0], {**reference[1], "remaining": 0}]
    interrupt("before", 81)
    assert run(attempt, 0, 0)[0] == []
    assert checkpoint(attempt, 0, []) == initial
    same_store(seed, attempt)

    def inspect():
        # M6A1 holds an exclusive SQLite lock even after the VM detaches.
        # The writer is blocked on stdin. Snapshot the stable main file
        # and WAL together so the independent reader sees any committed frames.
        with tempfile.TemporaryDirectory(dir=directory) as temp:
            paused = Path(temp) / "paused.sqlite"
            shutil.copyfile(attempt, paused)
            wal = attempt.with_name(attempt.name + "-wal")
            if wal.exists():
                shutil.copyfile(wal, paused.with_name(paused.name + "-wal"))
            assert checkpoint(paused, 0, []) == initial
            same_store(seed, paused)

    retried, retry_output = run(attempt, 0, 2, extra=recovery, inspect=inspect)
    check_group_report(retried, retry_output, expected)
    assert retried == retry_reference
    assert retry_output.count(REPLAYED) == 1
    refusal = read_short_check(retry_output, exact - 1, reference[1]["raw"])
    assert refusal[1] == exact and 1 < refusal[3] <= reference[1]["dispatches"]
    retry_head = one_group(attempt, initial[0], group_effects)
    assert retry_head[0] != funded_head[0] and retry_head[1:] == funded_head[1:]
    compare_tables(attempt, funded, paired_heads=(retry_head[0], funded_head[0]))

    attempt.unlink()
    copy_closed(seed, attempt)
    interrupt("after", 82, extra=recovery)
    reopened, reopen_output = run(attempt, 2, 2)
    assert reopened == []
    assert reopen_output.count("closure live recovered frontier=2 inputs=2") == 1
    recovered_head = one_group(attempt, initial[0], group_effects)
    assert recovered_head[0] not in (funded_head[0], retry_head[0])
    assert recovered_head[1:] == funded_head[1:]
    compare_tables(attempt, funded, paired_heads=(recovered_head[0], funded_head[0]))

    print(
        f"size={size} SQLite group frontier=2 revision=1 "
        f"refusal_attempted_raw={refusal[0]} refusal_attempted_whole={refusal[1]} "
        f"refusal_settled_raw={refusal[2]} refusal_dispatch={refusal[3]} "
        f"raw={[row['raw'] for row in retried]} whole={[row['whole'] for row in retried]} "
        f"effects={group_effects}",
        flush=True,
    )
    commits = [(2, initial[0], recovered_head[0], group_effects)]
    previous = recovered_head[0]
    continuation = []
    followup_effects = (
        [],
        [[11, 7], [111, 7]],
        [],
        [[3, 0, 7, 1, 1, 1, 11], [17, 19, 31], [19, 31], [3], [15], [4], [21]],
    )
    followup_names = ("closureLiveCollect", "closureLiveNotify", "closureLiveNotify", "closureLiveProbe")
    followups = () if through_group else zip(followup_names, followup_effects, strict=True)
    for end, (name, effects) in enumerate(followups, start=3):
        rows, output = run(attempt, end - 1, end)
        row, = rows
        assert (row["name"], row["effects"]) == (name, effects), row
        rows_read = [(stage, tuple(map(int, counts))) for stage, frontier, *counts in READS.findall(output)
                     if int(frontier) == end]
        if end == 3:
            assert row["dispatches"] == 0
            collected, = [counts for stage, counts in rows_read if stage == "collect"]
            assert collected[1:3] == (0, size), collected
        if end == 6:
            cold, = [counts for stage, counts in rows_read if stage == "cold"]
            assert cold[1:3] == (1, 1), cold
        commits.append((end, previous, None, effects))
        head, _, _ = checkpoint(attempt, end, commits)
        assert head != previous
        commits[-1] = (end, previous, head, effects)
        previous = head
        with reader(attempt) as conn:
            assert header(conn) == seeded_header
        continuation.append(row)
    frontier = 2 if through_group else 6
    if not through_group:
        check_store(attempt, size, point_frontiers=(6,))
        assert run(attempt, frontier, frontier)[0] == []
        assert checkpoint(attempt, frontier, commits)[0] == previous

    memory, memory_output = run(":memory:", 0, frontier, extra=recovery)
    check_group_report(memory[:2], memory_output, expected)
    assert memory == retried + continuation
    assert memory_output.count(REPLAYED) == 1
    assert read_short_check(memory_output, exact - 1, reference[1]["raw"]) == refusal
    warm, warm_output = run(":memory:", 0, frontier, extra=("warm",))
    check_group_report(warm[:2], warm_output, expected)
    assert warm == reference + continuation
    assert REPLAYED not in warm_output
    assert warm_output.count("validated combined frontier=") == 1
    for end in range(3, frontier + 1):
        assert f"closure live warm frontier={end}" in warm_output
    print(
        f"matched size={size} reopened SQLite, retry MemoryStore and uninterrupted "
        f"MemoryStore receipts and effects through frontier={frontier}",
        flush=True,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sizes", type=int, choices=SIZES, nargs="+", default=SIZES)
    parser.add_argument(
        "--through-group", action="store_true",
        help="Stop at the recovered two-input group without running the collection inputs.",
    )
    args = parser.parse_args()
    revision = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=trial["REPO"], text=True,
    ).strip()
    print(f"build revision={revision}", flush=True)
    common = trial["COMMON"]
    common["check_consumer_dependencies"]()
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](
        trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart",
        trial["NATIVE_FEATURE"] + ",publication-test-hooks",
    )
    with tempfile.TemporaryDirectory(prefix="ih-live-staged-") as temp:
        directory = Path(temp)
        writer = directory / "consumer"
        shutil.copy2(consumer, writer)
        atoms = directory / "atoms"
        atoms.mkdir()
        combined = trial["prepare"](atoms, producer, trial["frozen_json"]("combined-inputs.json"))
        binding = closure["prepare"](atoms, producer)
        objects = closure["prepare"](
            atoms, producer, fixture=HERE, drivers=("closureObjectFill62", "closureObjectFill64"),
            binding_file="indexed-closure-object-bindings.bin",
        )
        maintenance = prepare_maintenance(atoms, producer)
        live = closure["prepare"](
            atoms, producer, fixture=LIVE, drivers=LIVE_DRIVERS,
            binding_file="indexed-closure-live-bindings.bin",
        )
        for size in dict.fromkeys(args.sizes):
            check_size(directory / str(size), writer, atoms, combined, binding, objects,
                       maintenance, live, size, through_group=args.through_group)


if __name__ == "__main__":
    main()
