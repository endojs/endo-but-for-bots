---
id: incremental-gc-reuse
kind: decision
status: needs-owner
affects: [GCQUERY-REUSE-1, RECLAIM-PROGRESS-1]
---

# Incremental reuse across guest publications

## Decision

Require bounded slices and finite completion during a stable guest window for every
native collector. Require the [interleaved-edit test](../registries/native-reclamation-checks.md#incremental-work-across-publications)
for a claim of incremental reuse. A baseline collector may restart on a changed
checkpoint if it reports the repeated work and makes no such claim.
This permits a consumer that can arrange stable windows to use a simpler collector.
A busy vat may otherwise never finish reclaiming a cycle.

## Alternatives

Make that test a release requirement for every native collector.
A vat that changes one unrelated scalar between sufficient grants would then have a
guaranteed bound on reclaiming the fixed cycle even without a quiet window.
This requires evidence of bounded change tracking or equivalent revalidation and
its cost on the normal write path. It leaves arbitrary mutation rates outside the
guarantee and preserves the [baseline](native-reclamation-boundary.md).
