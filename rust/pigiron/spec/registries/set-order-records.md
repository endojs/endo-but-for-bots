---
id: set-order-records
kind: registry
target: rust
depends: [persistent-set, heap-point-records, map-order-records, map-order-index, script-symbols]
affects: [SET-KEY-1, SET-INDEX-1, SET-WRITE-1, SET-ITERATION-1, SET-STATE-1, HEAP-RECORDS-1, STORE-POINT-LOOKUP-1, STORE-COMPATIBILITY-1]
---

# Indexed Set checkpoint records

The plain and consumer-enabled profile 24 formats admit the following Heap
records. Earlier profiles reject them. The namespaces are independent of Map's.
All identities are existing nonzero heap IDs and fixed-width integers are
unsigned big-endian. Preserve current profile limits on canonical Value records.

| Heap key prefix (hex) | Key suffix | Record |
| --- | --- | --- |
| `01` | Set identity | Kind `14`, then live size, next ordinal and first ordinal (three u64s) |
| `01` | Set Iterator identity | Kind `15`, then kind `00` for values or `01` for entries |
| `18` | Set identity, first ordinal u64, canonical member Value | Member ordinal u64 |
| `19` | Set identity, first ordinal u64, member ordinal u64 | Canonical member Value |
| `1a` | Set identity, first ordinal u64, depth u8, radix prefix u64 | Nonzero live-child mask u16 |
| `1b` | Set Iterator identity | `00` for done or `01` followed by next ordinal u64 and source Set ID |

The default prototypes are Set.prototype and SetIteratorPrototype respectively.
Prototype overrides, ordinary properties and extensibility use inherited records.
Cursor creation starts at zero. Set metadata starts with three zero fields.
A retained iterator has exactly one cursor record. A completed iterator stores
no source identity. The root mask has depth zero and radix prefix zero. Other
mask records use the digits and unshifted prefix defined by the shared
[order index](../nodes/map-order-index.md). Require exact masks and encodings.

A Set uses the Map canonical key codec over the admitted Value domain,
including current compact native selectors, v11 intrinsic names, well-known and
dynamic symbols, canonical NaN and positive-zero bytes for both zero signs.
Validate dynamic Symbol identities under the inherited Map key rule.
This uses bounded identity metadata reads and excludes description lookup.
An order key encountered on traversal must have exactly the bytes produced by
the canonical codec, including canonical intrinsic identity and Number bits.
A present membership point is precisely one u64 ordinal in the current interval,
which is half-open from first ordinal to next ordinal.
Live size cannot exceed that interval's length.

A fresh add searches the membership point in the current generation.
On absence append at next ordinal and advance it, checking overflow before any
staging. Commit wrapper, member, order and edited masks together. Duplicate add
leaves them clean. Has checks the selected membership record, and reads no order
point or mask. Delete checks that its selected ordinal's order point names the
same canonical value. It removes both points, updates the masks and decrements
size atomically. The edited root is empty exactly when the new size is zero.
Absent delete leaves the records clean.

Clear on a nonempty Set makes live size zero and sets first ordinal to next
ordinal. This retires the previous generation and makes its members invisible.
Clear on an empty Set can leave metadata unchanged. No operation can reactivate
a retired generation. Reclaim by generation using existing snapshot and host
resource rules, without decoding element bodies. Clear itself edits only wrapper
metadata, after the full logical debit. Preserve monotonic next ordinal across
all removals and clears.

Resolve a successor at or after the greater of the cursor and current first
ordinal. Use at most 31 mask reads and one selected order record. The order
record is sufficient for either iterator kind and forEach, with no membership
point read. Validate local interval, selected record and canonical encoding
before returning its reference. On yield save selected ordinal plus one. A
cursor with no successor completes and releases its source. A missing source,
source of the wrong brand or cursor beyond its source's next ordinal is corruption. Iteration and clear never enumerate
a retired interval to reconcile a cursor. Add and delete read and edit at most
16 masks per operation.

Retention traces live members once as edges via their order points when tracing
is required. Set membership point values carry ordinals only. Committed live
Set data remains reachable without tracing on each wake or publication.
Retired records carry no live edges in the current snapshot. The logical heap
transfer validator checks admitted key widths, owners, metadata, canonical
members, iterator edges and touched index relationships under the inherited
failure channel. Transfer may enumerate records as its explicit whole-snapshot
operation. Ordinary open and guest operations validate only required bounded
records and fail on corruption in accessed state without eager consistency
scans. Rollback or storage wait follows the inherited checkpoint boundary.

## Validation vectors

- Inject an out-of-range membership ordinal and test cold has. Remove a selected
  order record, replace its key with a noncanonical encoding, or inject an invalid mask and test
  next and delete on the relevant path. Fail through storage without publishing a
  guest result. Test truncated payloads and active cursors pointing to a Map.
- On logical transfer reject Set metadata and point records under predecessor
  formats, and reject a Set key family owned by another object kind. Exercise a
  transferred current generation with a retired generation and live iterator.
- Trace the same key before, during and after a staged clear. A duplicate add
  and absent delete leave wrapper, membership, order and masks clean. The
  first add after clear writes into the new generation at the unchanged next
  ordinal, while active cursors can observe it.
