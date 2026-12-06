---
id: reclamation-gc-accounting
kind: decision
status: decided
affects: [RECLAIM-FUEL-1, RECLAIM-COMPAT-1, FINALIZE-BOUNDS-1]
---

# Charge for tracking changes when they occur

## Decision

In the first combined profile, charge the input that allocates or edits a record
for the deterministic work of tracking that change.
Charge logical GC for the remaining deterministic work, including required
reachability and weak transitions.
Never bill the same tracking work again at GC.
Keep foreground updates bounded in the affected state.
Physical maintenance has a separate allowance and cannot change guest charges.

No combined GC and sweep profile is admitted yet.
The [profile 69 schedule](../nodes/finalization-native69-cleanup.md#requirements)
charges even for traversal of a dead inventory record.
Applying it to the remaining rows after optional maintenance could make a one-credit-short
input succeed. That would violate [replay invariance](../nodes/heap-reclamation.md#requirements).
Keep its historical interpretation and require an exact schedule before admitting
a combined successor. The [fuel model](fuel-model.md) requires a new profile for
changed charges.

Define exact debit order and units, allocation and quota state,
rollback, grouped inputs, recovery and any admitted transfer of outstanding obligations.
Use canonical logical identities independently of temporary numbering and index layout.
Do not leave an unmetered scan over historical garbage when physical maintenance is off.
Compare identical histories with and without sweeping at exact and one-short budgets.
Also compare different allocation histories ending with the same live graph and two
successive logical GCs to distinguish when the work is charged.

## Alternatives

Accumulating a tracking bill until the next successful logical GC would reduce
foreground charges but could make a brief GC pay for a long history of edits.
It would also require preserving outstanding debt through failed GC and recovery.
