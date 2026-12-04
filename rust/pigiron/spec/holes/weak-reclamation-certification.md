---
id: weak-reclamation-certification
kind: hole
about: [HEAP-ROOTS-1, WEAK-LIVE-1, WEAK-COLLECT-1, RECLAIM-LIVE-1, RECLAIM-BOUNDS-1, RECLAIM-DURABLE-1, RECLAIM-COMPAT-1]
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

The native SQLite development adapter can now pin the exact layout-4 source
for the [incidence projection](../nodes/weak-incidence-projection.md).
The [source-pin tests](../../tests/weak_incidence_sqlite_pin.rs) cover metered
setup, a concurrent publication during setup, reuse of a previous revision label,
and release of the pin.
Index construction, scratch recovery and publication of deletions remain open.
