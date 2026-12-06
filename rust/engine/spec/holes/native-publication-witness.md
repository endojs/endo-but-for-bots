---
id: native-publication-witness
kind: hole
about: [native-publication, IH-U8H-RESUME-1]
found-by: spec-author
class: check-gap
status: open
evidence: [spec/registries/native-delivery-vectors.md, targets/native/evidence/native-hardening.md]
---

# The store has no verified combined M3 publication result

Require P1, R1 and R2 through the same consumer and verified transaction.
Exercise conflicting heads, ambiguous return after commit, incomplete evidence, older pending
batches, loss of send acknowledgement and interrupted disposition.
Reject a deliberately torn tuple and repeat the hardening control with a staged prefix.
Keep the legacy and experimental reader compatibility policies distinct.
