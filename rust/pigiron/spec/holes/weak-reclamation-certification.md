---
id: weak-reclamation-certification
kind: hole
about: [HEAP-ROOTS-1, WEAK-LIVE-1, WEAK-COLLECT-1, RECLAIM-LIVE-1, RECLAIM-RETAIN-1, RECLAIM-BOUNDS-1, RECLAIM-PROGRESS-1, RECLAIM-DURABLE-1, RECLAIM-FUEL-1, RECLAIM-COMPAT-1, GCQUERY-REUSE-1]
found-by: spec-author
class: clarification
status: open
---

# Positive marks do not permit deletion from a weak-capable checkpoint

The existing strong-only mark unit and the first native candidate's bounded
inventory establish parts of a proof. The weak-admitting successor still
needs complete role coverage, conditional reachability and a bounded visible
publication strategy for cross-linked dead components.

## Resolution

Extend the typed classifier, including weak point ownership and both directions
of companion validation. Qualify least-fixed-point traversal with resumable
indexed fanout, complete graph and source binding, budgeted proof and sweep,
and atomic logically valid publication. Include dead components with weak and
strong cross-references for which single-record deletion violates transfer
validation. Until then preserve the existing unsupported maintenance outcome
for unqualified tuples and continue point execution independently.

For profiles admitting logical GC, deletion requires the
[pending callback fixture](../registries/native-reclamation-checks.md#pending-callback-and-weak-identity)
and [maintenance-independent accounting](../decisions/reclamation-gc-accounting.md).
Recover a coherent committed head after every interrupted installation step.
For a claim of [incremental reuse](../decisions/incremental-gc-reuse.md), also
qualify the repeated-pass and changing-head controls on the same layout.

The native SQLite development adapter can pin the exact layout-4 source
for the [incidence projection](../nodes/weak-incidence-projection.md).
The [source-pin tests](../../tests/weak_incidence_sqlite_pin.rs) cover metered
setup, a concurrent publication during setup, reuse of a previous revision label,
and release of the pin.
Isolated [index measurements](../registries/gc-query-qualification.md) do not
certify a complete deletion plan. End-to-end recovery and bounded publication
of removals remain open.
