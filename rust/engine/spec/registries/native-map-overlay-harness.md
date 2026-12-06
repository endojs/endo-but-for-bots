---
id: native-map-overlay-harness
kind: registry
target: rust
depends: [native-durable-map, native-publication]
affects: [IH-MAP-KEY-1, IH-MAP-EDIT-1, IH-MAP-ITER-1, IH-MAP-PUBLISH-1, IH-ACC-PROFILE-1]
---

# M4P2 Number overlay contract for independent tests

This packet fixes the interface of the first disposable layer against M4P1.
The layer is a safe Rust model with an ordered resident source and test doubles.
Freeze these values for the model. Release limits remain open.
Use the [mutation decision](../decisions/native-map-mutation.md) and
[vectors](native-map-mutation-vectors.md) as the semantic witnesses and the native Map
ownership and review registries to trace IH-MAP-KEY-1, EDIT-1 and ITER-1.
A passing seam test establishes those specific model observations.
The graph retains its integration, release witness and clear compatibility holes.

## Types and test entry points

Place the successor in `rust/engine/ironhorse-vm/src/trial_map/successor.rs`, exposed
as `trial_map::successor` for the resident tests and future snapshot adapter.
Use existing `Slot`, `SlotIndex`, `TrialMapKey`, `trial_map_key` and
`trial_map_value_allowed`. Prefixed or module-qualified names are internal Rust API.
Keep M4P1 types and source signatures intact. The VM crate forbids unsafe code.

```rust
pub struct Scope {
    pub namespace: u64,
    pub generation: u64,
}
pub struct Header {
    pub owner: u32,
    pub scope: Scope,
    pub count: u32,
    pub next_ordinal: u64,
}
pub struct Base {
    pub epoch: u64,
    pub header: Header,
}
pub struct Order {
    pub scope: Scope,
    pub ordinal: u64,
}
pub struct Row {
    pub order: Order,
    pub canonical_key: TrialMapKey,
    pub key: Slot,
    pub value: Slot,
}

pub enum SourceFault {
    StaleBase,
    Unavailable,
    Corrupt,
}

pub trait Source {
    fn by_key(&self, base: Base, key: TrialMapKey) -> Result<Option<Row>, SourceFault>;
    fn at_or_after(&self, base: Base, q: u64) -> Result<Option<Row>, SourceFault>;
    fn predecessor(&self, base: Base, ordinal: u64)
        -> Result<Option<Order>, SourceFault>;
    fn successor(&self, base: Base, ordinal: u64)
        -> Result<Option<Order>, SourceFault>;
}

pub enum Edit {
    Set { key: Slot, value: Slot },
    Delete { key: Slot },
    Clear,
}
pub enum Effect { Replaced, Inserted, Deleted(bool), Cleared(bool) }
pub enum Refusal {
    Owner,
    Header,
    Key,
    Value,
    Cursor,
    Calls,
    Capacity,
    Counter,
    PrivateBudget,
    DeltaRows,
    DeltaBytes,
    HistoryRows,
    HistoryBytes,
}
pub enum Error<E> { Refused(Refusal), Source(SourceFault), Admission(E) }

pub struct Inventory {
    pub rows: u64,
    pub bytes: u64,
}
pub struct Delta {
    pub base: Base,
    pub header: Header,
    pub deletes: Vec<Order>,
    pub puts: Vec<Row>,
}
pub struct Group { /* private */ }

impl Group {
    pub fn new(
        source: std::rc::Rc<dyn Source>,
        epoch: u64,
        headers: &[Header],
        inventory: Inventory,
    ) -> Result<Self, Error<std::convert::Infallible>>;
    pub fn header(&self, owner: u32) -> Result<Header, Error<std::convert::Infallible>>;
    pub fn point(&self, owner: u32, key: Slot)
        -> Result<Option<Row>, Error<std::convert::Infallible>>;
    pub fn next(&self, owner: u32, q: u64)
        -> Result<Option<Row>, Error<std::convert::Infallible>>;
    pub fn edit<E>(
        &mut self,
        owner: u32,
        edit: Edit,
        admit: impl FnOnce(u64) -> Result<(), E>,
    ) -> Result<Effect, Error<E>>;
    pub fn deltas(&self) -> Vec<Delta>;
    pub fn projected_inventory(&self) -> Inventory;
    pub fn mutator_calls(&self) -> u32;
}
```

Derive Copy, Clone, Debug and PartialEq for plain records and comparable result enums
where the fields permit them. Source methods return owned values with no escaped borrow.
The resident backing indexes immutable rows by canonical key and ordinal, with the same
ordered projections as the planned SQLite source. Its fixture builder may validate and
enumerate before constructing the Group. Independently written witnesses can implement
Source directly and count calls or inject malformed returned records.

## Preconditions, admission and failure

- Group owns the aggregate limits for one or two distinct preselected owners. The base
  epoch and header remain fixed for the Group. Attach checks nonzero distinct namespaces,
  valid geometry, count within capacity and at most next ordinal, and inventory caps.
  The host validates the branded owner wrapper, epoch/head pairing, namespace watermark
  and seed before attach. The same owner slot in a later incarnation needs a new namespace.
  This API does not allocate namespaces. Only generation starts at zero on a fresh owner.
- Namespace, generation and next ordinal fit SQLite's nonnegative i64 domain.
  `i64::MAX as u64` is a legal terminal next ordinal and cursor. A live row ordinal is
  strictly less than its base or staged next ordinal. A greater cursor is refused before
  a read. Insertion at terminal next ordinal and clear at terminal generation with
  nonzero count fail with Counter. Empty clear is valid at terminal generation.
- Validate Number keys before source access. Admit only Integer/Number representations
  matching the existing canonical encoding with tag zero. Normalization exposes positive
  zero on insert, uses the existing NaN canonicalization and leaves the stored key Slot
  untouched on replacement. Store entry Slots without linkage. Use VM value copying
  conventions for transient argument Slots and reject malformed committed Slots.
  A selected row certifies its exact scope, ordinal bound, key class, canonical key and
  allowed value; point also checks equality with the requested canonical key.
  The backing validates selected committed reference locators against live instance
  kind and free state. A new reference value must already have passed the VM's live
  locator check. The byte codec alone provides no incarnation proof.
- Source implementations validate epoch/header pairing and return authoritative absence
  only after a successful seek. A selected lower-bound row must have ordinal at least
  the bound. Neighbors are strict, nearest physical predecessor/successor in the immutable
  base and must have matching scope and valid bounds. The VM checks returned metadata
  before using it. A lying adapter's claim of absence or nearest order requires offline
  verification or independent source tests. No online inventory scan supplies that proof.
- Each syntactically admitted mutator consumes one group call attempt before probing,
  including misses, empty clears and calls that fail later. Invalid owner/arguments and
  brand/petrify failures are upstream of this counter. A full call counter refuses the
  next attempt before source work. Resolve the branch and preflight every checked counter,
  arithmetic limit and interval before calling `admit` once with the Map-only raw debit.
  The closure is a host debit check with no guest reentry. After success apply the planned
  edit with no further fallible admission or source access. All errors preserve header,
  point/ordinal trees, masks, retiring roots, budget reservations and projected inventory.
  Already attempted calls and source diagnostic counts may remain advanced. Rust process
  allocation failure is outside the recoverable API, and the logical reservation bounds
  must be enforced before materializing an edit. Failed admission is a distinct error.
- Reads perform no private mutations or debit. The future VM applies the branch price
  before exposing a get/has result or changing cursor state or entering a callback.
  An owned row can outlive the source borrow. There is no last-selected cache.
  `next` returns only a candidate or absence, leaving q and done state to the caller.

## Overlay and deltas

Use a point override keyed by TrialMapKey, ordinal-keyed replacements and deletions,
an ordered append tree and a tree of coalesced half-open masks. A point override resolves
before the single base key seek. Reinsert after base deletion gets a new ordinal,
keeps the base delete, and takes over the point override. Deleting that append must
preserve the underlying tombstone without a source seek. Carry the tombstone state
in the append override, or retain a conservative negative override with bounded space.
A set replacement keeps its ordinal, key Slot and live count. A miss delete and an empty
clear debit but leave the overlay and header alone.

A base delete at D seeks ordinal-only P < D and N > D, then masks [P+1,N), with zero
and base next ordinal as the missing-neighbor defaults. Merge touching runs on each side.
These immediate neighbor runs bound the merge work even for a long mask.
For q inside a mask use the right endpoint as the base lower bound. Skip base at or above
the base fence or after generation advance. Seek appends at the original q and merge the
candidates, applying a replacement once. A masked base return is corrupt. No retry scan.
Successor may avoid a base seek when the immutable header count is zero.

Effective clear changes generation and count, preserves next ordinal, and moves old
roots by ownership into a pre-reserved retirement list. Empty clear moves nothing.
Do not deallocate old tree nodes in the clear call. Teardown is outside the operation.
No advanced-generation read falls through to base. Only the final generation contributes
puts after an effective clear, and that owner has zero physical deletes. Retired committed
rows still count in inventory. Ordinal gaps are legal and permanently reserved even when
an insertion and deletion leave no row delta. This can produce a header-only update.

Export at most one Delta per dirty owner ordered by owner. Deletes and puts are each
ordered by ordinal. A replacement appears in puts, a base delete in deletes, and only
surviving appends in puts. Header dirt is determined by comparison with the base plus
presence of row changes. Apply all physical deletes before any puts, then update headers
under the same checked writer transaction. `deltas` is a bounded host export and does
not read the source. Inventory projects physical rows and weights from committed totals:
unchanged generation subtracts each base delete and adds each surviving append,
replacement contributes zero, advanced generation adds its surviving appends and
retains every physical baseline row. Namespace retirement is later work.

The first layer discards a Group on abort or after exporting a trial result.
A later durable acknowledgement constructs a fresh Group only after proof, with the
proved epoch, inventory and final headers. B-only failure rebuilds from the committed
base plus the accepted prefix, replaying its reservations and original receipt.
Attempted host replay work has a separate counter and never extends the accepted debit.

## Trial limits and measurement

- One or two owners, each with up to 1,004,096 live rows. This admits a one-million-row
  fixture plus the call-cap maximum of appends. Keep historical envelope ceilings of
  16,000,000 heap slots, 512 MiB chunk arena and 64 directory headers at the outer gate.
- 4,096 admitted mutator calls per group across owners. Reserve 1,024 logical private
  bytes per successful state-changing edit, up to 4 MiB, without refunds across clear
  or deletion. Include active and abandoned root bundles, interval bookkeeping and
  fixed transient edit metadata in that accounting. Pre-reserve 4,096 retirement
  positions at group attach. Bound retained tree entries by the constant number of tree
  updates per edit. The logical model is not an allocator/RSS measurement. Record actual
  allocation sizes or enforce a separate allocator-backed cap before qualifying that claim.
- Current aggregate Delta may contain at most 2,048 physical row actions and 96 KiB
  logical Map bytes including changed headers. Charge 24 bytes per delete (three u64
  scope/order fields), 65 per put (24 + 9 canonical key bytes + two 20-byte Slots), and
  32 per header (u32 owner, two u64 scope fields, u32 count, u64 next ordinal).
  Retained physical inventory admits up to 4,194,304 rows and 260 MiB weighted row bytes
  across owners, allowing active million-row owners plus retained clear-generation
  fixtures. The two ceilings are independently meaningful only if the future row format
  has variable weights. For fixed 65-byte rows they coincide exactly. Independent
  one-over tests can use a tighter injected byte bound in the cap helper, or exercise
  the coincident ceiling and report the single effective limit.
- Per call, transferred selected Map record payload is at most 512 logical bytes.
  Count one 65-byte full row and up to two 24-byte ordinal projections, with at most
  one value locator check for Number keys. Count wrapper, header and locator reads
  separately. A put plus header is 97 logical bytes, a delete plus header is 56,
  and a pure effective clear is 32 with zero entry transfers or entry writes.
  The corresponding maximum changed Map payload per call is 256 logical bytes.
  Report checked Map payload before SQL framing separately from actual pages and WAL.
- Preserve M4P1's 64 KiB opaque consumer cursor ceiling. That record is a different
  denominator from Map deltas and the full admitted write set. Before a future writer
  can qualify, bind a full-write-set limit covering slot records, pages, chunks,
  sections, indexes, Map headers and rows, publication data and ordinary root edges.
  This seam has no full writer or writer byte counter; the first-layer caps alone
  confer no full-write-set admission. Apply existing limits independently on free
  metadata, small state, journal, output and attempted replay.
- Raw Map debit for the admission closure: set replacement 32,797, insert 49,201,
  delete miss 16,393, delete hit 32,777, clear 16,384 + 8 * prior live count.
  Use checked raw arithmetic. The remaining proposals are size 16,384, get/has 16,393,
  iterator creation and each forEach charge 16,384, next 16,440 and entries yield
  16,496. Whole accepted debit floors cumulative raw / 65,536 once. Generic dispatch and
  callback costs are priced separately. Neither probes, masks, root drops nor replay
  determine guest receipts.
- Count point, lower-bound and neighbor seeks even on misses, transferred rows by
  projection, SQL VM steps and full-scan steps, and distinct 4 KiB touches by scoped
  route. Use `fixed.entry` at both fixture sizes for later warm/cold physical gates.
  Inventory scans, offline seed work, cursor updates, object body loads and WAL are
  separate reported phases. Long sparse and masked runs must retain the same bound.

## Integration boundaries and hazards

- VM `trial_map.rs` M4P1 uses dense u32 ordinals, ordinal < count, continuous
  traversal and a cached point row to bridge `find` and `at`. Its `CollectionData`
  in `bulk.rs` uses legacy append/removal, sequence compaction and table-length state.
  A future explicit Number successor variant routes branded operations in
  `interp/natives/collection.rs` before that path. Both upsert forms require a
  prelookup guard. Existing resize, insertion, native-frame and allocation charges
  require an audit before replacing covered debits with fallible `charge_and_check`.
  The admission closure may use split access to meter state. If the Interp API needs
  a sequential internal prepare/apply split, tie the plan to its exact owner/base and
  private revision, consume it once, and forbid reentry or mutation between phases.
- `ironhorse-snapshot/src/machine.rs` owns StorePageSource and its scoped RefCell
  borrow, lease, baseline check and `StoreFault` unwind. `store.rs` owns HeapStore
  hooks, exact batch admission and `VerifiedCommit`. Add parallel opt-in methods
  with unsupported defaults. Preserve original typed StoreError through the fault
  unwind at the store adapter; seam fakes can return SourceFault directly. Never turn
  query failure into absence. Materialize and validate bounded deltas before the
  writer borrows the store. A late lazy read under the writer borrow is an invariant
  fault. Recheck expected head and base headers within commit isolation.
- `ironhorse-store-sqlite/src/trial_map.rs` owns existing forced point index,
  shared 20-byte Slot codec, kind/free projection and diagnostics. Successor SQL needs
  explicit scope and u64-order validation, the generation-qualified WITHOUT ROWID
  primary key and unique point index, ordinal-only nearest projections and a one-row
  inclusive seek. Existing M4P1 decode and tracing assume dense order; reuse codec and
  selected locator logic, with dedicated successor arithmetic and format gates. Tables
  retaining retired rows cannot cascade from the live owner directory.
- `rust/endo/src/ironhorse_delivery.rs` owns tuple, initializer, limits, indexed
  sessions and acceptance/reconciliation. M4P2/schema 38/profile signatures need
  explicit pairing and fresh disposable fixtures. Historical readers must refuse mixed
  tuples before persistent mutation. Bind any future full-write-set cap, proof, B-only
  replay and acknowledgement there and through the existing indexed publication gate.
- `interp/persist.rs` and `interp/restore.rs` own iterator roster/codec admission.
  A future successor variant persists the existing u64 `coll_seq` directly as an
  inclusive bound. The legacy iterator projection can seek through a position/hint
  and cannot serialize successor state. Exhaustion records done and severs the source
  edge together after debit/allocation. forEach copies Slots and advances its private q
  before the guest callback. Exact trace depends on the marked-owner hook at a clean
  checkpoint and visits active committed rows in order. Neither overlay diagnostics
  nor GC graphs belong in the source trait. Durable maintenance remains blocked.
- Follow `rust/engine/spec/README.md` for the pinned graph workflow. A later integration
  change should update the native ownership map, the corresponding recipe, review
  ledger and named witnesses together with the source. Retained implementation tests
  and generated graph unit checks have distinct results.

Start independent tests with the E2 sparse-order and coalescing vectors and an independent
sorted live-row model. Also record ordered deltas, reference projection counts, stale and
malformed source responses, every refusal state, clear after abandoned edits, two-owner
aggregate call pressure, header-only publication and fresh-Group replay equivalence.

## Adverse model controls

Reject committed Number payloads whose NaN bits differ from the VM's canonical
encoding, and reject a stored negative-zero key before it can reach an iterator.
Accept transient negative-zero keys and preserve negative-zero values.
At attach require aggregate physical row count to cover all live owner counts.
At a full history, a delete can make room for an append in a second owner.
A subsequent clear of the first owner would retain the formerly deleted base row.
Refuse that clear before charging if the other append would then overflow the inventory.
Rebuild the accepted changes against the same base after abandoning a tentative clear.
