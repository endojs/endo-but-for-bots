---
id: native-logical-inventory-bookmarks
kind: registry
target: rust
depends: [native-logical-inventory, native-inventory-bookmarks]
affects: [RECLAIM-BOUNDS-1, RECLAIM-RACE-1, RECLAIM-COMPAT-1]
---

# Durable positions for the current native logical inventory

The trusted host can capture an existing live logical cursor and restore it in a fresh
process under the same complete expected head, source identifier and absolute stored
path spelling.
The APIs are methods on `SqliteStore`:

```rust
pub fn logical_inventory_bookmark(
    &self,
    expected: &Head,
    source: InventorySourceId,
    cursor: &LogicalInventoryCursor,
    budget: InventoryBudget,
) -> InventoryBookmarkStep<Vec<u8>>;

pub fn restore_logical_inventory_bookmark(
    &self,
    expected: &Head,
    source: InventorySourceId,
    bytes: &[u8],
    budget: InventoryBudget,
) -> InventoryBookmarkStep<LogicalInventoryCursor>;
```

`InventoryBookmarkProgress::Ready` returns the complete encoded bookmark or a new
opaque cursor, respectively.
`Deferred` yields no bytes and no cursor.
The host keeps the original live cursor on deferral.
The source token is unique within the embedding and changes when replacing a database.
The bookmark neither authenticates untrusted input nor establishes prior coverage.
Normal source path and SQLite storage obligations still apply.
The bookmark holds no database handle, transaction or file lock.

## Version 2 framing

The first 40 bytes are:

| Offset | Field |
| --- | --- |
| 0–3 | Magic and version, hex `50 49 42 02` |
| 4 | Physical layout, `03` |
| 5 | Phase, ordinary record `00`, collection `01`, pack `02` |
| 6 | Position variant, range start `00`, after logical key `01`, after representative `02`, within representative `03` |
| 7 | Selector: namespace for after logical key, slot for within representative, zero otherwise |
| 8–39 | 32-byte host source identifier |

Six fields follow, each prefixed by an unsigned big-endian 64-bit width.
In order they are the raw stored absolute path bytes, UTF-8 format, UTF-8 revision,
UTF-8 frontier, opaque consumer bytes and key bytes.
The minimum framed width is 88 bytes before field contents.
Parse the path field as opaque nonempty bytes and compare them exactly to the absolute
path spelling stored at open.
A correctly framed relative-looking path that differs from the stored path is stale.
The decoder never converts supplied path bytes to a filesystem path.
Path portability requires compatible platform and Rust OS string encoding.
The format field accepts the layout-3 inventory tuples
`56`, `56+consumer-invoke-1`, `57`, `57+consumer-invoke-1`, `58+consumer-invoke-1`,
and `61+consumer-invoke-1`.
Any nonempty UTF-8 revision is valid, including Unicode, whitespace and embedded NUL.
Frontier uses the existing canonical unsigned decimal framing without a numeric cap.
The consumer field can be empty.

A range start is valid in any phase, with empty key and zero selector.
After logical key is valid only for ordinary record and collection phases.
Its selector is a known native namespace and its key takes the same physical route
under layout 3 as that phase.
An empty logical key is valid when the table route permits it.
After representative and within representative are valid only in the pack phase and
carry the exact 26-byte canonical physical key.
Within-representative selectors range from 0 through 14.
Slot 15 cannot have a successor in the same pack.
Slot zero of a nonzero-depth zero-prefix representative is reserved and cannot be consumed.
Actual row, occupancy and successor checks occur when the restored position next probes
the source in the live walk. The bookmark codec neither seeks a point nor decodes a pack.

Require full input consumption, checked widths, a recognized phase/variant, canonical
selectors and all required field framing.
The legacy version-1 format is accepted only by its existing historical codec.

## Failure and work order

Zero or insufficient initial grant defers before entering the read transaction.
Within admission, validate the expected exact head, native proof, current tuple and layout
marker as for a live walk. A bookmark operation always concerns an existing position:
a source whose tuple or layout no longer matches the current walk yields stale.
The registered open path must still name a file.
Stale or unsupported native admission fails before parsing input bookmark bytes.
A supported store opened with a different source token, path or current head cannot restore
the position.

After admission, reserve one operation and twice the complete encoded width before
inspect-and-compare work or copying bookmark/cursor fields.
The conservative two widths pay for the bound fields compared and the bytes emitted or
retained. Compute capture width from field lengths. Check width arithmetic for overflow.
On restore, the supplied slice width is available before parsing.
Reserve the entire charge even on an invalid encoded value or stale binding comparison.
Record and byte grants short of this quantum defer with prior admission work reported and
no output. Neither direction probes points or tests any previous position's membership.

On a sufficient restore grant, reject malformed or unknown framing with `Corrupt`
before comparing source, path and head fields.
A recognized physical layout discriminator different from layout 3 has the canonical
layout field width but yields `Stale` after validating the rest of the framing.
Other unsupported layout discriminator bytes are malformed.
Capture detects an incompatible bound live cursor and returns `Stale` without emitting bytes.
After valid framing, any source, path or full head mismatch is `Stale`.
Both operations use at most ten charged operations: eight for head/proof, one layout probe
and one bookmark operation. The byte grant must cover the ordinary admission costs plus
twice the encoded width. No key, path or consumer bytes are copied before the width grant.

## Qualification vectors

| Native fixture or wire fault | Expected observation |
| --- | --- |
| Capture in ordinary, collection, and pack phases, including an empty ordinary key, a routed spill advance, before and after an escaped slot, and at a range start | Format contains exact phase and exclusive position. A fresh process restores the same suffix for each admitted tuple. |
| Zero grant or one fewer charged operation or byte than capture or restore | Deferred with no bookmark/cursor, and all issued work remains within the allowance. A malformed blob with an insufficient encoding grant also defers. |
| Unknown version, old version, truncation, trailing byte, impossible width, noncanonical namespace, invalid key route, invalid representative or reserved slot | Corrupt after charged admission and input width. The legacy codec refuses version 2. |
| Valid position with changed token, path, layout, revision, frontier, consumer bytes or other valid current format | Stale. Exercise cross-process path spelling and replacement under a new assigned source identifier. |
| A well-framed within-pack hint with a nonexistent occupied slot | Restore makes no membership claim. Its next live probe reports corruption before issuing a logical point. |
| Replay a valid bookmark twice or supply a well-framed position after unvisited rows | The same suffix repeats, with no certificate about skipped records or reclamation eligibility. |

The [native restart fixture](../../tests/current_logical_bookmarks.rs) restores the same
stored bookmarks twice in an independent process under both tuples of profiles 56 and 57
and under the consumer tuples of profiles 58 and 61.
For profiles 57, 58 and 61, a separate process opens the successor head and rejects a
bookmark saved before publication.
For the 61 consumer tuple, the fixture checks exact and one-short capture and restore grants
at the ordinary position, range transitions, spill audit and before and after the escaped
slot within the pack walk. Capture and restore each charge ten operations at these positions.
