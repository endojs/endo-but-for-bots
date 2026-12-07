---
id: native-uint8array-harden-resume-witness
kind: hole
about: [IH-U8H-RESUME-1]
found-by: spec-author
class: check-gap
status: open
---

# Native Uint8Array hardening witness for IH-U8H-RESUME-1

The eager SQLite pilot observes an unchanged head on host refusal, a separate VM abort
during traversal and one successor after exact retry.
The test adapter withholds the checkpoint when the completed receipt exceeds the limit.
The [production delivery test](../../../endo/tests/ironhorse_delivery.rs) compares a live
control with an independently opened SQLite seed through prefix, one-short refusal,
exact retry, ordered output and a separate fresh-process observer.
Both the full 100 MiB and shifted short view preserve identity and aliasing.
The [phase-local allocation measurements](../../targets/native/evidence/hardening-allocations/README.md)
cover the detailed U1 matrices.
The [grouped M3 measurement](../../targets/native/evidence/hardening-resume-allocations/README.md)
observed 136 temporary bytes at peak in each of ten native calls in the public fixture,
including both successful and one-short deliveries.
Independent adjudication of coverage across the detailed U1 graph and grouped M3 histories
is still open.
