---
id: native-uint8array-harden-work-witness
kind: hole
about: [IH-U8H-WORK-1]
found-by: spec-author
class: check-gap
status: open
---

# Native Uint8Array hardening witness for IH-U8H-WORK-1

The native VM pilot measures indexed key emission, overlapping backing reads, name-table
growth and the largest single logical scratch request.
It also pins receipts for a fixed graph and rejects restored index traversal.
Measure materialization independently of the emission loop, account for all live temporary
storage including sorting, and repeat the work probes on the reopened machine.
