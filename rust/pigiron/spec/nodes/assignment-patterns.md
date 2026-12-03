---
id: assignment-patterns
kind: behaviour
target: rust
world: closed
prefix: ASNPAT
depends: [async-generators]
sources: [upstream:ecma262-assignment-pattern-cover, upstream:ecma262-assignment-pattern-rhs, upstream:ecma262-assignment-pattern-evaluation, upstream:ecma262-assignment-pattern-loop, upstream:ecma262-assignment-pattern-close, upstream:ecma262-assignment-pattern-copy, upstream:ecma262-assignment-pattern-put, upstream:test262-assignment-pattern-target-order, upstream:ecma262-assignment-pattern-parenthesized-id, upstream:ecma262-assignment-pattern-target-key, upstream:ecma262-assignment-pattern-super-reference, upstream:ecma262-assignment-pattern-object-env-put, upstream:ecma262-assignment-pattern-global-env-put, upstream:ecma262-assignment-pattern-selected-env]
---

# Strict destructuring assignment

## Contract

Strict Script profile 42 evaluates destructuring assignment expressions and
synchronous for-in/of assignment patterns.
See the [language](../registries/script-assignment-patterns.md),
[tuple and durability](../registries/script-assignment-patterns-tuple.md) and
[native qualification](../registries/assignment-patterns-test262.md) registries.

## Requirements

- **ASNPAT-GRAMMAR-1** — Resolve the assignment cover grammar and certify applicable strict early errors across the whole source.
- **ASNPAT-EFFECTS-1** — Preserve RHS identity, selected strict references, order, default naming and normal or abrupt writes.
- **ASNPAT-REST-1** — Implement ordered own-property copying and iterator rest using inherited realm objects and property semantics.
- **ASNPAT-CLOSE-1** — Preserve per-iterator completion, close precedence and ownership under nested patterns and loops.
- **ASNPAT-LOOPS-1** — Apply patterns to each acquired value or enumerated key before entering the body, using the enclosing lexical environment.
- **ASNPAT-RESTART-1** — Verify suspended pattern state, preserve captured state across cold reopen, and roll back uncommitted effects on system failure.
- **ASNPAT-COMPAT-1** — Bind the exact new tuple and preserve profile 41 and earlier readers, policy, and authority.
- **ASNPAT-QUAL-1** — Require independent native guest, SQLite, and unmodified official Test262 evidence.

## Vectors

| Requirement | Independent observation |
| --- | --- |
| ASNPAT-GRAMMAR-1 | An invalid dead target returns a parse-phase SyntaxError before any harness runs. Nearby literal and trailing-comma controls parse normally. |
| ASNPAT-EFFECTS-1 | The result is identical to the RHS. Source-key coercion precedes target selection, and target-key coercion follows the getter and default. Getter changes cannot replace the selected receiver or repair an unresolvable target. |
| ASNPAT-REST-1 | Symbol keys survive rest with writable, enumerable, configurable data descriptors. Excluded keys and inherited keys are absent. |
| ASNPAT-CLOSE-1 | A throwing setter's value wins over an inner failing close lookup, and the outer sync iterator closes after the inner one. |
| ASNPAT-LOOPS-1 | Two for-in keys supply first-character and array-rest writes. Labeled transfers close exactly the inner pattern and departing for-of owner, in order. |
| ASNPAT-RESTART-1 | Independent SQLite suspend, reopen, and retry vectors preserve source effects exactly once and reject mismatched authority before a setter can run. |
| ASNPAT-COMPAT-1 | Exact header and extension vectors distinguish 42 from 41. Earlier Script and realm witnesses replay under their original identities. |
| ASNPAT-QUAL-1 | Compare full official reports by exact ID and explain each change with terminal phase, independent diagnostics, and scope attribution. |

## Decisions

[Select profile 42](../decisions/assignment-patterns-profile.md).

## Open questions

The explicit profile is implemented.
The [native qualification](../registries/assignment-patterns-test262.md) records its
official Test262 results, separate diagnostic runs and fresh-process SQLite evidence.
Default-profile selection follows the release gates.
