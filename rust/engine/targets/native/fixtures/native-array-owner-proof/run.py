"""Compare the trusted-store occupancy prototype against real M4A1 exports."""

import argparse
from contextlib import closing
from hashlib import sha256
import json
from pathlib import Path
import runpy
import shutil
import sqlite3
import struct
import subprocess
import sys
import tempfile

from proof import (
    CHARGE_BYTES, EMPTY, OWNER_DIRECTORY, SCHEMA, SLOT_BYTES,
    ProofError, Store, bit_with, capacity, occupied, require,
)

HERE = Path(__file__).resolve().parent
SIZES = (1024, 40_256)


def open_read(path):
    return sqlite3.connect(path.resolve().as_uri() + "?mode=ro", uri=True)


def native(path):
    with closing(open_read(path)) as conn:
        arry, = conn.execute("SELECT bytes FROM small_sections WHERE id=6").fetchone()
        brands, = conn.execute("SELECT bytes FROM small_sections WHERE id=15").fetchone()
        assert brands == struct.pack(">I", 0), "the construction fixture has no Arguments"
        encoded_manifest, = conn.execute("SELECT value FROM meta WHERE key='manifest'").fetchone()
        absent_owner, = conn.execute(
            "SELECT slot FROM trial_slot_record r WHERE kind=6 "
            "AND NOT EXISTS (SELECT 1 FROM indexed_array_header h WHERE h.owner=r.slot) "
            "AND NOT EXISTS (SELECT 1 FROM trial_free_slot f WHERE f.slot=r.slot) "
            "ORDER BY slot LIMIT 1"
        ).fetchone()
    return arry, sha256(encoded_manifest).digest(), absent_owner


def decode(payload):
    count, = struct.unpack_from(">I", payload)
    position = 4
    rows = {}
    for _ in range(count):
        owner, length, items = struct.unpack_from(">III", payload, position)
        position += 12
        assert owner not in rows
        entries = []
        for _ in range(items):
            index, = struct.unpack_from(">I", payload, position)
            entries.append((index, payload[position + 4:position + 24]))
            position += 24
        rows[owner] = (length, entries)
    assert position == len(payload)
    return rows


def encode(rows):
    result = bytearray(struct.pack(">I", len(rows)))
    for owner, (length, items) in sorted(rows.items()):
        result.extend(struct.pack(">III", owner, length, len(items)))
        for index, record in items:
            result.extend(struct.pack(">I", index))
            result.extend(record)
    return bytes(result)


def seed(path, expected, rows):
    # Offline conversion consumes the entire independently decoded legacy section.
    occupancy = {}

    def include(domain, key):
        prefix = 0
        for depth, digit in enumerate(key.to_bytes(4, "big")):
            node = (domain, depth, prefix)
            occupancy[node] = bit_with(occupancy.get(node, EMPTY), digit, True)
            prefix = (prefix << 8) | digit

    heads, entries = [], []
    charge = 0
    for key, (length, items) in rows.items():
        include(OWNER_DIRECTORY, key)
        for index, record in items:
            include(key, index)
            entries.append((key, index, record))
        heads.append((key, length, len(items), sum(slot[1] != 0 for _, slot in items),
                      occupancy.pop((key, 0, 0), EMPTY)))
        charge += capacity(len(items)) * CHARGE_BYTES
    owners = occupancy.pop((OWNER_DIRECTORY, 0, 0), EMPTY)
    with closing(sqlite3.connect(path)) as conn, conn:
        conn.executescript(SCHEMA)
        conn.execute("INSERT INTO head VALUES (1,?,0,?,?)", (expected, charge, owners))
        conn.executemany("INSERT INTO occupancy VALUES (?,?,?,?)",
                         ((*key, value) for key, value in occupancy.items()))
        conn.executemany("INSERT INTO owner VALUES (?,?,?,?,?)", heads)
        conn.executemany("INSERT INTO item VALUES (?,?,?)", entries)
    return len(occupancy), charge


def export(path, expected):
    # Linear diagnostic. Reconstruct exact membership independently from the
    # canonical keyed rows and compare every directory/header in one snapshot.
    with closing(open_read(path)) as conn:
        conn.execute("BEGIN")
        head = Store(conn).head(expected)
        owners = {
            key: (length, count, attributed, items)
            for key, length, count, attributed, items in conn.execute(
                "SELECT id,length,count,attributed,items FROM owner ORDER BY id"
            )
        }
        rows = {owner: (length, []) for owner, (length, *_) in owners.items()}
        for owner, index, value in conn.execute("SELECT owner,idx,record FROM item ORDER BY owner,idx"):
            require(owner in owners, "orphan item")
            require(0 <= index < owners[owner][0] and len(value) == SLOT_BYTES,
                    "invalid exported item")
            rows[owner][1].append((index, value))

        # Compute the exact child set of each prefix without traversing the
        # stored bitmap path or calling the point reader.
        expected_directory = {}
        def include(domain, key):
            require(0 <= key < 2**32, "invalid exported owner or item key")
            for depth in range(4):
                remaining = (4 - depth) * 8
                prefix = key >> remaining
                child = (key >> (remaining - 8)) & 255
                address = (domain, depth, prefix)
                expected_directory[address] = expected_directory.get(address, 0) | (1 << child)

        charge = 0
        for owner, (length, items) in rows.items():
            _, count, attributed, stored_root = owners[owner]
            require(0 <= count <= length < 2**32 and count == len(items), "invalid owner count")
            require(attributed == sum(value[1] != 0 for _, value in items), "invalid attribute count")
            include(OWNER_DIRECTORY, owner)
            for index, _ in items:
                include(owner, index)
            expected_root = expected_directory.pop((owner, 0, 0), 0).to_bytes(32, "little")
            require(expected_root == stored_root, "invalid owner item root")
            charge += capacity(count) * CHARGE_BYTES
        require(expected_directory.pop((OWNER_DIRECTORY, 0, 0), 0).to_bytes(32, "little")
                == head.owners, "invalid owner directory root")
        directory = {
            (domain, depth, prefix): bits
            for domain, depth, prefix, bits in conn.execute(
                "SELECT domain,depth,prefix,bits FROM occupancy"
            )
        }
        require(directory == {key: bits.to_bytes(32, "little")
                              for key, bits in expected_directory.items()},
                "incomplete or extra occupancy page")
        require(head.charge == charge, "invalid head charge")
    return encode(rows), charge


def export_refuses(path, expected, reason):
    try:
        export(path, expected)
    except ProofError as error:
        assert str(error) == reason, error
    else:
        raise AssertionError("diagnostic accepted invalid keyed Array inventory")


def flat_point(store, owner, index):
    # Comparison with an optional leaf occupancy lookup and no parent witness.
    row = store.read("SELECT length FROM owner WHERE id=?", (owner,), 4)
    if row is None:
        return "absent-owner", None
    if index >= row[0]:
        return "outside", None
    page = store.read(
        "SELECT bits FROM occupancy WHERE domain=? AND depth=3 AND prefix=?",
        (owner, index >> 8), len(EMPTY),
    )
    if page is None or not occupied(page[0], index & 255):
        return "hole", None
    row = store.read("SELECT record FROM item WHERE owner=? AND idx=?", (owner, index), SLOT_BYTES)
    if row is None:
        raise ProofError("missing occupied item")
    return "present", row[0]


def worker(path, expected, operation):
    writable = operation["mode"] in ("publish", "append")
    conn = sqlite3.connect(path) if writable else open_read(path)
    with closing(conn):
        store = Store(conn)
        try:
            if writable:
                key = operation["owner"]
                if operation["mode"] == "publish":
                    items = [(i, bytes.fromhex(record)) for i, record in operation["items"]]
                    def change(head):
                        next_head = store.add_owner(head, key, operation["length"], items)
                        if operation.get("rollback"):
                            raise ProofError("injected after writing owner paths")
                        return next_head
                else:
                    def change(head):
                        return store.append_item(head, key, operation["index"],
                                                 bytes.fromhex(operation["record"]))
                store.publish(expected, bytes.fromhex(operation["next"]), b"proof trial", change)
                result = {"kind": "published"}
            else:
                conn.execute("BEGIN")
                head = store.head(expected)
                if operation["mode"] == "flat":
                    kind, record = flat_point(store, operation["owner"], operation["index"])
                else:
                    kind, record = store.point(head, operation["owner"], operation["index"])
                result = {"kind": kind, "value": record.hex() if record is not None else None,
                          "charge": head.charge, "frontier": head.frontier}
        except ProofError as error:
            result = {"kind": "refused", "reason": str(error)}
        return {**result, **store.counts()}


def launch(path, expected, **operation):
    result = subprocess.check_output([
        sys.executable, "-B", __file__, "--worker", str(path),
        expected.hex(), json.dumps(operation),
    ], text=True)
    return json.loads(result)


def probe(path, expected, owner, index):
    return launch(path, expected, mode="read", owner=owner, index=index)


def publication(path, expected, next_token, key, length, items, *, rollback=False):
    return launch(path, expected, mode="publish", next=next_token.hex(),
                  owner=key, length=length, items=[(i, record.hex()) for i, record in items],
                  rollback=rollback)


def copied_corruption(root, path, expected, selected, index, record):
    prefix = index >> 8
    for case, sql, args, reason in [
        ("missing-owner", "DELETE FROM owner WHERE id=?", (selected,), "missing occupied owner"),
        ("missing-item", "DELETE FROM item WHERE owner=? AND idx=?", (selected, index),
         "missing or invalid occupied item"),
        ("missing-page", "DELETE FROM occupancy WHERE domain=? AND depth=3 AND prefix=?",
         (selected, prefix), "missing or empty occupied directory page"),
    ]:
        damaged = root / f"{case}.sqlite"
        shutil.copyfile(path, damaged)
        with closing(sqlite3.connect(damaged)) as conn, conn:
            assert conn.execute(sql, args).rowcount == 1
            if case == "missing-page":
                # An optional flat occupancy lookup has lost its independent
                # proof that the absent page should exist.
                flat = conn.execute(
                    "SELECT bits FROM occupancy WHERE domain=? AND depth=3 AND prefix=?",
                    (selected, prefix),
                ).fetchone()
                assert flat is None
                assert conn.execute(
                    "SELECT record FROM item WHERE owner=? AND idx=?", (selected, index),
                ).fetchone() == (record,)
        denied = probe(damaged, expected, selected, index)
        assert (denied["kind"], denied["reason"]) == ("refused", reason), denied
        export_refuses(damaged, expected, {
            "missing-owner": "orphan item",
            "missing-item": "invalid owner count",
            "missing-page": "incomplete or extra occupancy page",
        }[case])
        if case in ("missing-owner", "missing-page"):
            flat = launch(damaged, expected, mode="flat", owner=selected, index=index)
            assert flat["kind"] == ("absent-owner" if case == "missing-owner" else "hole"), flat



def extra_row_controls(root, path, expected, absent_owner, record):
    for label, sql, args, reason in [
        ("extra-owner", "INSERT INTO owner VALUES (?,0,0,0,?)",
         (absent_owner, EMPTY), "incomplete or extra occupancy page"),
        ("orphan-item", "INSERT INTO item VALUES (?,0,?)",
         (absent_owner, record), "orphan item"),
        ("extra-occupancy", "INSERT INTO occupancy VALUES (?,3,0,?)",
         (absent_owner, EMPTY), "incomplete or extra occupancy page"),
        ("changed-charge", "UPDATE head SET charge=charge+1", (), "invalid head charge"),
    ]:
        damaged = root / f"{label}.sqlite"
        shutil.copyfile(path, damaged)
        with closing(sqlite3.connect(damaged)) as conn, conn:
            assert conn.execute(sql, args).rowcount == 1
        export_refuses(damaged, expected, reason)


def check(size, root, legacy):
    before, original, non_array = native(legacy / "seed.sqlite")
    after, successor, _ = native(legacy / "point.sqlite")
    inventory, changed = decode(before), decode(after)
    added, = changed.keys() - inventory.keys()
    assert all(changed[owner] == entry for owner, entry in inventory.items())

    path = root / "proof.sqlite"
    pages, charge = seed(path, original, inventory)
    assert export(path, original) == (before, charge)
    disk_bytes = path.stat().st_size
    stored_bytes = 80 + pages * 41 + len(inventory) * 48
    stored_bytes += sum(len(items) * 28 for _, items in inventory.values())
    selected = max(owner for owner, (length, _) in inventory.items() if length == 8)
    index, record = inventory[selected][1][0]
    point = probe(path, original, selected, index)
    assert (point["kind"], point["value"], point["charge"]) == ("present", record.hex(), charge)
    assert probe(path, original, non_array, 0)["kind"] == "absent-owner"
    assert probe(path, original, selected, 8)["kind"] == "outside"
    assert probe(path, successor, selected, index)["reason"] == "head mismatch"
    # Point budget includes a head, both linked directories and one exact item row.
    assert (point["reads"], point["returned_rows"], point["returned_bytes"]) == (9, 9, 336)
    flat = launch(path, original, mode="flat", owner=selected, index=index)
    assert (flat["kind"], flat["value"]) == ("present", record.hex())
    assert (flat["reads"], flat["returned_rows"], flat["returned_bytes"]) == (4, 4, 136)
    copied_corruption(root, path, original, selected, index, record)
    extra_row_controls(root, path, original, non_array, record)
    export_refuses(path, successor, "head mismatch")

    # Trusted authority does not authenticate a structurally valid replacement
    # at a present leaf against the original canonical payload.
    altered = root / "altered-value.sqlite"
    shutil.copyfile(path, altered)
    substitute = inventory[selected][1][1][1]
    assert substitute != record
    with closing(sqlite3.connect(altered)) as conn, conn:
        assert conn.execute("UPDATE item SET record=? WHERE owner=? AND idx=?",
                            (substitute, selected, index)).rowcount == 1
    assert probe(altered, original, selected, index)["value"] == substitute.hex()
    assert export(altered, original)[0] != before

    # Measure the actual Array delta created by the real native closure point.
    length, items = changed[added]
    assert len(items) == 5
    rolled_back = publication(path, original, successor, added, length, items, rollback=True)
    assert rolled_back["reason"] == "injected after writing owner paths"
    assert export(path, original) == (before, charge)
    assert probe(path, original, selected, index)["frontier"] == 0
    with closing(open_read(path)) as conn:
        assert conn.execute("SELECT count(*) FROM outbox").fetchone() == (0,)
    publish = publication(path, original, successor, added, length, items)
    assert publish["kind"] == "published", publish
    assert publish["reads"] <= 32 and publish["writes"] <= 20, publish
    actual, next_charge = export(path, successor)
    assert actual == after
    reopened = probe(path, successor, added, items[0][0])
    assert reopened["kind"] == "present" and reopened["value"] == items[0][1].hex()
    assert reopened["frontier"] == 1 and reopened["charge"] == next_charge
    assert publication(path, original, successor, added, length, items)["reason"] == "head mismatch"

    # No empty owner is persisted by the real construction fixture. An explicit
    # synthetic owner and existing-owner charge change cover those point cases.
    empty_owner = added + 1
    assert empty_owner not in changed
    empty_head = sha256(successor + b"empty-array-control").digest()
    assert publication(path, successor, empty_head, empty_owner, 1, [])["kind"] == "published"
    assert probe(path, empty_head, empty_owner, 0)["kind"] == "hole"
    assert probe(path, empty_head, empty_owner, 1)["kind"] == "outside"
    assert probe(path, empty_head, non_array, 0)["kind"] == "absent-owner"
    changed[empty_owner] = (1, [])
    assert export(path, empty_head) == (encode(changed), next_charge)

    appended = sha256(empty_head + b"append-array-control").digest()
    edit = launch(path, empty_head, mode="append", next=appended.hex(),
                  owner=selected, index=8, record=record.hex())
    assert edit["kind"] == "published", edit
    assert edit["reads"] <= 9 and edit["writes"] <= 7, edit
    # The selected item aliases the same slot record after appending, without
    # assigning the storage-only experiment any guest identity semantics.
    assert probe(path, appended, selected, 8)["value"] == record.hex()
    assert probe(path, appended, selected, index)["value"] == record.hex()
    changed[selected] = (9, [*changed[selected][1], (8, record)])
    assert export(path, appended) == (encode(changed), next_charge + 8 * CHARGE_BYTES)
    assert probe(path, appended, selected, 8)["charge"] == next_charge + 8 * CHARGE_BYTES
    with closing(open_read(path)) as conn:
        assert conn.execute("SELECT frontier,token FROM outbox ORDER BY frontier").fetchall() == [
            (1, successor), (2, empty_head), (3, appended),
        ]
    print(json.dumps(dict(
        size=size, owners=len(inventory), canonical_bytes=len(before), directory_rows=pages,
        seed_charge=charge, seed_logical_bytes=stored_bytes, seed_sqlite_bytes=disk_bytes,
        point=point, flat_point=flat, actual_add=publish, append=edit, after_charge=next_charge,
    ), sort_keys=True), flush=True)


def prepare_native(data):
    fixture = HERE.with_name("native-aot-indexed-closure") / "cold_owner_ab.py"
    runner = runpy.run_path(str(fixture))
    trial = runner["trial"]
    common = trial["COMMON"]
    common["check_consumer_dependencies"]()
    producer = common["build"](trial["ENGINE"], "ironhorse-runtime", "ih_aot_rooted_compile")
    consumer = common["build"](
        trial["REPO"], trial["SQLITE"], "ih_aot_combined_restart", trial["NATIVE_FEATURE"],
    )

    def save_seed(path):
        with closing(open_read(path)) as source, closing(sqlite3.connect(path.with_name("seed.sqlite"))) as target:
            source.backup(target)

    for size in SIZES:
        runner["run_fill"](
            data / str(size), producer, consumer, True, projection=True,
            size=size, check_scale=True, on_seed=save_seed,
        )


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--native-fixtures", type=Path, help="reuse closed seed.sqlite and point.sqlite pairs")
    args = cli.parse_args()
    with tempfile.TemporaryDirectory(prefix="ih-array-owner-proof-") as directory:
        root = Path(directory)
        native_data = args.native_fixtures
        if native_data is None:
            native_data = root / "native"
            native_data.mkdir()
            prepare_native(native_data)
        for size in SIZES:
            proof_data = root / str(size)
            proof_data.mkdir()
            check(size, proof_data, native_data / str(size))


if __name__ == "__main__":
    if len(sys.argv) == 5 and sys.argv[1] == "--worker":
        print(json.dumps(worker(Path(sys.argv[2]), bytes.fromhex(sys.argv[3]), json.loads(sys.argv[4]))))
    else:
        main()
