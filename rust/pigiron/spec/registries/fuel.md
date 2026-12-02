---
id: fuel
kind: registry
affects: [METER-SCHEDULE-1, METER-RESOURCE-1, METER-BOUNDARY-1]
---

# Primitive fuel registry

This registry gives the complete fuel table for the first executable slice.
The slice checks verified execution and deterministic metering independently of durable
checkpoint publication.
The remaining ES2025 Script and standard-library operations, including persistence
and restart effects, need their own schedule entries before their slices can be accepted.
The [fuel decision](../decisions/fuel-model.md) records the engineering defaults.
The [registry blocker](../holes/wire-registries.md) tracks the tables required by
the remaining slices.

## Work credits and quotas

One fuel unit is one work credit.
Credits buy scheduled guest operations.
Quotas limit a quantity, such as how many frames can exist at once or how many bytes may be
staged for output.
A delivery can have ample credits and still exceed a quota.
Releasing a resource can lower quota usage without refunding fuel.

The schedule operates on the verified instruction stream.
Use a checked unsigned 64-bit balance and record each successful debit against the delivery.
A failed debit leaves both the remaining balance and consumed total unchanged.
Always debit the fixed instruction cost before executing operand semantics.
Then apply operand checks, check the relevant logical quota, and debit variable work before
allocating, copying, inserting, or staging anything at that phase.
Compute variable work from verified arity or bounded size metadata.
Use an integer ceiling for group charges, with an empty sequence charging zero groups.
Operands that conflict with these rules at admission are outside this execution table.

A debit trace records instruction location, phase, requested credits and balance before and
after the attempt.
The first failed debit establishes the boundary: the work it buys has not started.
This trace leaves the delivery's subsequent policy to the [execution contract](../nodes/turn.md).
An implementation that later resumes at the boundary would need to retain the debit phase
and never repeat or refund a successful debit.

Equivalent native and WASM paths execute the same guest debit trace.
Physical buffer copies, storage I/O and verifier work are host observations.
No charge depends on machine instructions, object shape caches, allocation overhead or
backend page layout.

## Constant Script slice

Use schedule identity `pigiron-fuel-1-1-1`, derived from wire version 1, execution
profile 1 and Script goal 1 in the [literal artifact registry](aot-literal-slice.md).
The present table covers the admitted constant Script instructions in that tuple. Later
tables may add instructions outside the slice while preserving both existing debits.

| Code offset | Opcode | Debit phase | Credits | Work permitted by the debit |
| ---: | --- | --- | ---: | --- |
| 0 | `CONST 0` | `instruction` | 1 | Push the verified Number at constant index zero. |
| 5 | `RETURN_SCRIPT` | `instruction` | 1 | Pop the Number and complete the Script normally. |

There are zero native calls, dynamic charges, guest allocations, and output-staging events.
The verified frame bound is one active root Script frame with at most one Number operand
and zero local or capture slots. Its frame and operand capacity are fixed, independent of
input-supplied resource counts. Creating this frame and returning the fixed-width Number
to the harness carry no additional logical debit. Source compilation, admission, structural
verification and host result encoding are outside guest fuel. Admit unsigned 64-bit budgets,
including zero. When an instruction debit fails, terminate the attempt without a Script
result and discard the frame.

### Golden fuel traces for `1;`

Offsets are relative to the Code payload. Every row has phase `instruction` and requests
one credit.

| Admitted budget | Offset | Balance before | Balance after | Debit result |
| ---: | ---: | ---: | ---: | --- |
| 2 | 0 | 2 | 1 | Charged |
| 2 | 5 | 1 | 0 | Charged |
| 1 | 0 | 1 | 0 | Charged |
| 1 | 5 | 0 | 0 | Exhausted |
| 0 | 0 | 0 | 0 | Exhausted |

With budget 2, expect normal completion with Number `1` and consumed fuel 2. With budget 1,
expect `fuel-exhausted` at `RETURN_SCRIPT`, consumed fuel 1 and no Script result. Budget 0
exhausts at `CONST` with consumed fuel 0. A fresh retry at budget 2 produces the same trace
and result as the first budget-2 run. Each result reports the schedule identity and the
initial budget. A budget of `18446744073709551615` consumes 2 and leaves
`18446744073709551613`. Reject `18446744073709551616` before execution and without a debit trace.
