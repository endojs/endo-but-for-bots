---
id: optional-chains-and-logical-assignment
kind: behaviour
target: rust
world: closed
prefix: CHAIN
depends: [private-class-elements]
sources: [upstream:ecma262-optional-punctuator, upstream:ecma262-logical-assignment-punctuators, upstream:ecma262-chain-left-hand-side, upstream:ecma262-chain-evaluation, upstream:ecma262-chain-grouping, upstream:ecma262-chain-call, upstream:ecma262-chain-tag, upstream:ecma262-chain-assignment-target, upstream:ecma262-chain-property-reference, upstream:ecma262-chain-super-reference, upstream:ecma262-chain-reference-access, upstream:ecma262-private-delete, upstream:ecma262-logical-member-assignment]
---

# Optional chains and logical member assignment

## Contract

Profile 39 adds optional chains and member logical assignment to the admitted
strict Script expression grammar.
The [semantics](../registries/script-optional-chains-and-logical-assignment.md),
[ABI](../registries/script-optional-chains-and-logical-assignment-abi.md) and
[qualification](../registries/optional-chains-and-logical-assignment-test262.md)
define the proposed row.

## Requirements

- **CHAIN-GRAMMAR-1** — Parse the whole admitted chain, enforce restricted
  positions and resolve private descriptions lexically, including dead code.
- **CHAIN-EVALUATE-1** — Short-circuit only on null or undefined and only at
  marked segments. Preserve the successful final Reference through grouping
  and consumer-specific evaluation of calls, tags and delete.
- **CHAIN-ASSIGN-1** — Evaluate the target once, then read before deciding
  whether to evaluate or write the RHS. Retain the old value on short-circuit
  and preserve canonical keys, home base, private owner and ordinary setter rules.
- **CHAIN-VERIFY-1** — Prove the branch destinations, pending reference roles and
  exactly joined layouts, including logical assignments in dead Code.
- **CHAIN-RESTART-1** — Preserve the chosen edge and pending operand roles across
  admission, suspension, restart and explicit transfer.
- **CHAIN-COMPAT-1** — Require exact profile, schedule, wire, checkpoint and
  Realm selection. Preserve earlier artifacts, grants, storage and behavior.
- **CHAIN-METER-1** — Charge only normal selected expression work and fixed
  bounded branch cleanup, including zero guest work on a skipped suffix.
- **CHAIN-QUAL-1** — Compare original strict native Test262 results and run
  independent native verifier, ordering, persistence and fuel controls.

## Decisions

[Optional chains and logical assignment profile](../decisions/optional-chains-and-logical-assignment-profile.md).

## Vectors

| Requirement | Probe | Outcome |
| --- | --- | --- |
| CHAIN-GRAMMAR-1 | Place grouped assignment, undeclared optional private names and direct tagged chains in dead source. | SyntaxError precedes execution. |
| CHAIN-EVALUATE-1 | Compare a nullish contiguous call, grouped outer call, grouped tag and terminal delete with a getter. | Only the selected expressions run, the live calls keep the receiver, and deletion performs no terminal get. |
| CHAIN-ASSIGN-1 | Change the property target from key evaluation and again from the RHS. | The selected reference survives and the key converts once. |
| CHAIN-VERIFY-1 | Change a logical branch mode, producer, arm ingress or saved layout. | Admission or recovery rejects the forged state. |
| CHAIN-RESTART-1 | Reopen while a nested logical RHS is suspended after the getter. | Resume writes to the saved target once without repeating key, getter or test. |
| CHAIN-COMPAT-1 | Reopen retained profile 38 artifacts and present a profile 39 opcode under 38. | Historical execution keeps its original schedule and rejects new instruction bytes. |
| CHAIN-METER-1 | Compare skipped and live paths with exact and one-short fuel. | Skipped work is absent and exhaustion preserves delivery atomicity. |
| CHAIN-QUAL-1 | Compare official native strict profiles and execute direct SQLite witnesses. | Record phase, changes and applicability before supplemental Wasm. |

## Open questions

Selection requires independent specification review and native qualification.
