---
id: sqlite-collection-layout
kind: decision
status: decided
affects: [SQLITE-LAYOUT-1, SQLITE-POINT-LOOKUP-1, WAKE-ACCOUNTING-1]
---

# SQLite collection B-tree isolation

## Evidence and provenance

The shared point table exposed Map candidates while SQLite sought unrelated records.
In the numeric wake fixture, direct and mixed acquisitions reached 81–83 at 1,024
entries and 118–124 at one million entries for the four hits.
The native ceilings are 48 and 84 page acquisitions respectively.

## Decision

Physical layout `user_version` 2 separates Map and Set point rows.
A dedicated pigiron_collection table stores Heap keys whose first byte is 3
(Map entry), 4 (Map order), 0x12 (Map mask), 0x18 (Set membership),
0x19 (Set order), or 0x1a (Set mask).
Set wrappers and iterator cursors stay in pigiron_record.
The primary key remains (space, key), preserving one indexed probe and raw
record encodings.
The pigiron_record table serves other keys.
Both tables have complementary SQL CHECK constraints using the same prefix
partition as the adapter.
Point reads, bounded reads, writes and deletes route to the same partition.
Format selection verifies that both partitions are empty.

SQLite `user_version` 0 selects the exact historical shared point-table schema.
Version 1 selects the original split schema with only Map entries, order and masks
in pigiron_collection. An existing store keeps its physical partition and constraints
across open, rollback, publication and backup. Logical transfer routes each key
according to the destination's physical version.
The logical format discriminator stays independent.
Open validates the required DDL for each supported physical marker and rejects an
unknown version or mixed PigIron schema.
It permits unrelated SQLite user objects and statistics created by `ANALYZE`.
Open performs no record scan or migration.
Initialization sets user_version and creates both tables in the same transaction.
Both tables participate in the existing delivery savepoints, publication and WAL.

## Alternatives

Opening the original table with a warmed cache still visits and processes mixed
candidates.
Moving existing records when a vat wakes would place a complete migration inside
the measured operation.
Every layout retains its existing records when opened.

## Acceptance

Run the same numeric guest seed, lookups, pin operations and controls at 1,024
and one million entries.
Keep the original logical read, fuel and page budgets.
Count direct acquisitions, mixed candidate acquisitions, and their respective
scoped byte charges using the same pinned SQLite hooks.
Identify B-tree roots independently from sqlite_schema and classify targets with
bound keys, checking root and bucket agreement in the trace.
The repeated-point, indexed-range, retained-row and WAL recovery controls must
still expose their excess work.
Keep historical format 6 and 7 wakes covered. For Set measure cold membership and iteration
against the [two-scale guest fixture](../nodes/persistent-set.md).
Verify that an unsupported marker, an inconsistent schema and a mixed schema are
rejected, and that snapshot, rollback, publication and backup preserve both
partitions.
Any work outside the diagnostic hooks remains open and is reported separately.

## Measured result

The numeric hit maximum fell from 83 to 11 acquisitions at 1,024 keys and
from 124 to 21 acquisitions at one million keys.
The independent physical-page census agreed with the point and range trace.
The [probe report](../../tests/support/README.md) includes misses, pin,
follow-pin, and the historical comparison.
WAL-index processing and WAL recovery and checkpoint copying still require
separate collection attribution.

## Packed Set mask layout

The format 25 cold composition probes require bounded page traffic for short
Set successor and result paths.
Packing addresses physical page traffic without changing the logical profile,
meter, checkpoint image, or StoreGroup interface.
New databases use physical `user_version` 3 and initialize the point, metadata,
outbox, and mask tables in the same transaction. Versions 0, 1 and 2 retain their original DDL and routing.
Open does not migrate an existing file or enumerate its rows.

A version 3 database uses the version 2 point tables and a dedicated STRICT
WITHOUT ROWID table `pigiron_set_mask_pack` keyed by `(space, key)`.
The first field is Heap space. Its second field is a representative Set mask
key. Pack only Heap keys of the exact `1a || owner:u64 || generation:u64 ||
depth:u8 || prefix:u64` shape, with nonzero owner, depth 0 through 15, and a
valid unshifted radix prefix (less than 16 to the power of depth).
All other key shapes, including malformed mask-shaped keys, retain the version
2 routes and all StoreGroup behavior.

For prefix zero, use the representative at depth zero and prefix zero for
the same owner and generation, and slot equal to depth. For every nonzero
prefix use the representative at the given depth with its low nibble
cleared, and slot equal to that nibble. A representative for siblings has
nonzero depth. Slot zero of a nonzero-depth representative with prefix zero
is reserved, since that logical key belongs to the zero-prefix pack.
Thus every candidate logical key has exactly one reversible representative
and slot, and no representative spans different owners or generations.

The packed value is exactly 36 bytes. Use an inline-present u16 bitmap, an
escaped-present u16 bitmap, then sixteen two-byte slots, all in big-endian
slot order starting at slot zero. Bit `1 << slot` denotes a slot.
Unset inline slots carry zero bytes. The bitmaps are disjoint and reserved
slots are absent in both. An all-absent pack has no row. An ordinary Put with
exactly two bytes stores both bytes verbatim, even when they are zero.
Every other width, including zero, uses the original opaque value row in
`pigiron_collection` under its exact logical key and sets the escaped bit.
Delete removes the selected slot and any selected escape. Put replaces any
existing encoding of that slot. Operations on the slot preserve its
neighbors. An escaped row requires its corresponding bit, and the escaped
width cannot be two. No StoreGroup operation validates Set mask meaning or
requires that the owner object exist.

Point reads seek a representative and interpret only its selected slot.
An absent representative or absent slot is a logical miss. An inline hit
returns its two bytes and respects even a caller's bound of zero or one.
An escaped hit reads the original row using the existing SQL length guard
when the read is bounded. A missing escape row is corrupt. Use a SQL length
guard on packed reads and export before returning a packed BLOB to Rust.
Validate the exact pack width and framing before supplying a selected slot.
A read never materializes an escaped sibling value. Preserve duplicate
keys, request order, and the distinction between a miss and an empty value.

A metered committed point read uses the same representative, codec, and slot precedence.
Charge one indexed probe for the representative, including a miss, and admit the fixed-width
pack before decoding it.
For an inline hit, also admit the two returned bytes before supplying them.
For an escaped hit, separately admit the indexed seek under the original logical key and
guard the value by the remaining byte grant before materializing it.
Only the escaped slot directs a seek in the collection table.

Apply a stage slice in input order at the logical level, including repeated
updates and deletes of a missing slot. The writer can keep one private
mutable buffer per touched pack within a bounded chunk of a stage call,
reading its existing row at most once in the chunk and writing one final
row or deletion. Opaque escape changes retain order and normal SQLite
failure semantics. Flush inside the existing transaction and delivery
savepoint. No pending edits survive stage return. A writer can retain up to
256 decoded representative rows or misses per group after flushing. Cache
entries match its open transaction and are cleared on delivery rollback or
connection failure. Never cache opaque escape payloads. A public snapshot
read can reuse entries within that one read call.
Read-your-writes, failed-group invalidation, stale snapshots, and backup
continue to use the existing transaction boundaries.

Open validates the exact packing table schema for version 3 and rejects
its presence on versions 0, 1 and 2 as a mixed layout. The existing
empty-lineage checks also inspect the packing table. Transfer export
expands each inline slot to the exact logical key and two-byte value.
Resolve each escaped bit to its raw row and reject duplicates, missing
rows and orphan escapes during export. Give expanded logical points to
the existing transfer validation. Transfer import uses destination layout
routing in its existing single transaction. Backup preserves the chosen
physical layout.

Extend the ownership probe with the packing B-tree root and the same
representative key calculation used for the bound physical lookup.
Audit separator and leaf candidates against that physical address.
Attribute escape probes to the unchanged collection B-tree and classify
the packing root as Set-mask storage. Preserve logical Store counters in
terms of issued point operations. Report representative probes, packed
writes and bytes, and page traffic as physical measurements.

For a dense fresh generation of N successive ordinals starting at zero
there are ceil(N / 16^(16-d)) occupied prefixes at depth d. One special row
carries all 16 zero prefixes. At each depth with P greater than one
occupied prefixes, use ceil(P / 16) additional rows for nonzero prefixes.
This yields 1 physical row for 16 logical rows at N=1 or N=16, 2 for 31
at N=256, and 6 for 82 at N=1,024. These are row counts for the mask
family, not predictions of aggregate page visits. Check external
deletions, disjoint branches and scattered high ordinals as well.
Keep the original numeric-Map and Set wake controls and the profile 25
cold composition page, byte, and checkpoint budgets. Compare identical
logical snapshots and fuel against layout 2, including cold restart,
rollback after spill, and transfer in both directions. Exercise exact
opaque puts (zero, two-byte zero, and oversized blobs), mixed put/delete
sequences, bounded-read failures, and corruption of a packed record or
its escape.

At 1,024 entries, the instrumented first-has vectors took 23 collection
acquisitions and charged 98,870 bytes, with no collection checkpoint frame.
Intersection with one result took 30 acquisitions and charged 152,002 bytes
including three collection checkpoint frames.
At one million entries the corresponding observations were 40 acquisitions
and 172,013 bytes for first-has and 46 acquisitions and 220,685 bytes for
intersection, including three frames.
The non-full-copy limits are 48 acquisitions and 196,608 bytes at 1,024
entries and 84 acquisitions and 344,064 bytes at one million.
