---
id: array-reduction-admission
kind: decision
status: decided
affects: [ARRRED-ENTRY-1, ARRRED-VISIT-1, ARRRED-ACCUMULATE-1, ARRRED-WORK-1, ARRRED-REPLAY-1]
---

# Admit Array reduction through the profile 53 VM

## Decision

Use the [pinned ECMAScript algorithms](../upstream/ecma262-array-reduction.md) for reduction
within the existing admitted Array-like receiver domain.
The shared Array callback path supplies receiver conversion, length capture and live
indexed access.
Use ordinary Call and keep the cursor and accumulator local to the synchronous invocation.

The [profile 53 tuple](../registries/script-array-reduction.md) adds the v23 native
identities and inherits the work schedule for each reached operation.
An explicit seed uses the inherited retained-value debit.
Existing authenticated reference, delivery and rollback boundaries apply to saved or
aliased values.
The earlier profile tuples preserve their method surfaces and work.

Exercise the behavior in the native PigIron crate because receiver conversion, property
resolution, guest invocation, and durable replay operate on shared VM state.
The generated v23 manifest leaf qualifies only the fixed intrinsic graph.

## Alternatives

A standalone native reducer over an iterator could model folding values.
That interface would require additional callbacks for the separate presence and Get
operations, receiver boxing, ordinary Call and failure ordering.
The VM already exposes the operations needed by the specified traversal.
