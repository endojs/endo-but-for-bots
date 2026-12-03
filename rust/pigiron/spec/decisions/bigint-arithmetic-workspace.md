---
id: bigint-arithmetic-workspace
kind: decision
target: rust
status: convention
affects: [BIGINT-ARITH-EXACT-1, BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1, BIGINT-ARITH-CHECK-1]
sources: [upstream:ecma262-bigint-arithmetic]
---

# Arithmetic workspace and credits

## Decision

Represent checked arithmetic operands as a sign and canonical base-2^32 limbs.
Use the caller-provided workspace prefixes and logical word credits in the
[arithmetic contract](../nodes/bigint-arithmetic.md#layout-and-logical-work).
Check dispatch fuel, division by zero, workspace availability and bulk fuel in
that order. The full logical debit precedes work on the operands and writes to
the workspace. Workspace covers both the result and the reference algorithm's
scratch. Implementations can optimize the paid work while preserving the contract's
debits and capacity outcomes. Native qualification exercises those boundaries against the real leaf with an
independent integer oracle, workspace canaries and budget shortfalls.
The [integration decision](bigint-integration-boundary.md) governs guest adoption.

## Alternatives

Charging the actual work could improve budget use on easy values.
It could also make success and fuel depend on optimization, so each permitted
early exit would need a separate observable rule.
Charging for the canonical result alone would let cancellation use smaller workspace,
but would require an additional bounded planning pass before execution.
Allocating inside the leaf would require a host policy and move failure order into it.
