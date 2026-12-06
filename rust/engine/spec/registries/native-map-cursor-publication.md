---
id: native-map-cursor-publication
kind: registry
target: rust
depends: [native-durable-map, native-publication]
affects: [IH-MAP-KEY-1, IH-MAP-EDIT-1, IH-MAP-ITER-1, IH-MAP-PUBLISH-1, IH-MAP-TRACE-1, IH-MAP-FORMAT-1, IH-DLV-ROLLBACK-1, IH-ACC-PROFILE-1, IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1]
---

# M4C1 live Number Map cursors

Use the [point controls](native-map-point-publication.md) and
[ordering decision](../decisions/native-map-mutation.md) as the basis for this trial.
Start at `9595e6752`. The point profile rejects creation of these iterators.

Use one selected owner, primitive values and
the same strict, offline bootstrap, including its retained Map-data iterator refusal.
Exercise keys, values, entries and the native default entries alias, including
ordinary implicit iteration. Defer forEach, upsert, reference values, identity keys,
pins, portable images and exact collection of the indexed representation.

## Immutable trial identity and limits

Use `Program::compile_cursor(scripts, tag, initializer)`,
`MemoryStore::new_cursor_publication()` and SQLite
`create_cursor_publication(path, profile)` or `open_cursor_publication(path, profile)`.
Use the existing create_indexed, resume_indexed and delivery APIs.
Bind application ID `M4C1`, schema 38, signature `IH-M4C-1/<profile hex>`, this packet,
the existing point contract, cursor price schedule and catalog into the trial tuple.
Keep the existing header, inventory, generation and entry tables.
Use fresh histories and the exact profile across attach, replay and reconciliation.
Refuse cross-mode creation, opening and resume, including files without any cursors.
Keep point publication and historical readers available in their own modes.
A trial built with a different source digest still requires its exact executable.

Preserve the 4,096 mutator attempts, 4 MiB private reservation, 2,048 row actions,
96 KiB Map delta, 1,004,096 live and 4,194,304 retained row limits. Retain the separate
64 KiB consumer cursor and indexed small-state limits. Account cursor records in
the existing side-state size and allocator budgets. Charge and cap host work as
well as guest fuel. Count one inclusive row seek per active next, two ordinal-only
neighbor seeks per staged committed-row deletion, and the existing point seeks,
including misses. No seeks on iterator creation, repeated done, or cursor codec
projection. Keep physical query/read/write/WAL observations separate from receipt
debits. For replay reserve three selected-projection allowances of 512 bytes per possible
operation using the greater of dispatch count and gross raw charge divided by 16,384
rounded up. A base deletion may issue a point query and two ordinal-only neighbor
queries. A native loop can issue many operations within one dispatch.
The cold physical envelope remains open.

## Cursor transition and record

Use the existing Map iterator brand and prototype with an explicit successor state
tag. In active state store kind and source owner with u64 inclusive lower bound q,
initially zero. Seek the smallest current live ordinal at or above q. Validate scope,
ordinal and payload as for the existing model. Replacements are visible before
yield, deletes are skipped, and delete/reinsert appends at a fresh ordinal. Clear
retires the old generation and preserves the monotonic next-ordinal fence. An
active iterator, even one that yielded the former last row, sees eligible later
inserts. Only next observing absence latches done and removes the source edge.
A completed iterator remains branded, holds no source or cached result, and never
reopens on reinsertion. Faults and refusals leave q and done unchanged. A storage
fault never produces done. Each next returns a fresh result and each entries yield
allocates a fresh pair. Native return remains absent. Validate existing helper
closure behavior against the underlying native protocol.

Use proposed raw Map contributions of 16,384 for creation, 16,440 for next,
and another 56 for an entries yield. Preserve normal call and opcode work. Use the
fallible native dispatch and synchronous charge/admission before state changes or
result/pair allocation. Advance to yielded ordinal plus one only after successful
admission. Check ordinary properties, aliases and result/pair identity across resume.

Extend the iterator section only in this profile.
Preserve its count, sorted owner order and all existing row bytes.
Encode owner as u32, then kind 16, 17 or 18 as one byte for keys, values or entries,
then the u32 source and u64 q. Use big-endian integers.
The null source u32::MAX with q=0 denotes done.
Carry no result slot, marker from a prior generation, or position hint.
Keep legacy and generic image decoding closed to these tags. Check issuer mode, unique live
iterator owner and the appropriate state and brand, selected bound Map source, and
0 <= q <= current next-ordinal (gaps and equality legal). Allow a held bound from
a past generation. Reject truncated records, duplicate owners, legacy Map-data
records targeting the selected owner, wrong source, invalid kind, over-fence q,
and done records with retained source or result. Validate source after indexed
attachment and before exposing the session. Preserve ordinary properties and stack
references via existing machinery. The active source edge belongs to the iterator,
with no edge to its last yield. Keep indexed GC refusal, with explicit exact graph
qualification deferred.

## Existing seams and conflicts

- VM successor Group already has bounded next, ordinal deletion masks and append
  indexing. Durable Group::new_point_only disables seeks and uses point-only delete
  masks. Group::new also relaxes the point profile's owner count and value gate.
  Split cursor capability from primitive validation, retain one-owner admission and
  verify primitive payloads from row selection as well as writes. Keep point-only
  selection free of range work.
- Machine StorePageSource and resident/SQLite HeapStore already implement inclusive
  reads and strict neighbors. Reuse those methods with the same epoch and scope
  checks. Verify boundary seeks with EXPLAIN and sparse gap diagnostics.
- Native collection dispatch currently refuses indexed iterator creation and legacy
  collection next is infallible and reuses a result. Route successor creation and
  next through fallible dispatch wherever native Map next is used, including
  iteration bytecodes and promise jobs. Preserve legacy retirement/result behavior.
- VM persist projects legacy coll_seq to a compact u32 live index and restore
  constructs legacy generation zero. RestoreSession::finish refuses mutable-map
  data cursors outright, while restore_mutable_maps only accepts point groups.
  Extend the typed row and snapshot roster/image/side-table codec at these seams.
  Convert neither representation, and do not seek while checkpointing a cursor.
- Keep the transaction and delivery APIs. Include cursor rows in the same checked
  checkpoint with Map deltas, frontier, receipt and outbox. Reattach the matching
  cursor mode on resume, abort, prefix replay and reconciled acknowledgement.

## Qualification

1. Run the same native fixture on resident and SQLite stores. Use two independent
   iterators and an alias. Cover before first next, after last yield, after observed
   done, empty clear, replacement, staged deletion over a long gap, delete/reinsert,
   and clear/reinsert. Close/reopen at both sides of mutations and exhaustion.
   Keep legacy clear and cached-result controls. Add standalone codec corruption
   controls and a high ordinal above u32 without enumerating earlier rows.
2. Stage A with an edit, cursor advance and output. B mutates the Map, advances the
   cursor and emits before one-short failure in a later job. Check old durable head
   from an independent reader and reconstructed A state at the trusted boundary.
   Retry only B in the live group and publish A and B together.
   Also publish A alone, reopen and resubmit B from that frontier.
   Compare shape, yields, cursor state, horizon and receipts with funded controls.
   Compare occurrence identity only within a history, in the same published batch. Include active-to-done rollback, abort/close, and
   acknowledgement reconciliation with a retained cursor. Inject an operational seek
   error and ensure absence and exhaustion are distinguishable.
3. Count seek attempts and rows over short and long sparse/retired histories and
   verify reconstruction reservation on both sides of its bound. Verify meters
   with one-short and exact-fuel branches for creation, yield and done, including
   failed admission before cursor/result effects. Match checkpoint/open cursor work
   to the bounded iterator ledger and confirm zero Map seeks for codec projection.

## Independent guest harness

Use the [delivery harness](native-delivery-harness.md) from frontier zero, with no
pending outputs and an empty consumer cursor. Use tag 7.
The initializer sets globalThis.m to new Map([[1,11],[2,22],[3,33]]).
Test each case on a fresh history. Use only strict scripts and synchronous emit.
The harness reopens the same store in a fresh VM and closes SQLite before reopen.
Compare all submitted inputs and receipts between backends.
The test module imports `use super::checks::{Harness, ResultOfInput, Scripts, State};`
and exports `pub fn scripts() -> Scripts` and independent case functions with
signature `pub fn NAME(h: &mut impl Harness)`.
