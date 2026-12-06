---
id: incremental-gc-reuse
kind: decision
status: decided
affects: [GCQUERY-REUSE-1, RECLAIM-PROGRESS-1]
---

# Incremental reuse across guest publications

## Decision

The consumer runs one operation at a time per vat.
A delivery drains to quiescence or fails, logical GC finishes without running
callbacks, and the consumer invokes cleanup separately.
The consumer can fund successive physical maintenance slices to completion
at a committed boundary without running another guest input between them.
Require bounded slices and finite completion in that stable window for the first
native release with reclamation.

If the consumer stops granting slices and later publishes a guest edit, the
collector must establish a valid proof for the changed checkpoint.
It may restart and report the repeated work.
Require the [interleaved-edit test](../registries/native-reclamation-checks.md#incremental-work-across-publications)
only for a claim of incremental reuse.
This test sequences completed operations and never runs a writer concurrently with GC.

## Alternatives

Make that test a release requirement for every native collector.
A vat that changes one unrelated scalar between sufficient grants would then have a
guaranteed bound on reclaiming the fixed cycle even without a quiet window.
This requires evidence of bounded change tracking or equivalent revalidation and
its cost on the normal write path. It leaves arbitrary mutation rates outside the
guarantee and preserves the [baseline](native-reclamation-boundary.md).
