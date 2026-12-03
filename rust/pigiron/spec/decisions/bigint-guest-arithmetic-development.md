---
id: bigint-guest-arithmetic-development
kind: decision
target: rust
status: convention
affects: [BIGINT-OPS-UNARY-1, BIGINT-OPS-BINARY-1, BIGINT-OPS-EXACT-1, BIGINT-OPS-REFERENCE-1, BIGINT-OPS-WORK-1, BIGINT-OPS-RESTART-1, BIGINT-OPS-QUAL-1]
sources: [upstream:ecma262-bigint-arithmetic]
---

# Native BigInt arithmetic development boundary

## Decision

The [guest arithmetic node](../nodes/bigint-guest-arithmetic.md) receives
untrusted Script, Code and persisted values through the predecessor's checked
boundaries.
Assign the [candidate profile 47 tuple](../registries/script-bigint-arithmetic.md)
for opt-in native development after profile 46.
Give each accepted operation the semantics of the pinned ECMAScript edition.
Call the qualified leaf for exact arithmetic and replay its published work as
guest fuel.
Reserve enough transient workspace for two maximum-width inputs and the
largest leaf operation layout.
Check the actual canonical result against the existing inline Value bound.
Use its inherited signed-result billing for each exact arithmetic result.

## Alternatives

Keeping schedule 46 would make equal checkpoint and Code identities run
different guest programs and debits after restart.
Adding a new wire format would need new framing and migration design.
The existing Value form and continuation schema can represent exact results and
retained references.
Profile-specific instruction support can preserve a resolved identifier reference
through an arbitrary RHS without changing those encodings.
Lowering the workspace ceiling below the largest possible leaf layout would
reject some operations on individually admitted operands for lack of scratch,
even when their canonical result fits.
Inferring the result footprint from the scratch bound would also reject
legitimate wide cancellation and short remainder cases.
An independent native optimized arithmetic algorithm can be reviewed later
under the same semantic and logical cost policy.
