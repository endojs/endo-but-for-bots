#!/usr/bin/env python3
"""Compare cold shared-child collection after deferred and bounded physical pruning."""

import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import struct
import subprocess
import tempfile
from unittest.mock import patch

from collection import HERE, closure, trial
from grouped import BATCH_KEY, EFFECT, PROOF, STATE_HEADER, STATE_KEY
from store_shape import check_store

LIMIT = 1024
COLLECTION_RAW = 227_213_312
COLLECTION_WHOLE = 3_467
COLLECTION_FUEL = "IH_CLOSURE_COLLECTION_FUEL"
REFUSAL = re.compile(
    r"^closure collection fuel refusal budget=(\d+) attempted_raw=(\d+)"
    r" attempted_whole=(\d+) settled=(\d+)$", re.MULTILINE,
)
SIZES = (1024, 1_000_000)
MAINTENANCE = HERE.parent / "native-aot-indexed-closure-pruning"
DRIVERS = ("closurePruneWeak", "closurePruneSeed", "closureClear",
           "closurePruneObserve", "closurePruneReobserve")
ALLOCATOR_READS = re.compile(
    r"^indexed cold-allocator frontier=(\d+) segments=(\d+) segment_bytes=(\d+)"
    r" probes=(\d+) memberships=(\d+)$", re.MULTILINE,
)
ALLOCATOR_TRACE = re.compile(
    r"^indexed allocator-trace frontier=(\d+) phase=(attach|guest|publish|cold)"
    r" probes=(\d+) distinct=(\d+) segment_reads=(\d+) segment_order=(\S+)"
    r" slot_digest=([a-f0-9]{64})$", re.MULTILINE,
)
READS = re.compile(
    r"^indexed (collect|map|cold) frontier=(\d+) header_rows=(\d+) key_reads=(\d+)"
    r" rows=(\d+) slot_records=(\d+) slot_pages=(\d+) chunk_extents=(\d+)"
    r" logical_bytes=(\d+)$", re.MULTILINE,
)


def allocator_trace(report, frontier, probes, segments):
    traces = {}
    for measured, phase, count, distinct, reads, order, digest in ALLOCATOR_TRACE.findall(report):
        assert int(measured) == frontier and phase not in traces
        count, distinct, reads = map(int, (count, distinct, reads))
        segment_order = () if order == "-" else tuple(map(int, order.split(",")))
        assert len(segment_order) == reads and distinct <= count
        traces[phase] = (count, distinct, segment_order, digest)
    assert tuple(traces) == ("attach", "guest", "publish", "cold"), traces
    attach, guest, publish, cold = traces.values()
    assert cold[0] == probes == attach[0] + guest[0] + publish[0]
    assert cold[2] == attach[2] + guest[2] + publish[2] and len(cold[2]) == segments
    assert max(attach[1], guest[1], publish[1]) <= cold[1] <= attach[1] + guest[1] + publish[1]
    return traces


def reader(database):
    return closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True))


def ordered_rows(conn):
    return conn.execute("SELECT * FROM mutable_map_row ORDER BY namespace, generation, ordinal")


def header(conn):
    row, = conn.execute("SELECT * FROM mutable_map_header")
    return row


def check_seed(database, size):
    """Check every initial key and the distinct object identity stored for it."""
    digest = hashlib.sha256()
    objects = set()
    with reader(database) as conn:
        application_id, = conn.execute("PRAGMA application_id").fetchone()
        assert application_id.to_bytes(4, "big") == b"M6A1"
        owner, namespace, generation, count, next_ordinal = header(conn)
        assert count == next_ordinal == size
        for index, row in enumerate(ordered_rows(conn)):
            assert row[:3] == (namespace, generation, index)
            key, key_slot, value = row[3:]
            assert key == b"\0" + struct.pack(">d", index + 1)
            assert len(key_slot) == len(value) == 20
            objects.add(closure["reference_slot"](value))
            if index == 0:
                selected = row
            digest.update(key + key_slot + value)
        assert len(objects) == index + 1 == size
    return owner, selected, digest.digest()


def check_clear(database, size, seed):
    """The former generation is physically intact and the live entry retains identity."""
    owner, selected, old_digest = seed
    namespace, old_generation, _, key, _, value = selected
    digest = hashlib.sha256()
    with reader(database) as conn:
        assert header(conn) == (owner, namespace, old_generation + 1, 1, size + 1)
        rows = ordered_rows(conn)
        for index in range(size):
            row = next(rows)
            assert row[:3] == (namespace, old_generation, index)
            digest.update(b"".join(row[3:]))
        current, = rows
        assert current[:4] == (namespace, old_generation + 1, size, key)
        assert closure["reference_slot"](current[5]) == closure["reference_slot"](value)
    assert digest.digest() == old_digest


def paired_metadata(conn, head):
    """Check each pairing token and compare the remaining metadata bytes."""
    meta = {}
    for key, value in conn.execute("SELECT key,value FROM meta ORDER BY key"):
        if key == STATE_KEY or key.startswith(BATCH_KEY):
            # The independent checkpoint decoder checks these against their own chains.
            continue
        if key == "manifest":
            offset = len(value) - len(head)
        elif key in ("native-publication:indexed-v1:generation",
                     "native-publication:empty-chunk-free-list:v1",
                     "native-publication:ordered-free-inventory:v1"):
            offset = 8
        else:
            meta[key] = value
            continue
        assert value[offset:offset + len(head)] == head, key
        meta[key] = value[:offset] + value[offset + len(head):]
    return meta


def compare_tables(deferred, pruned, retired_scope=None, *, deleted=LIMIT, paired_heads=None):
    """Compare the schema and every row, omitting exactly the expected deleted keys."""
    with reader(deferred) as left, reader(pruned) as right:
        schema_query = "SELECT * FROM sqlite_schema ORDER BY type, name"
        schema = left.execute(schema_query).fetchall()
        assert schema == right.execute(schema_query).fetchall()
        for kind, name, *_ in schema:
            if kind != "table":
                continue
            if name == "meta" and paired_heads is not None:
                assert paired_metadata(left, paired_heads[0]) == paired_metadata(right, paired_heads[1])
                continue
            quoted = '"' + name.replace('"', '""') + '"'
            query = f"SELECT * FROM {quoted}"
            if name == "mutable_map_row" and retired_scope is not None:
                reference = left.execute(
                    query + " WHERE NOT (namespace = ? AND generation = ? AND ordinal < ?)"
                    " ORDER BY namespace, generation, ordinal",
                    (*retired_scope, deleted),
                )
                actual = ordered_rows(right)
                for expected, found in zip(reference, actual, strict=True):
                    assert expected == found, (name, expected[:3], found[:3])
            else:
                # Compare all persisted fields, including manifest, publication proof,
                # allocator, output batches and the retained-history counters.
                columns = list(left.execute(f"PRAGMA table_info({quoted})"))
                keys = sorted((pk, cid + 1) for cid, _, _, _, _, pk in columns if pk)
                order = [index for _, index in keys] or range(1, len(columns) + 1)
                ordering = ", ".join(map(str, order))
                query += f" ORDER BY {ordering}"
                for expected, found in zip(left.execute(query), right.execute(query), strict=True):
                    assert expected == found, name


def storage(database):
    with reader(database) as conn:
        pages, = conn.execute("PRAGMA page_count").fetchone()
        free, = conn.execute("PRAGMA freelist_count").fetchone()
    return pages, free, database.stat().st_size


def inventory(database):
    with reader(database) as conn:
        return conn.execute(
            "SELECT namespace, generation, count(*), min(ordinal), max(ordinal)"
            " FROM mutable_map_row GROUP BY namespace, generation ORDER BY namespace, generation"
        ).fetchall()


def checkpoint(database, frontier, chain, effects):
    """Decode the frontier, predecessor proof and exactly ordered output occurrences."""
    with reader(database) as conn:
        meta = dict(conn.execute(
            "SELECT key,value FROM meta WHERE key GLOB ? ORDER BY key",
            ("native-publication:fixture-v1:*",),
        ))
    state = meta[STATE_KEY]
    magic, head, revision, _, cursor = STATE_HEADER.unpack_from(state)
    assert magic == b"M3-fixture-v1" and revision == cursor == frontier
    transaction_size, = struct.unpack_from(">Q", state, STATE_HEADER.size)
    offset = STATE_HEADER.size + 8 + transaction_size
    assert state[offset] == int(frontier != 0)
    if frontier:
        proof = state[offset + 1:offset + 1 + PROOF.size]
        marker, before, base_revision, after, committed, _ = PROOF.unpack(proof)
        assert marker == bytes([frontier]) * 16 and before == chain[-1] and before != after
        assert (base_revision, committed, after) == (frontier - 1, frontier, head)
        offset += PROOF.size
    assert state[offset + 1:] == b"\0"
    batches = {key: value for key, value in meta.items() if key.startswith(BATCH_KEY)}
    expected_batches = {f"{BATCH_KEY}{i:016x}": records
                        for i, records in enumerate(effects, start=1) if records}
    assert batches.keys() == expected_batches.keys()
    for key, records in expected_batches.items():
        wire = batches[key]
        ordinal = int(key[len(BATCH_KEY):], 16)
        marker, before, prior, after, committed, _ = PROOF.unpack_from(wire)
        assert marker == bytes([ordinal]) * 16 and (prior, committed) == (ordinal - 1, ordinal)
        assert (before, after) == (chain[ordinal - 1], head if ordinal == frontier else chain[ordinal])
        assert wire[PROOF.size:] == b"".join(
            EFFECT.pack(7, len(record)) + bytes(record) for record in records
        )
    if effects and effects[-1]:
        assert batches[f"{BATCH_KEY}{frontier:016x}"][:PROOF.size] == proof
    return head, state[STATE_HEADER.size + 8:STATE_HEADER.size + 8 + transaction_size]


def copy_closed(source, destination):
    wal = source.with_name(source.name + "-wal")
    assert not wal.exists() or wal.stat().st_size == 0, wal
    shutil.copyfile(source, destination)


def check_size(directory, writer, atoms, combined, binding, objects, maintenance, size):
    mode = ("pruning-closure", binding, str(size), "objects", objects, "maintenance", maintenance)
    deferred = directory / f"deferred-{size}.sqlite"
    pruned = directory / f"pruned-{size}.sqlite"
    names = ("closureClear", "closurePruneCollect", "closurePruneObserve",
             "closurePruneNotify", "closurePruneReobserve", "closurePruneNotify")
    effects = (
        [], [],
        [[2, 2, 0, 7, 1, 1, 1, 0], [17, 19, 23], [17, 19, 31], [19, 31],
         [11], [13], [14], [15], [21]],
        [[11, 7], [111, 7]],
        [[4, 4, 0, 7, 1, 1, 1, 11], [17, 19, 31], [17, 19, 31], [19, 31]],
        [],
    )

    def run(db, begin, end, *, extra=(), fuel=None):
        settings = {} if fuel is None else {COLLECTION_FUEL: str(fuel)}
        with patch.dict(os.environ, settings):
            return trial["consume"](writer, db, atoms, "fulfill", begin, end, combined,
                                    mode=(*mode, *extra))

    def exit_writer(db, begin, end, status, *, extra=(), **settings):
        args = [writer, db, atoms, "fulfill", str(begin), str(end), combined, *mode, *extra]
        result = subprocess.run(
            args, text=True, capture_output=True,
            env={**os.environ, "RUST_MIN_STACK": "33554432", **settings},
        )
        assert result.returncode == status, (result.returncode, result.stdout, result.stderr)
        return result.stdout

    def interrupt(db, begin, end, phase, status, *, extra=()):
        exit_writer(db, begin, end, status, extra=extra, IH_COMBINED_COMMIT_EXIT=phase)
        print(f"writer exited {phase} commit with status {status} at {begin}..{end}", flush=True)

    def verify_delivery(rows, frontier):
        row, = rows
        assert row["name"] == names[frontier - 1], row
        assert row["effects"] == effects[frontier - 1], row
        return row

    run(deferred, 0, 0)
    seed = check_seed(deferred, size)
    check_store(deferred, size, point_frontiers=())
    initial, _ = checkpoint(deferred, 0, (), ())
    cleared = verify_delivery(run(deferred, 0, 1)[0], 1)
    fork_head, _ = checkpoint(deferred, 1, (initial,), effects[:1])
    check_clear(deferred, size, seed)
    copy_closed(deferred, pruned)

    namespace, generation = retired_scope = seed[1][:2]
    live = (namespace, generation + 1, 1, size, size)
    full = [(namespace, generation, size, 0, size - 1), live]
    remaining = [(namespace, generation, size - LIMIT, LIMIT, size - 1)] if size > LIMIT else []
    assert inventory(deferred) == inventory(pruned) == full
    extra = ("prune", fork_head.hex(), str(LIMIT))
    if size == 1024:
        interrupt(pruned, 1, 1, "before", 81, extra=extra)
        assert inventory(pruned) == full
        compare_tables(deferred, pruned)
        # A failed acknowledgement after COMMIT may have removed the first slice.
        interrupt(pruned, 1, 1, "after", 82, extra=extra)
        assert inventory(pruned) == [live]
    else:
        _, report = run(pruned, 1, 1, extra=extra)
        assert f"closure prune removed={LIMIT} limit={LIMIT}" in report, report

    assert inventory(pruned) == [*remaining, live]
    compare_tables(deferred, pruned, retired_scope)
    print(f"prune fork size={size} owner={seed[0]} namespace={namespace} "
          f"retired_generation={generation} current_generation={generation + 1} "
          f"retired={size} removed={LIMIT} retired_remaining={size - LIMIT} live=1", flush=True)

    if size > LIMIT:
        drain = ("drain", fork_head.hex(), str(LIMIT))
        _, report = run(pruned, 1, 1, extra=drain)
        rest = size - LIMIT
        calls = (rest + LIMIT - 1) // LIMIT + 1
        assert f"closure prune drain removed={rest} limit={LIMIT} calls={calls} terminal=0" in report
        assert inventory(pruned) == [live], report
    _, report = run(pruned, 1, 1, extra=extra)
    assert f"closure prune removed=0 limit={LIMIT}" in report, report
    assert inventory(deferred) == full and inventory(pruned) == [live]
    compare_tables(deferred, pruned, retired_scope, deleted=size)
    print(f"prune complete size={size} retired_remaining=0 live=1 "
          f"deferred_storage={storage(deferred)} pruned_storage={storage(pruned)} "
          "(page count, free pages, file bytes)", flush=True)

    short = COLLECTION_WHOLE - 1
    refusals = []
    for db in (deferred, pruned):
        report = exit_writer(db, 1, 2, 83, **{COLLECTION_FUEL: str(short)})
        refusal, = REFUSAL.findall(report)
        budget, raw, whole, settled = map(int, refusal)
        assert (budget, raw, whole) == (short, COLLECTION_RAW, COLLECTION_WHOLE)
        assert 0 < settled < raw
        assert checkpoint(db, 1, (initial,), effects[:1])[0] == fork_head
        compare_tables(deferred, pruned, retired_scope, deleted=size)
        refusals.append(settled)
    assert refusals[0] == refusals[1]
    check_clear(deferred, size, seed)
    print(f"matched short collection size={size} budget={short} "
          f"attempted_raw={COLLECTION_RAW} settled_raw={refusals[0]}", flush=True)

    lost_reply = None
    if size == 1024:
        interrupt(pruned, 1, 2, "before", 81)
        assert checkpoint(pruned, 1, (initial,), effects[:1])[0] == fork_head
        compare_tables(deferred, pruned, retired_scope, deleted=size)
        lost_reply = directory / "collection-lost-reply.sqlite"
        copy_closed(pruned, lost_reply)
        interrupt(lost_reply, 1, 2, "after", 82)
        run(lost_reply, 2, 2)

    heads = {deferred: [initial, fork_head], pruned: [initial, fork_head]}
    recovered = directory / f"notification-lost-reply-{size}.sqlite"
    recovered_chain = []
    deliveries = []
    for end in range(2, len(names) + 1):
        if end == 4:
            recovered_chain = heads[pruned].copy()
            copy_closed(pruned, recovered)
            interrupt(recovered, 3, 4, "before", 81)
            run(recovered, 3, 3)
            head, _ = checkpoint(recovered, 3, recovered_chain[:-1], effects[:3])
            assert head == recovered_chain[-1]
            compare_tables(pruned, recovered)
            interrupt(recovered, 3, 4, "after", 82)
            run(recovered, 4, 4)

        pair = []
        transactions = []
        reads = []
        allocators = []
        for db in (deferred, pruned):
            fuel = COLLECTION_WHOLE if end == 2 else None
            rows, report = run(db, end - 1, end, fuel=fuel)
            row = verify_delivery(rows, end)
            pair.append(row)
            head, transaction = checkpoint(db, end, heads[db], effects[:end])
            heads[db].append(head)
            transactions.append(transaction)
            if end == 2:
                assert row["dispatches"] == 0
                assert (row["raw"], row["whole"], row["remaining"]) == (
                    COLLECTION_RAW, COLLECTION_WHOLE, 0,
                )
            phases = {2: ("collect",), 3: ("map", "cold"), 5: ("map", "cold")}.get(end, ())
            observed = {}
            for phase in phases:
                match, = [match for match in READS.findall(report)
                          if match[:2] == (phase, str(end))]
                counts = tuple(map(int, match[2:]))
                assert counts[2] == 1, counts
                if end != 2:
                    assert counts[1] == 1, counts
                observed[phase] = counts
            reads.append(observed)
            if end in (3, 5):
                match, = ALLOCATOR_READS.findall(report)
                frontier, segments, byte_count, probes, memberships = map(int, match)
                assert frontier == end
                # Eight persisted allocator segments cover 32,768 slot IDs.
                assert segments <= 8 and byte_count <= 8 * 4096 * 4
                assert memberships <= 8 * 4096
                # Membership probes include repeated point queries during guest dispatch.
                assert probes <= 250_000
                traces = allocator_trace(report, end, probes, segments)
                allocators.append((segments, byte_count, probes, memberships, traces))
        if allocators:
            assert allocators[0] == allocators[1], allocators
            segments, byte_count, probes, memberships, traces = allocators[0]
            print(f"matched allocator reads size={size} frontier={end} segments={segments} "
                  f"segment_bytes={byte_count} probes={probes} memberships={memberships}", flush=True)
            for phase, (count, distinct, order, digest) in traces.items():
                print(f"matched allocator trace size={size} frontier={end} phase={phase} "
                      f"probes={count} distinct={distinct} segment_order={order} slot_digest={digest}",
                      flush=True)
        assert reads[0] == reads[1], reads
        for phase, (headers, keys, rows, records, pages, extents, byte_count) in reads[0].items():
            print(f"matched reads size={size} phase={phase} frontier={end} headers={headers} "
                  f"keys={keys} rows={rows} records={records} pages={pages} "
                  f"extents={extents} bytes={byte_count}", flush=True)
        assert pair[0] == pair[1], pair
        assert transactions[0] == transactions[1]
        assert heads[deferred][-1] != heads[pruned][-1]
        deliveries.append(pair[0])
        compare_tables(deferred, pruned, retired_scope, deleted=size,
                       paired_heads=(heads[deferred][-1], heads[pruned][-1]))
        if end == 2 and lost_reply is not None:
            recovered_head, transaction = checkpoint(
                lost_reply, end, (initial, fork_head), effects[:end],
            )
            assert recovered_head != heads[pruned][-1] and transaction == transactions[1]
            compare_tables(pruned, lost_reply, paired_heads=(heads[pruned][-1], recovered_head))
        if end >= 4:
            if end > 4:
                replay, _ = run(recovered, end - 1, end)
                assert verify_delivery(replay, end) == pair[1]
            recovered_head, transaction = checkpoint(recovered, end, recovered_chain, effects[:end])
            assert recovered_head != heads[pruned][-1] and transaction == transactions[1]
            recovered_chain.append(recovered_head)
            compare_tables(pruned, recovered, paired_heads=(heads[pruned][-1], recovered_head))

    assert inventory(recovered) == [live]
    for suffix in ("", "-shm", "-wal"):
        recovered.with_name(recovered.name + suffix).unlink(missing_ok=True)
    print(f"notification recovery size={size} committed callback and job once, repeat empty",
          flush=True)
    assert inventory(deferred) == full and inventory(pruned) == [live]
    check_clear(deferred, size, seed)
    memory, _ = run(":memory:", 0, len(names), fuel=COLLECTION_WHOLE)
    assert memory == [cleared, *deliveries], memory
    print(f"matched size={size} SQLite and MemoryStore receipts, effects, allocator "
          f"and small sections through frontier={len(names)}", flush=True)
    print(f"matched size={size} collection_raw={deliveries[0]['raw']} "
          f"collection_whole={deliveries[0]['whole']} outputs={effects[2:]}", flush=True)
    return closure["logical"](deliveries[1:])


def prepare_maintenance(atoms, producer):
    inputs = json.loads((MAINTENANCE / "inputs.json").read_text())
    assert tuple(inputs) == DRIVERS
    bindings = bytearray()
    for context, name in zip((1, 2, 2, 2, 2), DRIVERS, strict=True):
        atom = inputs[name]
        source = atom["source"].encode("utf-16le")
        row = trial["compile_binding"](atoms, producer, name, source, context)
        assert row[:32].hex() == atom["artifact_sha256"], name
        bindings.extend(row)
    trusted, filename = (MAINTENANCE / "bindings.sha256").read_text().split()
    assert filename == "indexed-closure-pruning-bindings.bin"
    assert hashlib.sha256(bindings).hexdigest() == trusted
    (atoms / filename).write_bytes(bindings)
    return trusted


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sizes", type=int, choices=SIZES, nargs="+", default=SIZES)
    args = parser.parse_args()
    common = trial["COMMON"]
    common["check_consumer_dependencies"]()
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](
        trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart",
        trial["NATIVE_FEATURE"] + ",publication-test-hooks",
    )
    with tempfile.TemporaryDirectory(prefix="ih-child-pruning-") as temp:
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
        results = [check_size(directory, writer, atoms, combined, binding, objects, maintenance, size)
                   for size in dict.fromkeys(args.sizes)]
        assert all(result == results[0] for result in results[1:]), results


if __name__ == "__main__":
    main()
