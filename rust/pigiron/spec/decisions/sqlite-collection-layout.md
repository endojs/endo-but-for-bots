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

New databases use SQLite `user_version` 1.
A dedicated pigiron_collection table stores Heap keys whose first byte is 3
(entry), 4 (order) or 0x12 (mask).
The primary key remains (space, key), preserving one indexed probe and raw
record encodings.
The pigiron_record table serves other keys.
Both tables have complementary SQL CHECK constraints using the same prefix
partition as the adapter.
Point reads, bounded reads, writes and deletes route to the same partition.
Format selection verifies that both partitions are empty.

SQLite `user_version` 0 selects the exact historical shared point-table schema.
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
Both layouts retain their existing records when opened.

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
Measure both layouts against the same fixture and keep historical format 6 and 7
wakes covered.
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
