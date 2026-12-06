---
id: native-reclamation-accounting
kind: decision
status: convention
affects: [IH-RECLAIM-SLICE-1, IH-RECLAIM-EQUIVALENCE-1, IH-RECLAIM-ATOMIC-1]
sources: [ironhorse-baseline]
---

# Keep physical reclamation independent of guest admission

## Decision

An explicitly scheduled store operation may remove bounded sets of retired records.
Run it at an exclusive boundary and preserve the authoritative publication.
Charge or release guest quota only according to the logical rules of the guest profile.
The [first SQLite trial](../registries/native-retired-map-reclamation.md) assigns
the distinct storage identity M6P1 and retains the M6G1 guest meter.

## Alternatives

Deriving the guest quota from the current physical row count would let maintenance
change the outcome of a later insertion. The paired near-quota test distinguishes
that behavior from the selected convention.
