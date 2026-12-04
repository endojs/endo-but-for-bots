---
id: numeric-global-native66-admission
kind: decision
status: convention
affects: [numeric-global-native66, intrinsic-manifest-v32]
sources: [upstream:ecma262-numeric-global-predicates, upstream:ecma262-parse-int-prefix, upstream:ecma262-parse-float-prefix, upstream:ecma262-number-parser-identities, upstream:hardenedjs]
---

# Explicit native tuple for numeric globals

## Decision

Reserve explicit native base profile 66 as the four-global successor of
profile 65 with locked manifest v32. Install the four names as protected,
immutable initial bindings. Use bare global canonical names as reference
identity, including for both aliases on Number. Append initial-global rows,
and insert Number parser properties between NEGATIVE_INFINITY and
POSITIVE_INFINITY. Leave existing relative order and encoding unchanged.

Qualify native memory and base SQLite, including authenticated reopen. The default selection and all earlier routes retain their existing scope.
Global predicates and both parsers use ordinary call dispatch. Function and eval remain excluded through
the frozen graph and existing compartment authority checks.

## Alternatives

Reusing profile 65 would change the meaning of prior Code, grants and
lineages. Introducing separate IDs for Number parser paths would change
observable equality, complicate binding and persistence, and conflict with
the two ECMAScript alias clauses. Shipping only the predicates would leave
the parser release requirement open and require another tuple before
the alias identities could be qualified.
