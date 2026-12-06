---
id: native-physical-reclamation
kind: behaviour
target: rust
prefix: IH-RECLAIM
depends: [native-durable-map, native-publication]
---

# Reclaim retired persistent storage between guest operations

## Contract

The consumer may schedule physical maintenance between operations on an exclusively
owned store. The logical collector determines reachability and eligible finalizers.
Physical maintenance releases storage already retired by an authoritative publication.

## Requirements

- **IH-RECLAIM-SLICE-1** — Bound the number of retired records each request may remove.
  Select them through the durable retirement metadata and a bounded index range.
  Measure cost as the live population varies, including a request with no retired records.
- **IH-RECLAIM-EQUIVALENCE-1** — Varying the physical schedule preserves guest
  observations, fuel, quota decisions, slot reuse, input positions and ordered output.
  Reclamation invokes no callbacks and consumes no guest input.
- **IH-RECLAIM-ATOMIC-1** — Check the history and expected publication head at the
  exclusive boundary and commit the slice atomically. Reopen after interruption on
  either side of commit with the same authoritative guest and publication state.
  A subsequent request can reclaim the remaining eligible records.

## Vectors

The [retired Map row trial](../registries/native-retired-map-reclamation.md) exercises
obsolete generations and retired namespaces on SQLite.
Qualification beyond that format requires measured coverage of its additional record kinds,
work bounds and recovery paths.

## Decisions

The [maintenance accounting convention](../decisions/native-reclamation-accounting.md)
assigns the physical schedule to the consumer and preserves logical admission state.

## Open questions

Which transaction limits meet the release latency budget on the supported devices?
Which indexes beyond the retired Map generations need independent reclamation?
