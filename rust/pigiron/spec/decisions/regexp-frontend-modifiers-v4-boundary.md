---
id: regexp-frontend-modifiers-v4-boundary
kind: decision
target: rust
status: convention
affects: [REFSCOPE-GOAL-1, REFSCOPE-LEX-1, REFSCOPE-FLAGS-1, REFSCOPE-PATTERN-1, REFSCOPE-ESCAPE-1, REFSCOPE-CLASS-1, REFSCOPE-CONTROL-1, REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1, REFSCOPE-REFERENCE-1, REFSCOPE-UNCHECKED-1, REFSCOPE-TOKEN-1, REFSCOPE-OPERAND-1, REFSCOPE-ALIAS-WORK-1, REFSCOPE-DECIMAL-1, REFSCOPE-NORMAL-1, REFSCOPE-PROJECT-1, REFSCOPE-WORK-1, REFSCOPE-LIMIT-1]
sources: [upstream:ecma262-regexp-modifier-grammar, upstream:ecma262-regexp-modifier-early-errors]
---

# Scoped RegExp front-end boundary

## Decision

Use a separate closed native frontend targeting the scoped matcher.
The prefix leaf runs at the grammar's existing group-suffix dispatch
point and pays the ordinary Consume debit through the parser's cursor.
The frontend retains a unary Scope operand and otherwise applies the
existing depth, capture, quotas and error order.
The scanner and constructor callers continue to feed the same
counted UTF-16 admission path.
The successor inherits the property frontend's grammar, property
resolver, non-modifier classifications and event vocabulary.
These keep the same callback and event sequences at native entry
points wherever the selected admission or feature stays the same.
This records the native boundary specified in the scoped modifier registry.

## Alternatives

Having the prefix leaf advance a private cursor and then replaying the
parser's consumed span would duplicate offset work and risk paying
Consume twice.
Flattening a modifier group like a plain noncapturing group would lose
the binding boundary needed by the matcher and change the term quota.
