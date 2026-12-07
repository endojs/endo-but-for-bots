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
The [native allocation study](../../targets/native/evidence/hardening-allocations/README.md)
measures simultaneous temporary Rust allocations, including sorting allocations passing
through the global allocator, and checks the key spelling site separately from emission.
Resident and freshly reopened U1 machines had identical temporary peaks for each fixed graph.
Independent qualification still requires adjudicating coverage of within-capacity arena
operations, bypasses of the observed read paths, and the observed net numeric-name growth.
