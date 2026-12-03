---
id: strong-mark
kind: behaviour
target: rust
world: closed
prefix: MARK
depends: []
---

# Restartable strong marking

## Contract

The trusted adapter supplies a finite, immutable directed graph of strong references with
designated roots and a separate indexed workspace.
This unit advances the workspace by one transition per call.
It confers no deletion or publication authority.

```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SnapshotId(pub [u8; 32]);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct NodeId(pub [u8; 32]);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Budget {
    pub record_operations: u64,
    pub logical_bytes: u64,
}
pub type Work = Budget;

pub const ADVANCING_BUDGET: Budget = Budget {
    record_operations: 8,
    logical_bytes: 453,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Binding {
    pub source: SnapshotId,
    pub scratch: SnapshotId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cursor {
    Roots { after: Option<NodeId> },
    Select,
    Edges { source: NodeId, after: Option<NodeId> },
    Complete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Edit {
    None,
    Discover(NodeId),
    RemovePending(NodeId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Update {
    pub cursor: Cursor,
    pub edit: Edit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Install {
    Applied,
    Stale,
}

pub trait MarkStore {
    type Error;

    fn binding(&mut self) -> Result<Binding, Self::Error>;
    fn cursor(&mut self) -> Result<Option<Cursor>, Self::Error>;
    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, Self::Error>;
    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, Self::Error>;
    fn is_marked(&mut self, node: NodeId) -> Result<bool, Self::Error>;
    fn first_pending(&mut self) -> Result<Option<NodeId>, Self::Error>;
    fn install(
        &mut self,
        expected: SnapshotId,
        update: Update,
    ) -> Result<Install, Self::Error>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Progress {
    Deferred,
    More,
    Complete,
}

#[derive(Debug, Eq, PartialEq)]
pub enum MarkError<E> {
    Stale,
    Source(E),
    InvalidSuccessor,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Step<E> {
    pub progress: Result<Progress, MarkError<E>>,
    pub work: Work,
}

pub fn mark_step<S: MarkStore>(
    expected: SnapshotId,
    store: &mut S,
    budget: Budget,
) -> Step<S::Error>;
```

The adapter gives each graph vertex a stable, injective ordered identifier for the bound
snapshot.
When graph vertices come from variable-width logical keys, their identifiers must resolve
through a reversible mapping such as a workspace index from identifiers to full typed
keys.
A bare truncated digest is insufficient.
Successor calls return the least identifier in their root or adjacency set strictly
greater than the exclusive bound, or the least identifier overall if the bound is absent.
They return `None` exactly when the corresponding range is exhausted.

The adapter binds `source` to the actual graph's lineage and exact committed head, and
`scratch` to the graph for which it initialized the current workspace.
It provides a coherent source view for the call and exclusive ownership of the workspace.
Fresh workspace has neither a cursor nor entries in its marked and pending indexes.
Resume reads a single cursor and uses indexed probes against the same workspace.

`install` checks both bindings against `expected` and applies the cursor and edit as
one atomic workspace update.
`Discover` inserts a point in each of the marked and pending indexes.
`RemovePending` deletes just the selected pending point.
Stale or error returns leave the workspace unchanged.
An adapter with ambiguous write outcomes must reconcile them before presenting this interface.
Reopening a workspace exposes the old transition or the installed transition in full.

The allowance covers logical operations at this interface.
Adapter qualification separately accounts for physical seeks, record encoding and any
construction of the root, adjacency and identity indexes.
The unit assumes complete, correctly projected strong edges and roots.
Weak edges, companion and checkpoint validation, and publication are external.

## Requirements

- **MARK-EPOCH-1** — A sufficient grant checks `binding` before reading the workspace
  cursor. If either identifier differs from `expected`, return `Stale`. Pass
  `expected` to every install and report a stale install as `Stale`.
- **MARK-ROOTS-1** — Interpret an absent cursor as `Roots { after: None }`. In
  `Roots`, probe the next root. For a returned root, probe its mark and atomically
  advance the exclusive bound to the returned root, discovering it only when unmarked.
  On exhaustion install `Select` with no edit. Report `More` for either install.
- **MARK-EDGES-1** — In `Select`, read the least pending identifier. If present,
  atomically remove it from pending and install `Edges { source, after: None }`.
  In `Edges`, probe the next edge of the selected source. For a returned target,
  probe its mark and atomically advance the exclusive bound to that target,
  discovering it only when unmarked. On edge exhaustion install `Select` with
  no edit. Each such successful install reports `More`.
- **MARK-COMPLETE-1** — If selection finds no pending point, atomically install
  `Complete` with no edit and return `Complete`. On a subsequent sufficient
  call with matching bindings and a `Complete` cursor, return `Complete`
  without another install or probe. At completion the marked index is exactly the
  set reached from the roots by zero or more strong edges. A finite graph completes
  after finitely many successful sufficient calls even with cycles or large adjacency
  sets.
- **MARK-RETRY-1** — Report any adapter error as `Source` with the original error.
  A returned successor at or below an existing exclusive bound reports
  `InvalidSuccessor` before mark lookup. After either error or `Stale`, the
  workspace remains unchanged. Retry from persisted state with a fresh adapter
  handle when appropriate. A call issues at most one install.
- **MARK-BUDGET-1** — If either grant falls below `ADVANCING_BUDGET`, return
  `Deferred` with zero work and no adapter calls. Otherwise charge the following
  fixed widths for each actual attempt, before invoking it. Charges include absent
  results, deferral by the adapter as an error, and failures. The reported work
  includes any successful or failed install's full attempt charge.

| Logical action | Operations | Bytes |
| --- | ---: | ---: |
| Read source and workspace bindings | 1 | 64 |
| Read cursor | 1 | 66 |
| Seek root successor | 1 | 65 |
| Seek edge successor | 1 | 97 |
| Look up mark or least pending point | 1 | 32 |
| Install binding check and cursor write | 2 | 130 |
| Discover mark and pending points, in addition to install | 2 | 64 |
| Remove pending point, in addition to install | 1 | 32 |

Cursor width reserves a phase byte, the source identifier, and an optional successor
bound. Probe widths reserve the optional bound and candidate, and the source in the case
of adjacency. The longest transition is the discovery of an unmarked edge target.

## Vectors

Use identifiers whose last byte equals the indicated integer and whose other bytes are
zero.
For each vector begin with matching bindings and the specified workspace unless stated.

| Requirements | Input or condition | Expected |
| --- | --- | --- |
| MARK-BUDGET-1, MARK-EPOCH-1 | Fresh workspace, any graph, a grant of (7, 453) or (8, 452), even if the binding read would fail | `Deferred`, (0, 0), no calls |
| MARK-EPOCH-1 | Either binding differs from expected and the grant is (8, 453) | `Stale`, (1, 64), only a binding read |
| MARK-ROOTS-1, MARK-BUDGET-1 | Fresh workspace with root 2 and exact advancing grant | `More`, (8, 421), cursor `Roots { after: Some(2) }`, marked and pending each contain 2 |
| MARK-EDGES-1, MARK-BUDGET-1 | Cursor `Edges { source: 2, after: None }`, adjacency 2 → 3, only 2 marked and pending empty | `More`, (8, 453), cursor `Edges { source: 2, after: Some(3) }`, marked {2,3}, pending {3} |
| MARK-ROOTS-1, MARK-EDGES-1, MARK-COMPLETE-1, MARK-RETRY-1 | Roots {2,4}; edges 2 → 3, 3 → 2, 4 → 3, 5 → 6, 6 → 5; reopen using the same workspace after every install | Exact marks {2,3,4}; completion on call 13; next sufficient call completes with (2,130), without an install |
| MARK-RETRY-1 | Cursor `Roots { after: Some(2) }`, adapter incorrectly returns 2 | `InvalidSuccessor`, (3, 195), no mark lookup or install |
| MARK-EPOCH-1, MARK-RETRY-1 | Root discovery of 2 as above, but the adapter detects a changed binding inside install | `Stale` with the full discovery charge, workspace remains fresh |

## Decisions

- [Indexed strong marking workspace](../decisions/indexed-strong-mark-workspace.md)
  supplies ordered traversal, independent restart and bounded workspace updates.

## Open questions

None.
