---
id: map-order-index
kind: behaviour
target: rust
world: open
prefix: MAP-ORDER
depends: []
---

# Map order index

This pure unit navigates and updates a sparse radix index of live unsigned 64-bit
insertion positions.
The runtime supplies reads from a single current transactional view and stages the
returned edits with the entry changes.
The unit handles positions only.
The caller owns allocation, generation retirement, record encoding, metering, and
guest values.

## Contract

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    pub depth: u8,
    pub prefix: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    pub node: Node,
    pub mask: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mutation {
    Insert,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderError<E> {
    Read(E),
    Corrupt,
    AlreadyPresent,
    Absent,
}

pub fn successor<E>(
    nonempty: bool,
    after: Option<u64>,
    read: impl FnMut(Node) -> Result<Option<u16>, E>,
) -> Result<Option<u64>, OrderError<E>>;

pub fn update<E>(
    nonempty: bool,
    position: u64,
    mutation: Mutation,
    read: impl FnMut(Node) -> Result<Option<u16>, E>,
) -> Result<Vec<Edit>, OrderError<E>>;
```

The Rust declarations omit function bodies.
A node has depth 0 through 15.
Its prefix is the ordinal shifted right by `4 * (16 - depth)` bits, with root
prefix zero by definition.
For example, at depth 2 the prefix is the ordinal's first two hexadecimal digits
represented as an integer.
Bit zero represents child digit 0, and bit 15 represents child digit 15.
At depth 15 a bit denotes a live ordinal directly.
At smaller depths it denotes a child node containing at least one live ordinal.
Only nonzero masks are present.
The caller's `nonempty` bit represents expected root presence.

## Requirements

- **MAP-ORDER-NEXT-1** — With `None`, return the minimum live position.
  With `Some(p)`, return the least live position strictly greater than `p`.
  Return `None` if the relevant range is empty.
  The position need not itself be live.
  The caller can retain it unchanged across removals and generation changes.
- **MAP-ORDER-UPDATE-1** — Insertion of an absent position sets its leaf bit and
  adds the required ancestor bits.
  Deletion of a live position clears its leaf bit and clears each ancestor bit
  whose child becomes empty.
  Return only changed nodes, shallowest first, with `None` for removal.
  Return `AlreadyPresent` for duplicate insertion and `Absent` for a missing
  deletion, with the view unchanged.
  A successful edit list applied to the same view changes exactly the requested
  position, including when creating the first live position or removing the last.
- **MAP-ORDER-RECORD-1** — Read the root once and check its presence against `nonempty`
  on every call, including a successor request after `u64::MAX`.
  A read reached by a set nonleaf bit must return a nonzero mask.
  A returned zero mask or a missing required node yields `Corrupt`.
  Propagate a read failure unchanged in `Read`.
  Read children only through set bits.
  Missing bits establish absence.
  The unit checks paths it reads and relies on the caller to maintain the rest
  of the index.
- **MAP-ORDER-WORK-1** — A successor makes at most 31 read calls, including
  the root, and never requests a node twice.
  Navigation uses up to one path matching the lower bound and one descent to
  the minimum within the next available higher branch.
  Retain enough information from the lower-bound path to avoid rereads.
  An update makes at most 16 read calls, never requests a node twice and
  emits at most 16 edits.
  Both operations use auxiliary storage bounded by these path lengths.
  Each requested node has only one mask.
  Work is independent of historical positions and of the number of live
  positions outside the paths.

## Vectors

Use an independent ordered set as the behavioral oracle.
Construct masks from ordinal membership and the node definition.
Observe read arguments, attempts and the edit list separately from guest results.

| Probe | Expected observation |
| --- | --- |
| Live positions 0, 15, 16, 255, 256, and u64::MAX. Query before the first, after each live position, and after 1, 14, 254 and 257. | Each result is the least strictly later live ordinal, or absent after u64::MAX. |
| Live positions 0, 1 and 2^63, with cursor 1. Compare with a dense fixture with the same cursor and successor 2. | The results are 2^63 and 2. Each trace makes at most 31 read calls with no repeats. |
| Live position 0 only, with cursor 2^63−1. Repeat with a live ordinal immediately below that cursor. | Both return absent within the read budget regardless of the implied deleted suffix. |
| Insert 0 then 1, delete 0 then 1, insert u64::MAX and delete it. | First insertion emits 16 puts. Inserting 1 and deleting 0 each emit one leaf put. Each final deletion emits 16 removals. The high ordinal uses digit 15 throughout. |
| Insert a live position, delete an absent position, and inject a read error at the root or a required descendant. | Duplicate and missing updates return their specified errors. The injected error is returned without edits. |
| Supply an absent root with `nonempty` true, a zero root mask, and a missing child named by the root. Query after u64::MAX on the absent required root as well. | A traversing operation encountering any fixture returns `Corrupt`. |
| Apply a deterministic sequence of insertions, deletions and successor queries with positions across all 16 digit boundaries. Recreate the view empty and retain old cursor values. | Every outcome agrees with the ordered-set oracle. Paths and edits stay bounded across all operations. |

## Decisions

- [map-order-radix](../decisions/map-order-radix.md) bounds successor and update
  work using fixed-width radix masks (MAP-ORDER-NEXT-1, MAP-ORDER-UPDATE-1,
  MAP-ORDER-RECORD-1 and MAP-ORDER-WORK-1).

## Open questions

The profile integration determines how retired generations are reclaimed.
The unit operates on the current generation only.
