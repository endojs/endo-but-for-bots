---
id: native-delivery-prefix-witness
kind: hole
about: [native-delivery]
found-by: spec-author
class: check-gap
status: open
evidence: [targets/native/evidence/paired/README.md, spec/registries/native-delivery-vectors.md]
---

# A live failed input must leave the successful prefix usable

The existing consumer loses A when B exhausts fuel.
Keep this as a legacy control and establish P1, Q1, E1 and C1 on the opt-in path.
Show that a missing recovery reservation refuses B before execution, a failed input loses
its jobs and effects, and a publishable prefix survives without external resubmission.
Require an isolated witness and adverse review of the serial drain and effect boundary.
