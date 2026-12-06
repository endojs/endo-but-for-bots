---
id: native-durable-map
kind: behaviour
target: rust
prefix: IH-MAP
depends: [native-selective-wake, native-publication, native-delivery-accounting]
---

# Edit and retain an indexed native Map

## Contract

Ordinary Map calls retain their JavaScript surface.
Point lookup and owner-scoped insertion order read the current transactional view.
Keep the existing interpreter and exact collector.
The successor store format and admitting meter profile identify all changed behavior.
The supported surface includes native Map construction (dense and general iterables,
custom adder and subclass routes), size, get, has, set, delete, clear, keys, values,
entries, the default iterator, forEach, getOrInsert, getOrInsertComputed and groupBy.
The last three retain their current extension behavior; shared Set and weak collection
methods retain their existing behavior. Retain real Map, iterator and alias identity in
all paths and in the same profiled memory oracle.

## Requirements

- **IH-MAP-KEY-1** — Maintain SameValueZero semantics for all admitted keys.
  Canonicalize NaN and signed zero, preserve primitive type distinctions, compare strings
  by content and BigInts by mathematical value, and compare objects and symbols by
  identity. Preserve aliases across resume, including equal-description distinct symbols.
  Resolve hash collisions by key equality if using hashes. Point operations require
  neither guest conversions nor dereferencing an identity key's properties.
  Distinguish absence from a present undefined value. An unregistered identity misses
  through the native point path without reading unrelated bodies.
- **IH-MAP-EDIT-1** — Replace, insert, delete and clear with immediately visible size,
  presence and values, including changes from earlier staged deliveries.
  Replacement preserves the original ordinal. Delete followed by reinsert appends.
  Publish a single-key edit with bounded deltas and metadata, preserving unrelated
  identities and bodies. A pending deletion masks the base entry. Clear is logically
  immediate, has explicit deterministic logical cost and uses bounded foreground
  records. Any deferred removal of retired rows preserves live cursor visibility,
  tracing, replay and guest receipts. Retention and physical work are accounted for
  independently. Freeze per-operation row and byte limits at both scales, including
  repeated clear and prefix replay. Charge logical operations and admitted operand sizes
  with checked arithmetic and deterministic pre-effect refusal. Equal accepted logical
  histories produce equal debits and receipts across memory/SQLite, cold/warm, physical
  gaps and retained inventory, including optional deletion. Replay and cleanup work
  follow existing host allowances and are accounted separately.
- **IH-MAP-ITER-1** — Keys, values, entries and forEach observe current insertion
  order through updates, deletion, clear and reinsertion. An active cursor can
  observe inserts after clear or after yielding the old last entry. A cursor that has
  observed exhaustion remains done. Persist iterator identity, aliases, source and
  kind while active, cursor position, ordinary properties and completion state.
  Return a fresh standard iterator result for each next, including completed next,
  and a fresh entry pair for each entries yield. Keep prototype, brand and protocol
  behavior, including absent return on native Map iterators. A retained result or
  pair is an ordinary guest reference with its own edges.
  Stop retaining the source through the iterator after exhaustion or effective
  disposal. A cursor does not keep a previously yielded key or value alive solely
  through its position. Each step uses one bounded successor path even across a long
  gap or retired range. Keys iteration need not load any value body. forEach computes
  its successor after each callback, with independent cursors for nested traversals.
  Preserve callback arguments and receiver, synchronous throws and normal completion.
- **IH-MAP-PUBLISH-1** — Publish rows, wrapper and order metadata, derived index epoch,
  heap and execution state, M3's ordered logical input digest including accepted
  receipt values, consumer frontier and ordered output together
  through the checked epoch and commit token. Keep M3's receipt retention policy.
  Clear dirty state only after commit.
  Apply the approved delivery rollback and reconciliation rules. Prove atomic
  old-or-new visibility, successful-prefix recovery on short fuel and durable
  lost-ack recovery. Read-only publication keeps Map rows clean.
- **IH-MAP-TRACE-1** — A live owner retains all current keys and values, including
  aliases and cycles. Global harden freezes the ordinary property/prototype graph,
  and Object.freeze freezes ordinary wrapper properties. Both preserve entry mutability
  unless already petrified. Petrify freezes the wrapper and persists the existing
  internal read-only flag. Reads of a petrified Map remain available after restart.
  Guard mutators and upsert before callbacks or storage deltas with the retained
  rejection behavior. Entry payloads participate in reachability independently of
  wrapper integrity and are not traversed for these integrity operations. An unfinished
  iterator or ordinary guest root can retain its referent.
  At the supported clean-checkpoint boundary, exact collection follows visible entries
  of marked owners and ignores deleted or retired edges, even when a slot is reused.
  A checkpoint containing formerly staged changes is covered; collection of an
  unpublished delivery group is deferred.
  Compare against an independent semantic oracle and the exact resident path.
  Tracing may scale with retained entries when explicitly collecting. Count retained
  edge work separately from body faults and preserve prior weak outcomes. A clean
  checkpoint does not retrace the retained entries. General incidence indexes, cleanup
  delivery and physical reclamation remain separate milestones.
- **IH-MAP-FORMAT-1** — Explicitly identify store schema, physical layout, artifact,
  meter, capacity and assigned compatibility scope before admitting a store.
  Keep ordinary IRON schema 38 and M3T1 schema 38 readable through their respective
  historical routes. The experimental offline conversion admits only validated ordinary
  IRON v38 with no Map-iterator records until a narrower ambiguity predicate is proved.
  M3T1 histories remain on their legacy route, preserving publication state there.
  The successor and legacy readers refuse each other's unsupported discriminators.
  On existing databases check compatibility and required derived-generation markers
  before persistent DDL, restamping or repair. Refuse detectable mixed generations
  and missing indexes or edges needed for interpretation without modifying the source.
  Supported SQLite recovery is measured separately on admitted copies.
  Validate selected records and fail closed on touched damage, with complete consistency
  validation at offline admission or conversion rather than a wake scan. Bounded
  admission trusts committed data outside its touched records; selected reads and
  offline validation catch damage within their respective scopes. Preserve admitted
  portable image round trips or refuse unsupported images by version before mutation.
  Validate an eligible conversion fixture on a disposable copy and retain the source
  for rollback before activation. Incompatible or ambiguous legacy histories retain
  their historical path. After activation require a qualified reverse conversion
  or recovery from the retained source with authorized replay before downgrade.
  Pin conversion time and space, limits and retention in the receipt.

## Vectors

See the [vector packet](../registries/native-map-vectors.md).

## Decisions

The [format and cursor decision](../decisions/native-map-format.md) covers the successor
profile, legacy compatibility and the remaining review topics.

## Open questions

Which candidate index and logical debit rules meet both edit and live-iteration bounds?
Verify the limits, rollback boundaries and conversion domain before profile assignment.
