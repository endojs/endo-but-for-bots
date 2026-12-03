---
id: optional-chains-and-logical-assignment-profile
kind: decision
target: rust
status: convention
affects: [CHAIN-GRAMMAR-1, CHAIN-EVALUATE-1, CHAIN-ASSIGN-1, CHAIN-VERIFY-1, CHAIN-RESTART-1, CHAIN-COMPAT-1, CHAIN-METER-1, CHAIN-QUAL-1, AOT-LOWERING-1, AOT-FORMAT-1, AOT-VERIFY-1, STORE-COMPATIBILITY-1]
sources: [upstream:ecma262-chain-evaluation, upstream:ecma262-chain-call, upstream:ecma262-logical-member-assignment]
---

# Optional chains and logical assignment profile

## Decision

Introduce one cumulative Script row, profile 39, with wire 2 and Realm
manifest v16.
Both features select an edge before entering an expression.
Keep optional chains in the existing branches and call, lookup, delete and
template instructions.
Give member logical assignment one bounded branch operation that selects
between retaining the old value and retaining the exact write reference.
Share the inherited public, super and private Get and Put paths.
Link saved branch state to existing Code and operand records.
Profile selection awaits independent graph review and native qualification.

## Alternatives

A generic Reference Value would require a new persistent representation and
checks in unrelated operations. Optional chain joins can instead use ordinary
Values for each consuming context.
A temporary lexical binding would allocate work and introduce guest binding
state in computed names, parameter initializers and protected builders.
Rereading the target would repeat a getter or private brand check, and
reconstructing a super target could select a different prototype.
One structured logical branch suffices for the three shapes, including the
derived super receiver. Separate optional-call, optional-delete and
reference-discard opcodes would duplicate established expression operations.
