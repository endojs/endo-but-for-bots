---
id: reclamation-gc-accounting
kind: decision
status: open
affects: [RECLAIM-FUEL-1, RECLAIM-COMPAT-1, FINALIZE-BOUNDS-1]
---

# Which logical work pays for collection after reclamation?

## Decision

No combined GC and sweep profile is admitted.
The [profile 69 schedule](../nodes/finalization-native69-cleanup.md#requirements)
charges even for traversal of a dead inventory record.
Applying it to the remaining rows after optional maintenance could make a one-credit-short
input succeed. That would violate [replay invariance](../nodes/heap-reclamation.md#requirements).
Keep its historical interpretation and require an exact schedule before admitting
a combined successor. The [fuel model](fuel-model.md) requires a new profile for
changed charges.

## Alternatives

- Charge for deterministic changes accumulated since the last successful logical GC,
  plus the logical graph work and weak transitions the input requires.
  Two histories producing the same live graph can pay different amounts once if one
  built and discarded a large buffer. Failed inputs must preserve the outstanding
  accounting state. A second unchanged GC must not keep billing the discarded buffer.
- Charge for maintaining evidence as allocations and edits occur, then charge logical
  GC for the remaining deterministic work. The same discarded buffer costs more during
  the deliveries that create or mutate it. The next GC need not pay for that churn.
  This changes ordinary delivery budgets and needs bounded foreground updates.

For either approach, define exact debit order and units, allocation and quota state,
rollback, grouped inputs, recovery and any admitted transfer of outstanding obligations.
Use canonical logical identities independently of temporary numbering and index layout.
Do not leave an unmetered scan over historical garbage when physical maintenance is off.
Compare identical histories with and without sweeping at exact and one-short budgets.
Also compare different allocation histories ending with the same live graph and two
successive logical GCs to distinguish when the work is charged.
