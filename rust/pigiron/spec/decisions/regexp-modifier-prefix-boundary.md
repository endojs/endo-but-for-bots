---
id: regexp-modifier-prefix-boundary
kind: decision
status: convention
target: rust
affects: [REMOD-DISPATCH-1, REMOD-CHARGE-1, REMOD-SCOPE-1, REMOD-WORK-1]
sources: [upstream:ecma262-regexp-modifier-grammar, upstream:ecma262-regexp-modifier-early-errors, upstream:ecma262-regexp-compile]
---

# A modifier opener supplies an owned lexical flag update

## Decision

A dependency-free native leaf consumes the modifier suffix of a decoded group
opener with the frontend's debit callback.
It produces a typed add/remove update whose application derives the child flag
value without changing the parent.
The frontend can carry the update as one operand through its normalized tree
and the matcher can use it when building the child, after validating the tree.
The separation allows opener grammar and the exact resource stop to be checked
independently of matching and preserves one parser cursor and one work meter
in the calling frontend.

## Alternatives

Inlining the opener reader and storing effective options in every frontend term
would couple syntax validation to a matcher-specific representation and
duplicate lexical inheritance work for native callers constructing terms.
Reading and charging in separate passes would hide scanning work before the
first insufficient debit and duplicate work for long malformed prefixes.
