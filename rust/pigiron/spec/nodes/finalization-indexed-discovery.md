---
id: finalization-indexed-discovery
kind: behaviour
target: rust
world: open
prefix: FINDISC
depends: [finalization-native68-cells, ephemeron-mark, weak-incidence-projection]
---

# Indexed discovery at collection and selection at cleanup

## Contract

This unit specifies the discovery and selection indexes needed by a successor to the
[native active-cell trial](finalization-native68-cells.md).
Format 68 retains its active-cell representation, identities and synchronous operations.
A successor needs its own admitted tuple and an explicit conversion boundary to accept any
existing format-68 cell state.
The source-binding and seek rules apply to both native memory and SQLite under the
[GC storage query contract](gc-store-queries.md).
The successor inherits the ordering and guest effects in
[Persistent FinalizationRegistry](finalization-registry.md).

## Requirements

- **FINDISC-SOURCE-1** — Bind each proof and every cursor to the authenticated lineage,
  admitted tuple, exact authoritative checkpoint instance, and immutable logical view
  immediately before the corresponding GC or cleanup input.
  The view includes all earlier sealed deliveries in the current group, including their
  writes, deletes, root changes, frontier and index edits.
  Bind also the proposed input identity and position, index encoding and ordering, and
  the workspace identity when applicable.
  Equal caller-supplied revision names, head bytes, or delivery counts cannot establish
  equality of source instances.
  A committed-only proof may be used only if it also certifies the exact pre-delivery view.
  Logical GC requires compatible completeness proofs for the root inventory, strong edges,
  WeakMap and WeakSet relationships, and registry cells and their indexes, as well as the
  completed strong and ephemeron closure answering marked membership on that same view.
  A sealed registry index alone certifies its own facts and ordering.
  A separate cleanup call requires complete current eligibility indexes and their
  authoritative companion records. It performs no new closure or discovery.
  Deferral of a private work step confers no authority. Drive the GC call through
  all steps or fail it without advancing the input frontier.
  Loss or mismatch of the authenticated view invalidates continuation and absence claims.

- **FINDISC-INDEX-1** — Provide the following logical ranges with deterministic unsigned
  ordering on numeric fields and a unique final key.
  All identities preserve canonical typed namespaces and complete identity fields.
  Cell ordinals are vat-wide and remain attached to their cells through clearing.

  | Scope | Leading key and successor order | Contents |
  | --- | --- | --- |
  | Active cells by target | Typed target, owner, registration ordinal | One bounded locator per active registration |
  | Eligible cells across the vat | Clearing-input order, registration ordinal | One locator per admissible eligible registration, carrying its owner |
  | Eligible cells for one owner | Owner, clearing-input order, registration ordinal | The same admissible eligible registrations for the selected owner |

  The eligibility views include only still-registered cells on owners marked live by the
  most recent successful logical GC, within its inclusive order boundary.
  Later unregistration and consumption remove entries immediately.
  A later GC drops eligibility for newly dead owners. Until then, preserve the
  records required to honor outstanding eligibility, including across physical sweep.
  Establish that membership during bounded discovery or preparation so selection never walks
  past an unrelated dead-owner range.
  Previously eligible cells preserve their original clearing-input order.
  Cell headers, index keys and locators contain the metadata needed to match and verify
  the exact cell, independently of the held payload.
  Each advance in a scope reads at most one bounded candidate and its bounded validation
  metadata. Pages have explicit result, record-operation and logical-byte allowances,
  with work charged on attempts and reported even when the query fails or defers.
  A first, resumed, or terminal seek uses that scope and a strict continuation bound
  within the visible view.
  Physical adapters may use different layouts. An indexed seek plus bounded point checks
  must remain independent of unrelated records and staged tombstones, including large
  contiguous masked ranges.
  Separate WeakMap, WeakSet, target and token roles even when one identity occupies several
  roles. A registration with the same target and token has one by-target incidence.

- **FINDISC-PROJECTION-1** — Supply either transactionally maintained indexes whose
  completeness is part of the source contract, or a derived index certified against the
  frozen source.
  A derived index may exhaustively traverse the relevant source families once in bounded,
  charged successors.
  Establish both directions of each required relationship: every source cell has exactly its
  required entries, and every entry identifies the corresponding source facts.
  Verify key widths, issuer and owner brand, cell and endpoint roles, companion presence,
  registration identity and clearing order as applicable to the admitted representation.
  Validate required payload framing and graph references within their separate allowances.
  Selection indexes do not carry held bytes or confer reachability.
  Reject duplicate ordinals, orphans, wrong-role entries and malformed reached records before
  sealing. An advisory or incomplete index cannot certify a miss.
  Each build transition atomically installs its entries and the cursor boundary they certify.
  Seal only after exhausting the required ranges and completing checks against the exact
  source. Resume with the same authenticated view and workspace, or discard stale work.
  Use the progress and uncertain-commit discipline of the
  [weak-incidence projection](weak-incidence-projection.md).

- **FINDISC-CLEAR-1** — After closure, drive discovery from an authoritative bounded
  sequence of candidate identities, such as the complete typed inventory.
  Probe marked membership and seek each relevant unmarked target's exact incidence range.
  There is no search through registry cells belonging to other targets.
  Advance through high fanout in separately charged quanta.
  For each reached active cell, verify its source locator and marked owner, then prepare
  the target clearing and eligibility entry only when the owner is live.
  A dead owner contributes no eligible work.
  Coordinate all weak invalidations required for the same target with the WeakMap and WeakSet
  paths under FINALIZE-DISCOVERY-1. The by-target proof does not confer physical deletion
  authority. If the inherited token state changes, update that role's companion separately.
  Install the prepared logical changes atomically on successful GC completion.
  A later cleanup delivery may use them before or after group publication.
  Recheck the binding before making the prepared changes visible.
  Record each new eligible cell's clearing order by the logical input sequence, independent
  of the order in which candidate identities were found.

- **FINDISC-SELECT-1** — The first vat-wide successor chooses the registry. Select that
  owner's eligible cells in order within the boundary admitted for the job, using the
  current delivery overlay for every successor.
  Consumption, unregistration and their index edits remove a cell from both eligibility
  scopes atomically. Rebind each later seek to the current overlay and resume strictly
  after the previous selection key, even if that key was deleted.
  Fetch a held payload only through the selected cell's bounded companion read.
  A registration created by a callback cannot enter this job's eligible view.
  Roll back the current delivery's changes and cursors together, preserving earlier sealed
  deliveries. Group abort leaves the previous committed checkpoint authoritative.
  Reconcile an uncertain publication through its exact attempt marker before replay or
  output release. Reopening or resuming projection alone creates no eligibility.

## Vectors

- **Source binding.** Publish a base checkpoint and stage an earlier delivery that drops a
  registry root, adds a strong held-value path to another target, and removes an active cell.
  A projection of the base alone fails admission. Discovery using the exact overlay ignores
  the dead owner, preserves the newly reachable target and excludes the removed cell.
  Repeat with a reused revision name, a replaced workspace, a changed input or lost source
  pin. A mismatched proof or cursor never certifies exhaustion.
- **Projection completeness.** Exercise duplicate registration tuples, a target equal to its
  token, typed endpoints with equal numeric IDs, and a registry reachable only through a
  WeakMap value. Compare with a separate fixed-point and selection oracle. Inject a missing,
  duplicate, orphaned, oversized, or wrong-role entry into each index or source family in
  isolation. Corruption prevents sealing. Interrupt between entry and cursor writes, then
  reopen and verify that each installed incidence appears exactly once.
- **Ordered edits.** Clear cells in discovery order different from their registration order,
  across two owners with one earlier eligible cell. Seal GC without choosing a registry.
  In a separate cleanup call, after choosing the first registry,
  remove its second eligible cell and register a new cell during the first callback.
  The next seek reflects the removal, respects the original admission boundary and stays
  within the chosen owner. Exhaust fuel or interrupt publication at the relevant boundaries.
  Verify rollback, reconciliation and replay against the authoritative marker and a separate
  committed reader.
- **Indexed work.** Hold selected fanout and payload sizes constant at 1,024 and one million
  unrelated rows. Measure first, resumed, late and empty ranges, including long staged masked
  intervals, many dead owners and unrelated large held values. Record logical visits and
  native index depth, pages and statement work, plus projection and write-side maintenance
  costs separately. Require bounded seeks without unrelated held payload transfers or
  overflow page acquisitions, and no sorting or scans of unrelated ranges.
  A deliberately misordered index is the negative control.
  Probe insufficient allowances and verify that no progress or false miss is recorded at
  the failed boundary.
- **Historical checkpoints.** Run the private diagnostic projection on an authorized
  format-68 view. Verify the complete head, cell bytes and output before and after the
  trial. Cross its seal with a successor input and confirm rejection before selection or
  edits, even when the logical active cells agree.

## Decisions

Follow the [indexed GC store decision](../decisions/indexed-gc-store.md) for query scope
and the [finalization delivery decision](../decisions/finalization-delivery.md) for the
consumer input boundary.

The [native successor](finalization-native69-cleanup.md) defines the physical
layout, cleared-cell encoding and two ordered consumer inputs.
Publish the eligibility rows and their history with the guest heap.
The VM keeps a running cleanup job private to its delivery and discards the
continuation on failure.
Recovery starts at the committed input frontier.

### Native discovery allowances

Use the [post-mark grants](../registries/native-ephemeron-workspace.md#internal-grants-after-marking)
for one name, reverse locator, prior eligibility record or ordered edit at a time.
The maximum advancing grant depends on the widest inventoried key and verified name.
Increasing fanout increases the number of steps while preserving that bound.

### Native qualification

Exercise post-mark discovery, the prior eligibility walk and ordered edit
validation with bounded internal record and byte grants.
Compare the proposed changes and fuel at every debit boundary across a single
advancing quantum and larger grants.
Include a high-fanout target, a marked target with a dead owner or token, and
a group with earlier sealed inputs.
A deferred step must preserve its position and unspent fuel.
A failed call discards scratch and conveys no authority to publish a partial edit.
See the [native workspace registry](../registries/native-ephemeron-workspace.md)
for the source, rollback and publication checks.

## Open questions

How much physical page and statement work do these logical grants permit at high
fanout and maximum frame width on each supported SQLite layout?
