"""Storage-only trial for head-bound ordinary Array occupancy and charge."""

from dataclasses import dataclass
from contextlib import closing
import sqlite3

WIDTH = 32
EMPTY = bytes(WIDTH)
SLOT_BYTES = 20
OWNER_DIRECTORY = -1
CHARGE_BYTES = 32
SCHEMA = """
CREATE TABLE head (single INTEGER PRIMARY KEY CHECK(single=1),
  token BLOB NOT NULL, frontier INTEGER NOT NULL, charge INTEGER NOT NULL, owners BLOB NOT NULL);
CREATE TABLE occupancy (domain INTEGER NOT NULL, depth INTEGER NOT NULL,
  prefix INTEGER NOT NULL, bits BLOB NOT NULL, PRIMARY KEY(domain, depth, prefix)) WITHOUT ROWID;
CREATE TABLE owner (id INTEGER PRIMARY KEY, length INTEGER NOT NULL,
  count INTEGER NOT NULL, attributed INTEGER NOT NULL, items BLOB NOT NULL);
CREATE TABLE item (owner INTEGER NOT NULL, idx INTEGER NOT NULL, record BLOB NOT NULL,
  PRIMARY KEY(owner, idx)) WITHOUT ROWID;
CREATE TABLE outbox (frontier INTEGER PRIMARY KEY, token BLOB NOT NULL, transaction_data BLOB NOT NULL);
"""


class ProofError(Exception):
    """A missing row or inconsistent head cannot be interpreted as absence."""


def require(condition, reason):
    if not condition:
        raise ProofError(reason)


def capacity(count):
    return 0 if count == 0 else 1 << max(2, (count - 1).bit_length())


def occupied(bits, key):
    require(len(bits) == WIDTH, "bitmap width")
    return bool(bits[key // 8] & (1 << (key % 8)))


def bit_with(bits, key, present):
    result = bytearray(bits)
    mask = 1 << (key % 8)
    if present:
        result[key // 8] |= mask
    else:
        result[key // 8] &= ~mask
    return bytes(result)


@dataclass(frozen=True)
class Head:
    token: bytes
    frontier: int
    charge: int
    owners: bytes


@dataclass(frozen=True)
class Owner:
    length: int
    count: int
    attributed: int
    items: bytes


class Store:
    def __init__(self, conn):
        self.conn = conn
        self.steps = 0
        self.reads = 0
        self.rows = 0
        self.bytes = 0
        self.writes = 0
        self.write_bytes = 0
        self.conn.set_progress_handler(self.progress, 1)

    def progress(self):
        self.steps += 1
        return 0

    def counts(self):
        return dict(
            reads=self.reads, returned_rows=self.rows, returned_bytes=self.bytes,
            writes=self.writes, write_payload_bytes=self.write_bytes, sqlite_steps=self.steps,
        )

    def read(self, query, args, width):
        self.reads += 1
        row = self.conn.execute(query, args).fetchone()
        if row is not None:
            self.rows += 1
            self.bytes += width
        return row

    def write(self, query, args, width):
        self.writes += 1
        self.write_bytes += width
        return self.conn.execute(query, args).rowcount

    def head(self, expected):
        row = self.read("SELECT token, frontier, charge, owners FROM head WHERE single=1", (), 80)
        require(row is not None, "missing head")
        head = Head(*row)
        require(head.token == expected, "head mismatch")
        require(head.frontier >= 0 and head.charge >= 0 and len(head.owners) == WIDTH, "invalid head")
        return head

    def directory(self, domain, depth, prefix):
        row = self.read(
            "SELECT bits FROM occupancy WHERE domain=? AND depth=? AND prefix=?",
            (domain, depth, prefix), WIDTH,
        )
        require(row is not None and len(row[0]) == WIDTH and row[0] != EMPTY,
                "missing or empty occupied directory page")
        return row[0]

    @staticmethod
    def digits(key):
        require(0 <= key < 2**32, "key geometry")
        return key.to_bytes(4, "big")

    def contains(self, domain, root, key):
        parts = self.digits(key)
        bits = root
        prefix = 0
        for depth, digit in enumerate(parts):
            if not occupied(bits, digit):
                return False
            prefix = (prefix << 8) | digit
            if depth != 3:
                bits = self.directory(domain, depth + 1, prefix)
        return True

    def membership_with(self, domain, root, key, present, *, required=None):
        parts = self.digits(key)

        def patch(bits, depth, prefix):
            digit = parts[depth]
            was_present = occupied(bits, digit)
            if depth == 3:
                if required is not None:
                    require(was_present == required, "unexpected existing membership")
                return bit_with(bits, digit, present)
            child_prefix = (prefix << 8) | digit
            child = self.directory(domain, depth + 1, child_prefix) if was_present else EMPTY
            updated = patch(child, depth + 1, child_prefix)
            if child != updated:
                args = (domain, depth + 1, child_prefix)
                if updated == EMPTY:
                    self.write("DELETE FROM occupancy WHERE domain=? AND depth=? AND prefix=?", args, 9)
                else:
                    self.write(
                        "INSERT INTO occupancy VALUES (?,?,?,?) "
                        "ON CONFLICT(domain,depth,prefix) DO UPDATE SET bits=excluded.bits",
                        (*args, updated), 9 + WIDTH,
                    )
            return bit_with(bits, digit, updated != EMPTY)

        return patch(root, 0, 0)

    def owner(self, head, key):
        if not self.contains(OWNER_DIRECTORY, head.owners, key):
            return None
        row = self.read(
            "SELECT length,count,attributed,items FROM owner WHERE id=?", (key,), 12 + WIDTH,
        )
        require(row is not None, "missing occupied owner")
        owner = Owner(*row)
        require(0 <= owner.attributed <= owner.count <= owner.length < 2**32, "invalid owner header")
        require(len(owner.items) == WIDTH and ((owner.items == EMPTY) == (owner.count == 0)),
                "invalid item root")
        return owner

    def point(self, head, key, index):
        owner = self.owner(head, key)
        if owner is None:
            return "absent-owner", None
        if index >= owner.length:
            return "outside", None
        if not self.contains(key, owner.items, index):
            return "hole", None
        row = self.read("SELECT record FROM item WHERE owner=? AND idx=?", (key, index), SLOT_BYTES)
        require(row is not None and len(row[0]) == SLOT_BYTES, "missing or invalid occupied item")
        return "present", row[0]

    def add_owner(self, head, key, length, items):
        owners = self.membership_with(OWNER_DIRECTORY, head.owners, key, True, required=False)
        root = self.add_items(key, EMPTY, length, items)
        self.write("INSERT INTO owner VALUES (?,?,?,?,?)",
                   (key, length, len(items), sum(record[1] != 0 for _, record in items), root), 16 + WIDTH)
        return Head(head.token, head.frontier, head.charge + capacity(len(items)) * CHARGE_BYTES, owners)

    def add_items(self, key, root, length, items):
        for index, record in items:
            require(0 <= index < length and len(record) == SLOT_BYTES, "item geometry")
            root = self.membership_with(key, root, index, True, required=False)
            self.write("INSERT INTO item VALUES (?,?,?)", (key, index, record), 8 + SLOT_BYTES)
        return root

    def append_item(self, head, key, index, record):
        owner = self.owner(head, key)
        require(owner is not None and index == owner.length and index < 2**32 - 1,
                "append requires an existing owner's end")
        root = self.add_items(key, owner.items, index + 1, [(index, record)])
        self.write(
            "UPDATE owner SET length=?,count=?,attributed=?,items=? WHERE id=?",
            (index + 1, owner.count + 1, owner.attributed + (record[1] != 0), root, key),
            16 + WIDTH,
        )
        delta = (capacity(owner.count + 1) - capacity(owner.count)) * CHARGE_BYTES
        return Head(head.token, head.frontier, head.charge + delta, head.owners)

    def publish(self, expected, next_token, transaction, operation):
        with self.conn:
            self.conn.execute("BEGIN IMMEDIATE")
            proof = self.head(expected)
            next_head = operation(proof)
            frontier = proof.frontier + 1
            self.write("INSERT INTO outbox VALUES (?,?,?)",
                       (frontier, next_token, transaction), 40 + len(transaction))
            require(self.write(
                "UPDATE head SET token=?,frontier=?,charge=?,owners=? WHERE single=1 AND token=?",
                (next_token, frontier, next_head.charge, next_head.owners, expected), 80,
            ) == 1, "publication head moved")
