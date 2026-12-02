---
id: switch-plan-shape
kind: decision
status: convention
affects: [SWITCH-PLAN-LAYOUT-1, SWITCH-PLAN-TEST-1, SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1]
---

# The switch plan uses indexed steps with one shared exit

## Decision

Return an owned step sequence with one discriminant, one scope entry, ordered selector
tests, one fallback jump, ordered body entries and one scope exit.
Use clause ordinals to identify fragments and step ordinals for branch targets.
A lowerer can lay out code and patch branches without coupling the generated crate to
bytecode offsets, guest value representation or artifact format.

## Alternatives

- Return separate selector and body lists with an optional default clause index.
  That interface would change SWITCH-PLAN-LAYOUT-1, SWITCH-PLAN-TEST-1,
  SWITCH-PLAN-DEFAULT-1, SWITCH-PLAN-BODY-1 and V1 through V6.
  Each downstream lowerer would have to supply the common scope-entry and scope-exit
  representation and derive the layout and fallback edge itself.
