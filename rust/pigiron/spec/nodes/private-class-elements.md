---
id: private-class-elements
kind: behaviour
target: rust
world: closed
prefix: PRIVATECLASS
depends: [public-class-elements, closure-record, object-descriptors]
sources: [upstream:ecma262-private-class-syntax, upstream:ecma262-private-identifiers, upstream:ecma262-private-identifier-string-value, upstream:ecma262-private-delete, upstream:ecma262-private-environment, upstream:ecma262-private-reference, upstream:ecma262-private-in, upstream:ecma262-class-instance-elements, upstream:ecma262-class-evaluation]
---

# Private class elements

## Contract

Profile 38 stages private fields, methods, accessors and private membership for strict
Script.
The [semantics](../registries/script-private-class-elements.md),
[ABI](../registries/script-private-class-elements-abi.md) and
[native qualification](../registries/private-class-elements-test262.md) fix the contract.

## Requirements

- **PRIVATECLASS-GRAMMAR-1** — Validate lexical declarations and references in the
  complete class program, including shadowing, heritage and unreachable code.
- **PRIVATECLASS-ACCESS-1** — Resolve fresh per-evaluation identities and preserve
  receiver, evaluation order, callback and completion rules for reads, writes and
  membership. Keep private state separate from public reflection and integrity.
- **PRIVATECLASS-INITIALIZE-1** — Install methods and accessors first.
  Initialize private and public fields in their relative order on the actual
  receiver, including derive-and-return paths and admitted native Objects.
- **PRIVATECLASS-VERIFY-1** — Authenticate lexical, declaration, builder and
  callable authority in the entire artifact, including dead code.
- **PRIVATECLASS-RECOVER-1** — Preserve lexical identities, plan and receiver state
  across restart and transfer, including escaped closures from failed definitions.
  Validate both directions of required checkpoint relationships.
- **PRIVATECLASS-METER-1** — Charge bounded selected work and preserve delivery
  atomicity on engine failure.
- **PRIVATECLASS-COMPAT-1** — Preserve historical formats, grants and schedules and
  require exact selection of the new profile tuple.
- **PRIVATECLASS-QUAL-1** — Require original native Test262 evidence and independent
  native semantic, wire, fuel and SQLite recovery witnesses before supplemental Wasm.

## Vectors

| Requirement | Probe | Outcome |
| --- | --- | --- |
| PRIVATECLASS-GRAMMAR-1 | Redeclare an escaped spelling. Resolve a class body reference declared later and attempt the same reference in its heritage. | Repeated names fail unless an accessor pair qualifies. Body lookup shadows an outer declaration and heritage still sees the outer scope. |
| PRIVATECLASS-ACCESS-1 | Get a private method from one instance and compare it with the same method from another. Compare brand on a child object, a primitive and a same-site unrelated class instance. | Method identity is shared. Membership is false on unbranded Objects and throws on primitives. |
| PRIVATECLASS-INITIALIZE-1 | Stamp a frozen replacement and observe a later private method from an earlier field. Reuse the receiver in construction. | Frozen receivers can be stamped, methods precede fields and an existing private element causes the repeated addition to throw. |
| PRIVATECLASS-VERIFY-1 | Attach an entry under a foreign private layout or move a name use from class body to heritage. | Verification rejects the forged authority before guest execution. |
| PRIVATECLASS-RECOVER-1 | Escape two private closures from distinct evaluations at one site, including discovery abandonment, and deliver after reopen. | Each closure resolves only its original lexical class. Private membership is checked on the actual selected receiver. |
| PRIVATECLASS-METER-1 | Replay with exact and one-short fuel while varying irrelevant classes and unrelated receiver brands. | Authenticated reads remain bounded by the selected operation. One-short delivery rolls back. |
| PRIVATECLASS-COMPAT-1 | Reopen historical profile 37 bytes and inject a new opcode or point into an older tuple. | The historical schedule and results are identical. Older tuples reject the new records. |
| PRIVATECLASS-QUAL-1 | Run the pinned strict shard with identical official harness and policy, plus direct native controls. | Record phase and applicability before any supplemental Wasm checks. |

## Decisions

[Private class elements profile](../decisions/private-class-elements-profile.md).

## Open questions

Selection remains gated on independent specification review and native qualification.
