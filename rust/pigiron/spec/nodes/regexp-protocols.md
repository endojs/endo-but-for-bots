---
id: regexp-protocols
kind: behaviour
target: rust
world: closed
prefix: REPROTO
depends: [regexp-profile]
sources: [upstream:ecma262-regexp-protocols, upstream:ecma262-regexp-iterator]
---

# RegExp protocols and String consumers

## Contract

Add standard Symbol protocol methods, their String consumers and durable
RegExp String Iterator. Preserve custom execution and species, use existing
guest reentry debits, and retain exact observable property and callback order.

## Requirements

- **REPROTO-ORDER-1** — Execute generic match/search, species, regexp exec, split and replace in ECMAScript order.
- **REPROTO-ITER-1** — Preserve iterator matcher, string, global/Unicode flags, and done state across restart and bound per-step work.
- **REPROTO-STRING-1** — Cover String method dispatch and string-only fallback, plus pure RegExp.escape.
- **REPROTO-DURABLE-1** — Reopen saved protocol function identities and match state across checkpoints with complete authority and rollback checks.

## Vectors

| Requirement | Independent observation |
| --- | --- |
| REPROTO-ORDER-1 | Accessors, overridden exec, custom species and replacer record exact trace across stored method calls. Non-object exec result throws. |
| REPROTO-ITER-1 | Resume a saved partially consumed global Unicode empty-match iterator after closing and reopening the store; its advancement skips the second unit of a pair and done stays sticky. |
| REPROTO-STRING-1 | Consume custom String protocol values and both normal and species-derived RegExp values; RegExp.escape preserves lone surrogate meaning. |
| REPROTO-DURABLE-1 | Saved Symbol methods, instance aliases and custom exec state survive independent reopen and roll back together on exhaustion. |

## Decisions

Extend the [profile decision](../decisions/regexp-profile-roadmap.md) with durable
iterator records and versioned protocol work.

## Open questions

Record independent String infrastructure dependencies during stage qualification.
