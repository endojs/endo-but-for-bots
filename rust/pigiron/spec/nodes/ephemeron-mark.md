---
id: ephemeron-mark
kind: behaviour
target: rust
world: closed
prefix: EPHMARK
depends: [strong-mark]
---

# Restartable ephemeron marking

## Contract

The trusted adapter supplies one finite immutable graph, with strong roots and
adjacency plus an indexed set of conditional triples. The marker advances its
own revision-bound workspace by one transition per call. The completed marked
index contains the least set closed under strong successors and the rule that
both a conditional row's owner and its key must be marked before the row can
discover its value. This unit issues no deletion or publication authority.

### Rust package and targets

Use the unpublished edition 2024 library package `pigiron-ephemeron-mark`,
version `0.0.0`, at `gen/ephemeron-mark`. Its only dependency is
`pigiron-strong-mark` at `../strong-mark`, using the featureless profile.
Use `src/lib.rs` and an independent `checks` test target at `check/checks.rs`.
Disable automatic targets, unit tests in the library target, and doctests.
Forbid unsafe code in each crate.

### Public declarations

```rust
pub use pigiron_strong_mark::{Binding, Budget, Edit, Install, NodeId, Progress, SnapshotId, Work};

pub const ADVANCING_BUDGET: Budget = Budget {
    record_operations: 9,
    logical_bytes: 581,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct EphemeronId(pub [u8; 32]);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ephemeron {
    pub id: EphemeronId,
    pub owner: NodeId,
    pub key: NodeId,
    pub value: NodeId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cursor {
    Roots { after: Option<NodeId> },
    Select,
    Edges { source: NodeId, after: Option<NodeId> },
    Ephemerons { guard: NodeId, after: Option<EphemeronId> },
    Complete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Update {
    pub cursor: Cursor,
    pub edit: Edit,
}

pub trait EphemeronStore {
    type Error;

    fn binding(&mut self) -> Result<Binding, Self::Error>;
    fn cursor(&mut self) -> Result<Option<Cursor>, Self::Error>;
    fn next_root(&mut self, after: Option<NodeId>) -> Result<Option<NodeId>, Self::Error>;
    fn next_edge(
        &mut self,
        source: NodeId,
        after: Option<NodeId>,
    ) -> Result<Option<NodeId>, Self::Error>;
    fn next_ephemeron(
        &mut self,
        guard: NodeId,
        after: Option<EphemeronId>,
    ) -> Result<Option<Ephemeron>, Self::Error>;
    fn is_marked(&mut self, node: NodeId) -> Result<bool, Self::Error>;
    fn first_pending(&mut self) -> Result<Option<NodeId>, Self::Error>;
    fn install(
        &mut self,
        expected: SnapshotId,
        update: Update,
    ) -> Result<Install, Self::Error>;
}

#[derive(Debug, Eq, PartialEq)]
pub enum MarkError<E> {
    Stale,
    Source(E),
    InvalidSuccessor,
    InvalidIncidence,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Step<E> {
    pub progress: Result<Progress, MarkError<E>>,
    pub work: Work,
}

pub fn mark_step<S: EphemeronStore>(
    expected: SnapshotId,
    store: &mut S,
    budget: Budget,
) -> Step<S::Error>;
```

### Immutable source and atomic workspace

Root and strong edge seeks obey the strong-mark contract. They return the
least identifier strictly above the exclusive bound or the least overall
when the bound is absent. Each source row has a stable, injective EphemeronId
in a separate identity space. Order both identity types by lexicographic
unsigned bytes. Index each row exactly once in each distinct incident
guard's range, where the guards are owner and key. Either incident range
returns the same row. A successor seek returns the row with the least
EphemeronId strictly above the bound, or the least in that guard's range when
the bound is absent. It returns None exactly when the range is exhausted.
A row with identical owner and key occurs once in that range. Distinct rows
with the same endpoints retain distinct identifiers. Use exact seek indexes
that do not walk preceding entries or scan other ranges.

The source projects every required strong reference and root. When a profile
gives authority to recreate manifest-backed objects or well-known symbols,
the adapter includes those admitted identities as roots, using the same NodeId
space as ordinary objects and fresh symbols. WeakSet membership contributes
no row. A WeakMap row contributes only its triple, with no added strong edge.
The source validates roles and referents before supplying the frozen projection.
The marker assumes the completeness of that projection. It can detect a local
bad successor or wrong incident endpoint.

Use strong-mark's exact source and workspace binding rules, fresh workspace
and exclusive workspace ownership. Bind the identifiers and graph projection
to the exact source lineage, head and classifier policy. Bind the workspace to
this marker's cursor format and the same source. A strong-mark workspace with
a previous cursor format cannot be reopened as an ephemeron workspace.
The strong-mark Edit retains its semantics. Discover atomically adds both a
mark and a pending point. RemovePending removes just that pending point.
Install checks both bindings against expected and installs the cursor and the
edit atomically. Stale and definitive adapter errors leave the workspace
unchanged. Remount exposes the old or new transition in full. An adapter
reconciles an ambiguous write outcome before presenting it through this trait.

The charges below describe logical operations on the indexed interface.
Source validation, projection and index construction are separate adapter
work. Charge physical seeks, index work, and actual encoded record work
through the enclosing maintenance contract before enabling collection.
The trusted adapter owns the workspace and prevents mutation between its
probes and atomic install except a source revision change that reports stale.

## Requirements

- **EPHMARK-EPOCH-1** — With a sufficient grant read the binding before the
  cursor. If source or scratch differs from expected, return Stale. Pass
  expected to each install and report a stale install as Stale.
- **EPHMARK-ROOTS-1** — Interpret no cursor as `Roots { after: None }`.
  In Roots seek the next root and test whether it is marked. Atomically advance
  past it and Discover only if unmarked. On exhaustion install Select with no
  edit. Each successful Roots install reports More.
- **EPHMARK-STRONG-1** — In Select, read the least pending point. If present,
  remove it from pending and atomically install
  `Edges { source: node, after: None }`. In Edges seek the next strong
  successor. If present, test its mark, advance the cursor past that target,
  and Discover only when it is unmarked. On exhaustion install
  `Ephemerons { guard: source, after: None }` with no index edit.
  Each of these successful installs reports More.
- **EPHMARK-ACTIVATE-1** — In Ephemerons seek the next row in the selected
  guard's range. For a valid row identify the other guard. If different,
  look up its mark before looking up the value's mark. With identical guards
  the selected node is already marked and its second mark lookup is omitted.
  When both guards are marked, look up the value's mark and Discover only if
  unmarked. If the other guard is unmarked, omit the value probe and edit.
  On any returned valid row atomically advance past its EphemeronId.
  On exhaustion install Select with no edit. Each successful install reports
  More. Visiting the same row through the opposite range cannot enqueue a
  second discovery of an existing marked value.
- **EPHMARK-COMPLETE-1** — If Select finds no pending point, atomically install
  Complete without an index edit and return Complete. A matching sufficient
  call at Complete returns Complete after binding and cursor reads.
  Let V be the final marks, R the roots, E the strong edges out of V, and I
  the count of incident index rows in ranges for V. Starting fresh, without
  failed or deferred attempts, completion takes exactly
  `|R| + |E| + I + 3 * |V| + 2` calls. No source row is visited more than
  twice, and none more than once per distinct guard. At completion V is the
  least fixed point of the source graph. An unrooted dependency cycle and a
  lone marked guard of a two-distinct-guard row cannot activate its value.
- **EPHMARK-RETRY-1** — Report any adapter error as Source with its original
  error. Check a returned successor's ordering before mark lookups. At or
  below an existing bound reports InvalidSuccessor. In the Ephemerons phase
  check the returned row includes the selected guard, after checking order.
  A row with neither guard equal to the selected guard reports InvalidIncidence.
  Each such validation failure returns without an install. Execute at most
  one install per call. A retry uses the persisted cursor and indexes, including
  when a new adapter handle is used.
- **EPHMARK-BUDGET-1** — If either grant is below ADVANCING_BUDGET, return
  Deferred with zero work and without adapter calls. Otherwise charge each
  attempted action before invoking it, including misses and errors.
  No success, failure or stale result refunds attempted work.
  Apply the install surcharge only for the named edit.

| Logical action | Record operations | Logical bytes |
| --- | ---: | ---: |
| Read source and workspace bindings | 1 | 64 |
| Read cursor | 1 | 66 |
| Seek root successor | 1 | 65 |
| Seek edge successor | 1 | 97 |
| Seek incident row successor | 1 | 193 |
| Look up a mark or least pending point | 1 | 32 |
| Check binding and write cursor in install | 2 | 130 |
| Discover mark and pending points, in addition to install | 2 | 64 |
| Remove one pending point, in addition to install | 1 | 32 |

The incident seek reserves the 32-byte guard, 33-byte optional bound and
128-byte candidate. The largest successful or attempted transition looks up
both the other guard and an unmarked value before attempting a Discover.

## Vectors

All identifier bytes are zero except the last, shown in decimal. A row written
`i:(o,k,v)` has identifier i with owner o, key k and value v. Unless stated
otherwise, grants are (9,581), bindings match and pending is empty for supplied
nonfresh cursor states. Workspace diffs mention only changed points.

| Requirements | Input or condition | Expected |
| --- | --- | --- |
| EPHMARK-BUDGET-1, EPHMARK-EPOCH-1 | Grants (8,581) and (9,580), with a binding read that would return an error | Deferred with (0,0) in both cases and no calls |
| EPHMARK-EPOCH-1 | Source mismatch, then separate scratch mismatch | Stale with (1,64) in both cases and no cursor read |
| EPHMARK-ROOTS-1 | Fresh workspace, roots {2} | More with (8,421). Cursor Roots after 2, discover 2 |
| EPHMARK-STRONG-1 | Select with pending {3,4}; then Edges of 3 with sole unmarked successor 6; then its exhaustion | More with (6,324), (8,453), (5,357) respectively. Remove pending 3, discover 6, then enter Ephemerons for 3 |
| EPHMARK-ACTIVATE-1, EPHMARK-BUDGET-1 | Ephemerons for 2 with no bound, marks {1,2}, row 3:(1,2,4) | More with (9,581), cursor after 3, discover 4 |
| EPHMARK-ACTIVATE-1 | Same row in Ephemerons for 1, marks {1,2,4} | More with (7,517), cursor after 3, no index edit |
| EPHMARK-ACTIVATE-1 | Ephemerons for 1, marks {1}, row 3:(1,2,4) | More with (6,485), cursor after 3, no value probe or edit |
| EPHMARK-ACTIVATE-1 | Ephemerons for 2, marks {2}, sole row 3:(2,2,4), then exhaustion | More with (8,549), one value probe, no other guard probe, discover 4. Next More with (5,453) enters Select without edit |
| EPHMARK-COMPLETE-1 | Roots {1,2}; strong 3→4 and 7→6; rows 10:(1,2,3), 11:(4,2,5), 12:(1,6,7), 13:(8,2,9), 14:(5,5,10), 15:(1,99,99). Remount after each call. | Exact marks {1,2,3,4,5,10} on call 31. Pending empty. A repeat reports Complete with (2,130) and no edit |
| EPHMARK-COMPLETE-1 | Source supplies manifest key 2 and owner 1 as roots, row 3:(1,2,4); reverse owner and key in a second run | Marks {1,2,4} on call 15 in both runs |
| EPHMARK-RETRY-1 | Ephemerons for 2 after row 3. Adapter returns row 3:(9,9,4), then on retry row 4:(9,9,4) | InvalidSuccessor then InvalidIncidence, each (3,323), no mark lookup or install, same persisted cursor |
| EPHMARK-RETRY-1 | Ephemerons for 2, marks {1,2}, row 3:(1,2,4). Inject error in the value mark probe, then a stale install, then succeeding retry | Source error with (5,387), then Stale with (9,581), each leaves workspace unchanged. Retry discovers 4 once with (9,581) |

## Decisions

- [Indexed ephemeron marking workspace](../decisions/indexed-ephemeron-mark-workspace.md)

## Open questions

None.
