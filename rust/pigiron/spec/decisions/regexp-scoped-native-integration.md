---
id: regexp-scoped-native-integration
kind: decision
status: convention
affects: [REGUESTSCOPE-PROFILE-1, REGUESTSCOPE-STATE-1, REGUESTSCOPE-WORK-1, REEXT-CONTROL-1]
sources: [upstream:ecma262-regexp-modifier-grammar, upstream:ecma262-regexp-modifier-early-errors, upstream:ecma262-regexp-compile]
---

# Scoped RegExp uses a distinct native base tuple

## Decision

Reserve Script profile 64 for explicit native base development on the Object
enumeration predecessor.
Use the same v30 intrinsic manifest and point layouts.
Select the qualified scoped frontend and matcher through the authenticated tuple.
The changed admission and work schedule warrant a new identity even though the new
pattern syntax changes no intrinsic, opcode, or checkpoint point shape.
Retain each admitted earlier tuple and its existing profile selection.

## Alternatives

Choosing the engine from stored flags, pattern contents, or the current compiler
default would change the meaning of a verified artifact or persisted lineage
without changing its identity.
