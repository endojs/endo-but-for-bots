---
id: finalization-native-reachability
kind: behaviour
target: rust
world: open
prefix: FINREACH
depends: [finalization-indexed-discovery, weak-incidence-projection, ephemeron-mark]
---

# Native reachability evidence for finalization discovery

## Contract

Derive a complete typed graph from the logical records visible on one authenticated,
quiescent native writer view.
Freeze the graph, compute its least strong and ephemeron closure, and expose private,
bounded marked-membership and target discovery against that same view.
A development diagnostic may exercise the entire proof on format 68.
Clearing belongs to the logical GC input of a separately admitted successor.
Running finalizers requires a later cleanup call and uses the current eligible indexes.
This unit makes no authoritative edits or guest calls.

## Requirements

- **FINREACH-VIEW-1** — Acquire the exact writer instance at the next input slot with no
  active delivery and a reconciled publication boundary.
  Bind to the lineage, full admitted tuple and layout, committed base, immutable logical
  overlay through every preceding sealed delivery, and proposed input identity and position.
  Authenticate the live adapter instance independently of serialized head and revision bytes.
  Hold the view immutable throughout projection, marking and discovery, or reauthenticate
  the identical pinned view on every continuation.
  An edit, read from a different writer, loss of the pin, replacement workspace, or a
  different input invalidates evidence for this input even if bytes and counters agree.
  The store reader enumerates the merged logical image, using staged writes and deletes and
  omitting shadowed base points. Bind proofs taken from committed readers only if the
  adapter proves they see this exact image.

- **FINREACH-INVENTORY-1** — Provide a private format-68 diagnostic successor on the
  exact quiescent writer view in each native backend. Use a single logical order by
  the format's namespace number (Root, Heap, Code, Execution, Allocation), then by
  unsigned lexicographic key bytes within that namespace. Merge the ordinary record,
  collection, weak membership, weak value, finalization cell and held-value partitions.
  Where the layout packs collection masks, expand their logical points in this same
  order, including logical slots represented by separate spill records. Physical pack
  rows are not themselves logical points. A duplicate visible logical address or a
  record in the wrong physical partition is corruption, including at a merged tie.
  Check the exact partition catalog and applicable encoding before claiming exhaustion.
  The first seek begins at the smallest key. Resume strictly after the last point
  emitted, using an opaque cursor issued by that same bound view.
  Return `Deferred` on short allowance without moving the cursor or claiming absence.
  Meter work on attempts, including bytes needed to establish a candidate's framing and
  width before reading its body. An invalid cursor, stale source or malformed record
  prevents progress and any exhaustion claim.

- **FINREACH-COVERAGE-1** — Admit adapters by exact tuple and layout with a checked role
  inventory derived from the runtime key writers and matching decoders.
  Independently account for all logical Root, Heap, Code, Execution and Allocation
  keys and all other adapter-owned facts that can confer durable guest authority.
  A role states whether the point is a root, an owned record or typed identity, a strong or
  conditional edge, a validation or ordering companion, or recognized edge-free metadata.
  Enumerate every native partition, packed logical entry and spill the selected layout
  admits, once each. Prove complete extents by adapter-owned indexed successors.
  Decode each exact key, value tag, payload variant and reference-bearing field under the
  tuple. Verify brands, endpoints, owned companion sets, and both directions of derived
  relationships as required by the record families, including for unmarked owners.
  Unknown records, unimplemented roles, unresolved references, duplicates and malformed
  data prevent a completeness seal. Transfer validation and positive path diagnostics
  alone confer no completeness. Preserve the meaning and admission of historical tuples.

  The [root and edge registry](../registries/native-reclamation-roots.md) defines the
  base direction rules. A candidate adapter supplies coverage of these concrete families:

  - Roots and authority include named roots, globals and guest registrations, lexical and
    variable bindings, mutable realm intrinsic state, admissions and verified Code,
    registered symbols, template sites, active async roots and any admitted consumer pins
    or execution obligations.
    Classify frontiers, counters, replay state, output and other opaque bytes by their
    defined roles.
  - Object and callable state includes raw headers, environments and scopes, prototypes,
    descriptors and accessors, symbol property keys, closure scope and realm, mapped
    arguments, method homes, bound captures, lexical receiver and new-target, and private
    class and builder state.
    Follow proxy target, handler and revocation state without invoking traps.
  - Data and collection state includes arrays, boxed values, RegExp and string state,
    backing stores and views, strong Map and Set active membership, iterators and
    enumerators.
    Decode identities in keys and order records.
    Validate scalar and binary companions.
    Deleted history supplies no membership edge.
  - Execution and suspended state includes Promise, resolver, reaction, finally, combinator,
    bridge and async-from-sync state, plus generator and async-generator activations,
    frames, requests, captures, code and saved completions.
    An activation's owner relation alone supplies no independent root.
    Interpret all fields of live continuations, including operand and scope slots, pending
    iteration and close state.
  - Weak and finalization state includes WeakMap membership/value pairs and WeakSet
    records checked against owners and endpoint roles.
    A registry retains its realm, callback and the held values of all still-registered
    cells, including eligible cells in a successor.
    Targets and tokens are weak, and token indexes contribute no roots or reverse edges.
    Treat an admitted cleanup job as an execution obligation with its selected values.

- **FINREACH-IDENTITY-1** — Preserve the full typed identity of every graph node and use the
  same mapping for roots, outgoing edges, both ephemeron guards, marked probes and targets.
  Distinguish object and dynamic Symbol identities with identical numeric payloads,
  canonical well-known symbols and manifest intrinsic names, and ByteOut authority and
  operation pairs. Normalize aliases using the runtime codecs. Registered symbols and
  manifest-backed identities have the liveness their root roles specify.
  Retain precise typed namespaces for execution records, compartments, artifacts and
  other supporting graph nodes. Assign a collision-free 32-byte marker node ID, for example
  through a checked, bidirectionally indexed interner on canonical typed keys. A digest
  used as an identity still needs its namespace. Truncation or numeric coercion cannot
  define identity. Interned IDs have no meaning beyond the frozen graph binding.

- **FINREACH-BUILD-1** — Explicitly bound both record operations and logical bytes for
  projection, verification and discovery. Each quantum stages facts and its cursor in
  one compare-and-swap against the active source/workspace binding and preceding cursor.
  Use metered native seeks and point probes. Use bounded continuation for high fanout,
  packed sets, large code or payload validation, and edge expansion. If a canonical
  record is indivisible, document its maximum advancing allowance and charge it before
  fetching or decoding it. Match budgets on successful, deferred and failed attempts.
  Separate the inventory, verification and frozen states. Advancing an inventory cursor
  does not discharge the resulting cross-record obligations. Freeze only when every
  required cursor is exhausted and all obligations verified. Staging and marking have no
  foreground wake or publication dependency. Resume only from the workspace's own
  unchanged binding and cursor. Reconcile an uncertain scratch update before continuing.

- **FINREACH-MARK-1** — Feed verified root and adjacency successors and reverse guard
  incidence to the [ephemeron marker](ephemeron-mark.md) under the exact graph and workspace
  binding. Each active WeakMap entry contributes an owner, key and value triple whenever
  the value names a graph node. A live owner and already marked key are both required.
  WeakSet contributes no mark edge. Grow the live set until the marker reaches completion,
  including strong edges emitted by a registry that became reachable through a WeakMap.
  An unmarked owner cannot activate its ephemerons, and a cycle cannot activate itself.
  Expose negative evidence only after projection and marking complete. A completed marker over a partial
  projection supplies no negative evidence.

- **FINREACH-DISCOVERY-1** — Enumerate candidate target identities from the sealed typed
  inventory under the exact input binding. A negative membership probe is admissible
  only on the matching complete closure and for a candidate named by that inventory.
  For each unmarked candidate, seek its verified by-target range and validate each
  bounded locator against the source. Contribute an active cell only when its owner is
  marked. Keep WeakMap keys, WeakSet members, registry targets and tokens as distinct
  incidence roles, even when one typed identity serves multiple roles.
  Send checked proposals to the [indexed discovery boundary](finalization-indexed-discovery.md)
  for atomic weak invalidation and clearing under the logical GC input.
  A valid absence result needs compatible completeness for strong, weak and
  registration indexes. Host-supplied dead IDs, index hints or work cursors cannot confer
  absence, clearing, guest execution or physical deletion authority.

## Vectors

- Use native profile-68 guest programs to give each role a sole-path live witness and a
  corresponding dead control. Include symbol-keyed properties, closure and held-value
  paths, suspended execution, proxy and private state, strong collections and iterators.
  Enumerate the expected logical image independently through the tuple's writers and
  compare the decoded graph and completed membership against a separate fixed-point
  oracle. Repeat for every admitted successor, including cleared-cell and job state.
- Exercise a registry reached through chained WeakMap values whose held value keeps a
  different target live. Include dead owners, value-to-own-key cycles, WeakSet-only
  references, same-number object and symbol IDs, canonical aliases and target equal to
  token. Compare exact candidate cells on memory and SQLite.
- Stage an earlier sealed delivery that drops a root, adds a held-value path and deletes
  a cell. Repeat against the same base with a different writer, input or workspace.
  Reopen or interrupt projection and marking at their transitions. Exercise unknown
  shapes, missing or duplicate points, orphan companions and incomplete weak relationships.
  Require every incomplete or mismatched case to fail before certifying absence.
- Check zero, one-short and advancing grants, entirely masked ranges, high fanout, and
  large unrelated live state. Validate that each attempt respects both limits and
  performs no guest instructions, writes to the authoritative image or advances the
  input frontier.

## Decisions

Follow the [indexed GC store decision](../decisions/indexed-gc-store.md) for adapter
scope and the [ephemeron workspace decision](../decisions/indexed-ephemeron-mark-workspace.md)
for frozen marking state.

## Open questions

Set the advancing grants per admitted native layout during implementation and measure
the worst-case logical successor and verification quanta.

### Implementation units

1. Extend the borrow-scoped native writer views to yield a metered full logical successor.
   Use the staged finalization projection sources in `src/store/memory/finalization_projection.rs`
   and `src/sqlite/finalization/staged_projection.rs` for binding patterns, and
   `src/sqlite/logical_inventory.rs` for indexed successor and accounting patterns.
   Its older admitted layouts and its committed-only reader remain historical interfaces.
2. Build the profile-68 exact-role coverage inventory and typed graph projection.
   Reuse format-16 classifiers and selectors in `src/heap/inventory/` where their roles
   match, plus the current runtime codecs and the matching transfer validators as
   independent coverage inputs. Add one implementation tranche per record-role family.
   Present unimplemented families as coverage blockers until the full profile qualifies.
3. Integrate `pigiron_ephemeron_mark::mark_step` with the sealed native projection and
   complete the marked-member-to-by-target discovery path on a read-only profile-68
   fixture. Carry the same interface into the successor only after its own role coverage
   passes and its input and clearing contracts are separately admitted.
