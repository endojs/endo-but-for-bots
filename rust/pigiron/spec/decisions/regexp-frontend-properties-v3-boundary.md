---
id: regexp-frontend-properties-v3-boundary
kind: decision
target: rust
status: convention
affects: [regexp-frontend-properties-v3]
sources: [upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-literal-lex]
---

# Unicode property frontend boundary

## Decision

Use a separate closed successor crate to keep the locked lookahead frontend
and its property introducer classification available to existing callers.
The new frontend retains counted UTF-16 input and the inherited scanner,
normalization, grammar precedence and work schedule for unchanged syntax.
The shared admission path resolves constructor and literal body slices through
the same Unicode 16 property library.
Every complete property token pays ResolveProperty before the bounded alias
lookup, even when its spelling is unknown.

The normalized class member carries one opaque property identity and an inner
complement bit.
This representation preserves member order and ordinary class limits
independently of property cardinality.
The caller keeps original UTF-16 source and flag slices for storage and replay.

## Alternatives

Extending the installed lookahead frontend would change its classification
of a Unicode property introducer and its public projection type.
Expanding a property to ranges would make source quotas and work depend on
set cardinality rather than source syntax.
