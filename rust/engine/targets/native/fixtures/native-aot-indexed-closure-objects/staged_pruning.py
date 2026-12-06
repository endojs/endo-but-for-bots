#!/usr/bin/env python3
"""Compare a populated grouped history with and without real retired-row pruning."""

import argparse
from dataclasses import dataclass
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import time

from collection import HERE, closure, trial
from grouped import BATCH_KEY, EFFECT, PROOF, STATE_HEADER, STATE_KEY, inspect_refusal, read_short_check
from pruning import READS, compare_tables, copy_closed, header, inventory, prepare_maintenance, reader
from staged import LIVE, LIVE_DRIVERS, MANIFEST_TAIL, SIZES
from store_shape import check_store

HISTORY = HERE.parent / "native-aot-indexed-closure-live-history"
DRIVERS = ("closureLiveRetire",)
FOLLOWUPS = (
    ("closureLiveCollect", []),
    ("closureLiveNotify", [[11, 7], [111, 7]]),
    ("closureLiveNotify", []),
    ("closureLiveProbe", [[3, 0, 7, 1, 1, 1, 11], [17, 19, 31], [19, 31], [3], [15], [4], [21]]),
)
PREPARED = re.compile(
    r"closure history complete frontier=(\d+) revision=(\d+) live=(\d+) retired=(\d+)"
    r" raw=(\d+) whole=(\d+) dispatches=(\d+) max_puts=(\d+)"
    r" max_map_payload_bytes=(\d+) elapsed_ms=(\d+)"
)
MARKER_DOMAIN = b"IHLVPHYS"


@dataclass(frozen=True)
class Checkpoint:
    frontier: int
    revision: int
    profile: bytes
    head: bytes
    predecessor: bytes
    transition: bytes
    transaction: bytes
    batches: dict


def checkpoint(database, frontier, revision, collections, *, previous=None, effects=()):
    """Verify absolute input markers, heap pairing and the complete durable outbox."""
    with reader(database) as conn:
        conn.execute("BEGIN")
        manifest, = conn.execute("SELECT value FROM meta WHERE key = 'manifest'").fetchone()
        rows = dict(conn.execute(
            "SELECT key, value FROM meta WHERE key GLOB ? ORDER BY key",
            ("native-publication:fixture-v1:*",),
        ))
    state = rows.pop(STATE_KEY)
    magic, head, saved_revision, profile, cursor = STATE_HEADER.unpack_from(state)
    assert (magic, saved_revision, cursor) == (b"M3-fixture-v1", revision, frontier)
    schema, signature_size = struct.unpack_from(">II", manifest, 10)
    assert schema >= 36
    _, _, _, _, _, cranks, _, collected, token = MANIFEST_TAIL.unpack(
        manifest[26 + signature_size:]
    )
    assert (cranks, collected, token) == (frontier, collections, head)
    size, = struct.unpack_from(">Q", state, STATE_HEADER.size)
    start = STATE_HEADER.size + 8
    transaction = state[start:start + size]
    tail = state[start + size:]
    assert tail[0] == 1 and tail[1 + PROOF.size:] == b"\0"
    proof = tail[1:1 + PROOF.size]
    marker, predecessor, base_revision, committed, final_revision, transition = PROOF.unpack(proof)
    assert marker == MARKER_DOMAIN + frontier.to_bytes(8, "big")
    assert (base_revision, committed, final_revision) == (revision - 1, head, revision)
    assert predecessor != head and any(predecessor)
    expected = {}
    if previous:
        assert profile == previous.profile
        assert predecessor == previous.head and revision == previous.revision + 1
        expected.update(previous.batches)
    if effects:
        expected[f"{BATCH_KEY}{revision:016x}"] = proof + b"".join(
            EFFECT.pack(7, len(record)) + bytes(record) for record in effects
        )
    assert rows == expected
    return Checkpoint(frontier, revision, profile, head, predecessor, transition, transaction, rows)


def check_transition(state, first, artifact_ids, effects):
    """Check the digest against the publication's own predecessor and input IDs."""
    inputs = b"".join(
        ordinal.to_bytes(8, "big") + artifact
        for ordinal, artifact in enumerate(artifact_ids, start=first)
    )
    marker = MARKER_DOMAIN + state.frontier.to_bytes(8, "big")
    fields = (
        b"ironhorse-native-publication-fixture-v1", state.profile, state.predecessor,
        (state.revision - 1).to_bytes(8, "big"), marker, len(artifact_ids).to_bytes(8, "big"),
        sha256(inputs).digest(), len(effects).to_bytes(8, "big"),
        b"".join(EFFECT.pack(7, len(record)) + bytes(record) for record in effects),
        len(state.transaction).to_bytes(8, "big"), state.transaction,
    )
    assert sha256(b"".join(fields)).digest() == state.transition


def delivery_rows(output, frontiers):
    rows = []
    for match in map(trial["DELIVERY"].fullmatch, output.splitlines()):
        if match:
            name, raw, whole, remaining, dispatches, effects, frontier, allocation, sections = match.groups()
            rows.append({
                "name": name, "raw": int(raw), "whole": int(whole), "remaining": int(remaining),
                "dispatches": int(dispatches), "effects": json.loads(effects),
                "frontier": int(frontier), "allocation": allocation, "sections": sections,
            })
    assert [row["frontier"] for row in rows] == list(frontiers)
    return rows


def check_retired(database, size):
    with reader(database) as conn:
        application_id, = conn.execute("PRAGMA application_id").fetchone()
        assert application_id.to_bytes(4, "big") == b"M6A1"
        owner, namespace, generation, count, next_ordinal = header(conn)
        assert (generation, count, next_ordinal) == (1, size, size + 2)
        rows = list(conn.execute(
            "SELECT generation, ordinal, key, key_slot, value_slot FROM mutable_map_row"
            " WHERE namespace = ? AND ordinal < 4 ORDER BY generation, ordinal",
            (namespace,),
        ))
        assert [row[:2] for row in rows] == [(0, 0), (0, 1), (1, 2), (1, 3)]
        for retired, current in zip(rows[:2], rows[2:], strict=True):
            assert retired[2] == current[2]
            assert closure["reference_slot"](retired[4]) == closure["reference_slot"](current[4])
        return owner, namespace


def check_size(directory, writer, atoms, bindings, size, *, prepare_only, preparation_source):
    directory.mkdir()
    combined, binding, objects, maintenance, live, preparation = bindings
    mode = (
        "staged-live-closure", binding, str(size), "objects", objects, "maintenance",
        maintenance, live, "physical", preparation,
    )
    env = {**os.environ, "RUST_MIN_STACK": "33554432"}
    prepared, deferred, pruned, funded = (
        directory / f"{name}.sqlite" for name in ("prepared", "deferred", "pruned", "funded")
    )
    fills = size // 64
    base = 1 + fills
    revision = 1 + (fills + 7) // 8
    group_effects = [
        [[2, 2, 0, 7, 1], [17, 19, 31], [19, 31]],
        trial["frozen_json"]("combined-expected.json")["fulfill"],
    ]
    effects = group_effects[0] + group_effects[1]

    def artifact(name):
        return sha256((atoms / f"{name}.aot").read_bytes()).digest()

    def invoke(db, begin, end, *, extra=(), inspect=None, stream=False):
        args = [writer, db, atoms, "fulfill", str(begin), str(end), combined, *mode, *extra]
        print(f"{db.name} logical={begin}..{end}", flush=True)
        if stream:
            with subprocess.Popen(args, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                  env=env) as process:
                lines = []
                for line in process.stdout:
                    print(line, end="", flush=True)
                    lines.append(line)
                output = "".join(lines)
                subprocess.CompletedProcess(args, process.wait(), output).check_returncode()
                return output
        if inspect:
            result = inspect_refusal(args, env, inspect)
        else:
            result = subprocess.run(args, text=True, capture_output=True, env=env)
        print(result.stdout + result.stderr, end="", flush=True)
        result.check_returncode()
        return result.stdout

    start = time.monotonic()
    if preparation_source:
        prepared, preparation_log = preparation_source
        setup = preparation_log.read_text()
        print(f"observing closed prepared checkpoint {prepared}", flush=True)
    else:
        setup = invoke(prepared, 0, 0, extra=("prepare",), stream=True)
    info, = (match for line in setup.splitlines() if (match := PREPARED.fullmatch(line)))
    observed_base, observed_revision, live_rows, retired_rows, raw, whole, dispatches, puts, payload, elapsed = (
        map(int, info.groups())
    )
    assert (observed_base, observed_revision, live_rows, retired_rows) == (base, revision, size, 2)
    assert raw > 0 and whole > 0 and dispatches > 0
    assert 0 < puts <= 512 and payload > 0
    fork = checkpoint(prepared, base, revision, 0)
    last_batch = 1 + (fills - 1) % 8
    check_transition(
        fork, base - last_batch + 1, (artifact("closureObjectFill64"),) * last_batch, (),
    )
    owner, namespace = check_retired(prepared, size)
    retired_scope = namespace, 0
    live_inventory = (namespace, 1, size, 2, size + 1)
    assert inventory(prepared) == [(namespace, 0, 2, 0, 1), live_inventory]
    check_store(prepared, size, point_frontiers=(), ordinal_base=2)
    wall_scope = "observation" if preparation_source else "setup_and_observation"
    print(
        f"prepared size={size} owner={owner} profile={fork.profile.hex()} inputs={base} publications={revision} "
        f"live={size} retired=2 bytes={prepared.stat().st_size} "
        f"raw={raw} whole={whole} dispatches={dispatches} max_puts={puts} "
        f"max_map_payload_bytes={payload} preparation_ms={elapsed} "
        f"{wall_scope}_wall_seconds={time.monotonic() - start:.3f}",
        flush=True,
    )
    if prepare_only:
        return prepared

    fork_start = time.monotonic()
    copy_closed(prepared, deferred)
    copy_closed(prepared, pruned)
    copy_closed(prepared, funded)
    for call, removed in enumerate((1, 1, 0), start=1):
        report = invoke(pruned, 0, 0, extra=("prune",))
        assert report.count(f"closure history pruned frontier={base} limit=1 removed={removed}") == 1
        assert checkpoint(pruned, base, revision, 0) == fork
        deleted = min(2, call)
        retired = [(namespace, 0, 1, 1, 1)] if deleted == 1 else []
        assert inventory(pruned) == [*retired, live_inventory]
        compare_tables(prepared, pruned, retired_scope, deleted=deleted)
    compare_tables(prepared, deferred)

    grouped_report = f"combined grouped publication before={base} after={base + 2} inputs=2 batches=1"
    output = invoke(funded, 0, 2)
    assert output.count(grouped_report) == 1
    reference = delivery_rows(output, range(base + 1, base + 3))
    assert [row["name"] for row in reference] == ["closureLiveA", "fulfill"]
    assert [row["effects"] for row in reference] == group_effects
    funded_head = checkpoint(funded, base + 2, revision + 1, 0, previous=fork, effects=effects)
    group_artifacts = artifact("closureLiveA"), artifact("fulfill")
    check_transition(funded_head, base + 1, group_artifacts, effects)
    exact = reference[1]["whole"]
    budgets = str(exact - 1), str(exact)
    expected = [reference[0], {**reference[1], "remaining": 0}]

    def inspect(db, deleted):
        # The paused M6A1 writer retains the exclusive SQLite lock. Copy
        # both stable files so SQLite independently recovers any committed WAL frames.
        with tempfile.TemporaryDirectory(dir=directory) as temp:
            paused = Path(temp) / "observed.sqlite"
            shutil.copyfile(db, paused)
            wal = db.with_name(db.name + "-wal")
            if wal.exists():
                shutil.copyfile(wal, paused.with_name(paused.name + "-wal"))
            assert checkpoint(paused, base, revision, 0) == fork
            compare_tables(prepared, paused, retired_scope, deleted=deleted)

    states = {}
    refusals = []
    for db, deleted in ((deferred, 0), (pruned, 2)):
        output = invoke(db, 0, 2, extra=budgets, inspect=lambda: inspect(db, deleted))
        assert output.count(grouped_report) == 1
        assert output.count(f"combined replayed prefix frontier={base + 1}") == 1
        assert delivery_rows(output, range(base + 1, base + 3)) == expected
        refusal = read_short_check(output, exact - 1, reference[1]["raw"])
        assert refusal[1] == exact and 1 < refusal[3] <= reference[1]["dispatches"]
        refusals.append(refusal)
        state = checkpoint(db, base + 2, revision + 1, 0, previous=fork, effects=effects)
        assert state.head not in (funded_head.head, *(item.head for item in states.values()))
        assert state.transaction == funded_head.transaction
        assert state.transition == funded_head.transition
        compare_tables(
            funded, db, retired_scope, deleted=deleted,
            paired_heads=(funded_head.head, state.head),
        )
        states[db] = state
    assert refusals[0] == refusals[1]
    funded.unlink()
    print(f"matched size={size} group frontier={base + 2} refusal={refusals[0]} "
          f"raw={[row['raw'] for row in reference]} effects={effects}", flush=True)

    ids = {
        "closureLiveCollect": sha256(b"IH-AOT-CLOSURE-LIVE-COLLECT-LARGE-1").digest(),
        "closureLiveNotify": sha256(b"IH-AOT-CLOSURE-LIVE-NOTIFY-1").digest(),
        "closureLiveProbe": artifact("closureLiveProbe"),
    }
    for end, (name, expected_effects) in enumerate(FOLLOWUPS, start=3):
        predecessors = states.copy()
        absolute = base + end
        deliveries = []
        reads = []
        for db in (deferred, pruned):
            report = invoke(db, end - 1, end)
            row, = delivery_rows(report, [absolute])
            assert (row["name"], row["effects"]) == (name, expected_effects)
            deliveries.append(row)
            readings = {
                stage: tuple(map(int, counts))
                for stage, frontier, *counts in READS.findall(report) if int(frontier) == absolute
            }
            if end == 3:
                assert row["dispatches"] == 0 and readings["collect"][1:3] == (0, size)
            if end == 6:
                assert readings["cold"][1:3] == (1, 1)
            reads.append(readings)
            state = checkpoint(db, absolute, revision + end - 1, 1,
                               previous=predecessors[db], effects=expected_effects)
            check_transition(state, absolute, (ids[name],), expected_effects)
            states[db] = state
        assert deliveries[0] == deliveries[1] and reads[0] == reads[1]
        left, right = states[deferred], states[pruned]
        assert left.head != right.head and left.transaction == right.transaction
        compare_tables(deferred, pruned, retired_scope, deleted=2, paired_heads=(left.head, right.head))
    assert inventory(deferred) == [(namespace, 0, 2, 0, 1), live_inventory]
    assert inventory(pruned) == [live_inventory]
    for db in (deferred, pruned):
        check_store(db, size, point_frontiers=(base + 6,), ordinal_base=2)
        assert delivery_rows(invoke(db, 6, 6), ()) == []
        assert checkpoint(
            db, base + 6, revision + 5, 1, previous=predecessors[db], effects=FOLLOWUPS[-1][1],
        ) == states[db]
    print(
        f"matched retired-retained and pruned histories size={size} frontier={base + 6} "
        f"fork_wall_seconds={time.monotonic() - fork_start:.3f}",
        flush=True,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sizes", type=int, nargs="+", default=SIZES)
    parser.add_argument("--prepare-only", action="store_true")
    parser.add_argument(
        "--save-prepared", type=Path,
        help="Save the closed checkpoint to a new file after one preparation.",
    )
    parser.add_argument(
        "--prepared", type=Path, nargs=2, metavar=("DATABASE", "LOG"),
        help="Reuse one closed prepared checkpoint and its driver log for the selected size.",
    )
    args = parser.parse_args()
    if args.save_prepared:
        if not args.prepare_only or len(args.sizes) != 1 or args.prepared:
            parser.error("--save-prepared requires --prepare-only and one new size")
        if args.save_prepared.exists():
            parser.error("--save-prepared requires a new path")
    if args.prepared and len(args.sizes) != 1:
        parser.error("--prepared requires a single size")
    if any(size < 512 or size > 1_000_000 or size % 64 for size in args.sizes):
        parser.error("sizes must be multiples of 64 from 512 through 1,000,000")
    common = trial["COMMON"]
    common["check_consumer_dependencies"]()
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](
        trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart",
        trial["NATIVE_FEATURE"] + ",publication-test-hooks",
    )
    with tempfile.TemporaryDirectory(prefix="ih-live-staged-pruning-") as temp:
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
        prep = closure["prepare"](
            atoms, producer, fixture=HISTORY, drivers=DRIVERS,
            binding_file="indexed-closure-live-history-bindings.bin",
        )
        for size in dict.fromkeys(args.sizes):
            prepared = check_size(
                directory / str(size), writer, atoms,
                (combined, binding, objects, maintenance, live, prep), size,
                prepare_only=args.prepare_only, preparation_source=args.prepared,
            )
            if args.save_prepared:
                wal = prepared.with_name(prepared.name + "-wal")
                assert not wal.exists() or wal.stat().st_size == 0, wal
                with prepared.open("rb") as source, args.save_prepared.open("xb") as target:
                    shutil.copyfileobj(source, target)


if __name__ == "__main__":
    main()
