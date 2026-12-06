---
id: gc-store-queries
kind: behaviour
prefix: GCQUERY
depends: [store, sqlite, heap-reclamation, strong-mark, ephemeron-mark, weak-incidence-projection, finalization-registry]
---

# Store queries for native garbage collection

## Contract

The [checkpoint store](store.md#requirements) exposes a typed query view of a coherent
logical graph for each tuple claiming this release capability.
The [SQLite adapter](sqlite.md#requirements) and any substitute adapter supply the same
results, bounds, and recovery behavior.
The interface below specifies query semantics, key dimensions, and qualification.
Choose physical keys, encodings, tables, and the implementation of the pluggable
interface with the qualifying adapter and its admitted layout.
Historical tuples keep their existing capabilities and interpretation.

A graph identity includes the lineage, tuple, and authoritative checkpoint.
For an explicit logical GC or cleanup input it also identifies the exact private pre-delivery
overlay.
A maintenance workspace has its own identity and source binding.
The [root and edge inventory](../registries/native-reclamation-roots.md) and
[FinalizationRegistry reference roles](finalization-registry.md) define the facts in the view.
Typed identities distinguish record families and namespaces, including object and symbol
identities, and retain their complete canonical identity fields.

The following declarations describe portable query outcomes, budgets, and result boundaries.
Concrete adapter signatures and continuation encodings remain implementation choices.

```ts
export interface GcQueryAllowance {
  readonly recordOperations: bigint;
  readonly logicalBytes: bigint;
}

export interface GcQueryRequest<View, Scope, Continuation> {
  readonly view: View;
  readonly scope: Scope;
  readonly after: Continuation | null;
  readonly resultLimit: bigint;
  readonly allowance: GcQueryAllowance;
}

export type GcQueryResult<Row, Continuation> =
  | {
      readonly status: 'ready';
      readonly rows: readonly Row[];
      readonly resume: Continuation | null;
      readonly work: GcQueryAllowance;
    }
  | {
      readonly status: 'deferred' | 'stale' | 'unsupported' | 'corrupt' | 'contention' | 'storage-error';
      readonly work: GcQueryAllowance;
    };
```

The typed scope identifies one access path below and its complete leading key dimensions.
An owner-scoped eligibility query also carries the job's admission eligibility boundary.
A null input continuation starts at the first key in scope.
A ready page with a null continuation certifies exhaustion.
An exact probe uses this model with at most one row and a null continuation.

## Requirements

- **GCQUERY-ACCESS-1** — Supply the following access paths as point probes or ordered
  successors in a fixed scope.
  A page is equivalent to repeated successors and has explicit result and work limits.
  Each row has a canonical key with a unique final tie-break where needed.
  Order is deterministic and independent of insertion order and physical location.
  An adapter may derive a row from directly addressable records or use equivalent bounded
  access paths with the same completeness and ordering.

  | Query | Scope and ordering | Result |
  | --- | --- | --- |
  | Root inventory | Graph and canonical root role/key | Typed strong root witnesses |
  | Outgoing strong edges | Typed source, then canonical successor identity | Typed strong successors, including owned companions required by the live graph |
  | WeakMap incidences | Typed guard, then canonical ephemeron identity | Complete owner/key/value identity tuple for each incident row |
  | Weak reverse incidences for removal | Typed endpoint and relevant incidence role, then canonical incidence identity | Weak collection and registry references affected by removing an endpoint |
  | Registry cells by owner | Registry identity, then registration identity | Cell headers, including eligible cells, and addresses of required companions |
  | Registry cells by target | Active target identity, then owner and registration identity | Active cells incident to that target |
  | Registry cells by token | Owner and present token identity, then registration identity | Still-registered cells matching unregister, including cells with cleared targets |
  | Pending eligible cells | Vat-wide or selected registry scope, then clearing-input order and vat-wide registration identity | Next still-registered eligible cell within the eligibility boundary admitted for the cleanup job |
  | Reclamation candidates | Inventory namespace and canonical inventory key | Bounded physical identity data for the logical record or owned family under consideration |
  | Candidate and companion validation | Exact typed key | Current identity, role, and removal or validation metadata |

  The vat-wide eligible seek selects the next registry. The owner-scoped seek selects
  successive cells of that registry in the same order as FINALIZE-ORDER-1.
  A WeakMap row must be discoverable from either its owner or its key.
  When the two guards coincide, its successor listing under that guard contains the row once.
  WeakSet memberships have only the weak incidence needed for membership and removal.
  Workspace tests of marked membership and selection of pending work use bounded indexed
  point or successor paths as in [strong mark](strong-mark.md) and
  [ephemeron mark](ephemeron-mark.md).

- **GCQUERY-ROLES-1** — Roots and strong successors preserve the inventory's typed
  Strong roles, including live registries' callbacks, realm references, and held values.
  WeakMap owner and key jointly guard its conditional value edge.
  Registry targets and unregister tokens are Weak, including when they designate the
  same identity. Eligibility, incidence indexes, and reverse indexes confer no liveness.
  A registered cell remains a distinct identity after target clearing.
  For collection or cell removal, resolve the required companions and incident rows through
  bounded operations and validate all required roles before relying on absence or deleting.
  At logical GC a target can become empty while its cell and held value remain registered.
  Maintenance cannot perform that transition. Preserve the separate storage obligations
  of [RECLAIM-RETAIN-1](heap-reclamation.md#requirements), including weak memberships
  accessible from a still-eligible callback. An incident-row lookup supplies no
  permission to edit the row.
  Use the complete reachability proof and current revision checks required by
  [heap reclamation](heap-reclamation.md) before deleting any candidate.
  Large removal families advance in bounded quanta compatible with atomic publication.
  At each exposed state, the graph and its authoritative index view describe the same
  retained state.

- **GCQUERY-BOUND-1** — Exact probes, empty ranges, and single successors visit a bounded
  number of logical keys or records per query plus native index work proportional to tree
  depth or an equivalent indexed traversal.
  With fixed-size keys, selected records, and results, irrelevant records, other owners'
  cells, earlier pages, and unrelated payload sizes do not increase logical key visits or
  bytes decoded.
  Pages add work proportional to visited keys and returned records within their allowance.
  One full trace, projection construction, or candidate inventory pass may cover the
  relevant records and edges of the entire graph through resumable charged quanta.
  Each lookup during those passes still observes the point or successor bound.
  Apply that bound to the logical overlay even when staged deletions mask a long contiguous
  committed key range. Maintain the skip or visibility information as edits are staged,
  or provide equivalent bounded seeks. A cursor cannot be advanced by probing each
  masked key or by forcing publication of the staged group.
  Publish explicit advancing allowances in record operations and logical bytes for
  maintenance queries and their compatible workspace and removal steps.
  Charge logical key and record visits, probes, validation, private overlay work,
  attempted writes and deletes, and bytes processed, including cache hits and retries.
  Admit or defer before exceeding either allowance. Report charged work on failure.
  Keep native keys or pages visited and execution work separately observable.
  Permit identity, incidence, eligibility, and candidate queries to read small typed
  headers or index entries independently of held values, collection values, object
  bodies, and code payloads.
  Fetch selected payloads by point reads or bounded chunks under the applicable byte
  allowance, with the requisite validation at the consuming boundary.

- **GCQUERY-CONTINUE-1** — Resume strictly after the last emitted key, using a binding
  that identifies the graph, its encoding/order version, the query and scope, and any
  workspace on which it depends.
  Committed maintenance uses the exclusive workspace and coherent source boundary.
  Logical GC discovers from the exact coherent pre-delivery view, including earlier sealed
  deliveries and their index edits and tombstones.
  It completes discovery and atomically stages clearing and eligibility in its own delivery.
  Cleanup starts separately and selects from the eligible index in its current staged view.
  It performs no fresh discovery.
  After each callback, select the next still-registered eligible cell from the current
  staged state, including any unregister edits, within the job's admission eligibility
  boundary. Resume after the prior selection's order key by a fresh seek in that view
  or use an equivalent continuation explicitly rebound to that view.
  Install a cursor atomically with a phase edit when the cursor certifies that edit.
  Account for private overlay work within the same bounds.
  Each delivery rollback restores its graph, indexes, and private continuations together
  and leaves the authoritative head unchanged.
  An incompatible continuation is stale or invalid and gives no basis to infer absence.
  Distinguish exhaustion of the correct range from deferral, staleness, unsupported
  layouts, corruption, contention, and I/O errors.

- **GCQUERY-AUTHORITY-1** — Maintain complete authoritative indexes atomically with
  their source facts, the applicable head and any private-delivery savepoint.
  Ordinary edits update only affected index records and paths under the existing
  point-work bounds. An explicit preparation path may build a projection in charged
  quanta when an admitted layout permits it.
  An authoritative derived projection requires a certified complete view of the exact
  source binding, with validation and progress persisted together as applicable.
  An unsealed, stale, or incomplete projection, or an advisory hint, cannot certify
  absence, closure, eligibility, or safe removal.
  Advisory hints may prioritize work with independent authoritative validation.
  Cursor and mark updates that certify progress are atomic with their recorded effects.
  Reopening may resume compatible work, discard private scratch, or report stale,
  preserving the same authority rules.
  After an uncertain commit, reconcile through the store's authoritative head and
  publication identity before replaying any logical GC or cleanup input in that publication
  or releasing its staged output.
  The ordinary wake and unrelated point-operation paths do not start a collection,
  project a graph, rebuild indexes, validate the inventory, or deliver cleanup.

  Reuse across publications requires a complete, ordered account of intervening changes
  or an equivalent proof against the new source. A pinned old snapshot alone proves
  nothing about a new head. Cover insertions, replacements and removals of roots, pins,
  admissions, allocations, strong edges, weak guards and values, cells, eligibility,
  companions and indexes. Changes include identities present only in keys.
  Evidence advances atomically with the changes it certifies, including group rollback,
  GC, unregister, consumption and maintenance publication.
  A gap or uncertain transition prevents reuse until reconciled or rebuilt.
  Recheck transitive consequences in both directions. An added edge can rescue a
  previously unmarked component. Removing its only path must allow an entire cycle to die.
  Reevaluate conditional edges when either guard changes.
  A stale mark cannot establish current membership or current absence.

- **GCQUERY-REUSE-1** — Distinguish a bounded full pass from incremental reuse.
  Both must report total work, including discarded work, across changing checkpoints.
  An adapter claiming incremental reuse must also qualify the
  [repeated-pass and interleaved-edit probes](../registries/native-reclamation-checks.md#incremental-work-across-publications).
  After initial indexing, for the fixed local changes in those probes, bound aggregate
  logical visits and bytes by the affected records, edges, incidences, required proof
  changes and outputs, independently of unrelated live state or prior churn.
  Declare the bound before running the probes. Derive affected work independently
  from the fixture's changes and their transitive consequences.
  Include foreground tracking, revalidation, marking, sweeping, publication and scratch
  retirement. Report native index depth separately.
  One small edit may legitimately affect a large transitive closure.
  A charged full rescan on every edit satisfies neither the reuse bound nor its
  progress test. General completion under arbitrary continuing writes is outside
  the [stable-window guarantee](../decisions/native-reclamation-boundary.md).

### SQLite qualification

- **GCQUERY-SQLITE-1** — For each access path, qualify actual production statements
  against the admitted adapter layout with the graph or an equivalent pinned version
  scope, typed query scope, and strict order bound on the leading indexed dimensions.
  For example, a strong successor seek uses the source then successor key, weak
  incidence uses the guard then ephemeron key, unregister uses owner and token then
  registration identity, and eligible selection uses its selection scope then delivery
  order. Supply the reverse target and inventory paths with equivalent indexed seeks.
  Pinned tables, versioned indexes, or equivalent layouts qualify when they preserve
  those bounds. Variable count metadata, filtering, sorting, joins, and overlay merges
  must fit the stated work bound even at the end of a range or on a miss.
  Verify that identity queries exclude unrelated payload columns from transfer and decode.

  Seed cold stores at small and substantially larger scales, including a million
  unrelated records in the release scale vector.
  Use new processes with empty application caches and comparable selected rows and
  query sequences. Include open, binding verification, probe, page, and any associated
  publication in the respective measurements. Report the query plan and native
  full-scan steps, VM steps, sort operations, automatic-index activity, loop visits,
  and index key or page accesses through statement counters, scan status, or equivalent
  instrumentation. Report logical records and key and payload bytes separately.
  Bound indexed traversal by depth plus returned or explicitly charged records.
  Require no scan through unrelated rows, temporary ordering of an unbounded range,
  automatic construction of the qualifying index, or growth in unrelated payload reads.
  Include a deliberately unindexed or misordered equivalent query as a negative control.
  It must return the same answer and fail the indexed-work bound, demonstrating that
  the measurement distinguishes a seek from a scan or sort.
  An isolated weak incidence prefix seek provides evidence for that access path only.
  Full backend GC qualification requires every access path and the overlay, recovery,
  and authority vectors for the same admitted layout.

## Vectors

- **GCQUERY-ACCESS-1 / GCQUERY-ROLES-1** — Exercise hits, empty ranges, terminal
  successors, first and resumed pages, and duplicate identities with distinct typed
  roles. Include coincident WeakMap guards, a chained ephemeron, duplicate registration
  tuples, target equal to token, a cleared target with a still-valid unregister token,
  and a dead owner with an eligible cell. Verify complete tracing and removal against
  an independent graph oracle.
- **GCQUERY-BOUND-1** — Hold selected fanout, result sizes, and payload bytes constant
  while increasing unrelated strong edges, weak incidences, cells, and inventory.
  Include a large hot family with a cursor late in its order, a miss between populated
  prefixes, and large unrelated payloads.
  Stage deletions masking increasingly long contiguous ranges of committed keys.
  From the same cut in the order, measure a successor hit beyond the masked range
  and a miss at exhaustion. Verify bounded seek work and query visibility before commit,
  with no row-by-row tombstone skipping or forced publication.
  Report per-query work and full-pass totals separately.
- **GCQUERY-AUTHORITY-1 / GCQUERY-BOUND-1** — Between mark slices, publish a new
  object through an already visited parent, then advance several checkpoints with small
  unrelated edits. The new object survives. Compare against the same heap at
  a stable head and report repeated reads, write-side index work and foreground
  publication cost, including the case where the adapter chooses to restart marking.
- **GCQUERY-REUSE-1** — Remove the sole root of a fixed cycle beside a large unchanged
  Map. Interleave unrelated scalar updates with funded slices. Require the cycle to
  disappear within the declared bound for the reuse claim. In a separate run,
  move the sole path to an already visited parent in the same guest delivery
  that drops the original root and require survival. Reject a full replay of the
  unchanged Map and a restart at every revision as controls.
- **GCQUERY-CONTINUE-1 / GCQUERY-AUTHORITY-1** — Pin, page, interrupt, reopen, and
  resume. Change the head, query scope, and overlay independently and test stale
  cursors. Seal an earlier delivery that drops the last strong reference to one registry
  and changes the held-value reachability path for another registration.
  Submit logical GC, then check that the dead owner contributes no eligible cell and the updated
  held edge determines its target's liveness.
  Seal logical GC before submitting cleanup as its own input.
  Start with two eligible cells of one live owner and unregister the second in the first callback.
  Observe the deletion in the next seek while retaining the admission boundary.
  Roll back cleanup and verify that the earlier sealed clearing and eligibility survive while the
  authoritative head remains unchanged through a committed reader.
  Interrupt index maintenance and publication, including loss
  of acknowledgement. Require a complete old or new view and stable output identities.
  Leave scratch pending during an ordinary cold point wake and verify wake's usual
  query and payload budgets.

## Decisions

The [indexed GC store decision](../decisions/indexed-gc-store.md) establishes the
backend contract and its qualification boundary.

The [native GC query measurements](../registries/gc-query-qualification.md) record the
implemented access paths, their controls, and outstanding qualification.

- [Store authority](../decisions/store-authority.md)
- [Indexed strong mark workspace](../decisions/indexed-strong-mark-workspace.md)
- [Indexed ephemeron mark workspace](../decisions/indexed-ephemeron-mark-workspace.md)
- [Weak incidence workspace](../decisions/weak-incidence-workspace.md)
- [Finalization delivery](../decisions/finalization-delivery.md)
- [Incremental reuse across publications](../decisions/incremental-gc-reuse.md)

## Open questions

- [Incremental reuse across publications](../decisions/incremental-gc-reuse.md)
  records which qualification level the first release should require.
- Which physical layout and index maintenance strategy qualify every access path for the
  first GC-enabled release tuple, including the private overlay and cold SQLite vectors?
