---
id: bigint-operators-admission
kind: decision
target: rust
status: convention
affects: [BIGINT-OPERATORS-COERCE-1, BIGINT-OPERATORS-REFERENCE-1, BIGINT-OPERATORS-BITWISE-1, BIGINT-OPERATORS-SHIFT-1, BIGINT-OPERATORS-POWER-1, BIGINT-OPERATORS-MATH-POW-1, BIGINT-OPERATORS-WORK-1, BIGINT-OPERATORS-ABI-1, BIGINT-OPERATORS-QUAL-1]
sources: [upstream:ecma262-bigint-power, upstream:ecma262-bigint-shifts, upstream:ecma262-bigint-bitwise, upstream:ecma262-bigint-bitwise-not, upstream:ecma262-math-pow-order, upstream:ecma262-numeric-operator-dispatch]
---

# Complete BigInt operators in one native successor

## Decision

Admit the [profile 59 candidate](../nodes/bigint-guest-operators.md) as one explicit
new native tuple and work schedule.
Use the existing operator and compound Reference forms, Value representation,
Code framing and intrinsic identity graph.
Keep existing Number operator paths and the BigInt unsigned right shift TypeError.
Profile 58 continues to run and transfer its own exact tuples under its existing
admission and schedule.

Use one checked sign-extension byte for bitwise operations and prove shift count
bounds from the canonical magnitude widths before any native indexing.
Pay for a deterministic exact power schedule driven by exponent prefixes.
Reuse the existing paid integer multiply boundary and check the actual product
when the mathematical lower bound permits it.
Apply the cap to normalized magnitude and use the existing resource trap.

Separate the Number-only native `Math.pow` entry from `**` dispatch.
The profile 59 native call converts the base with ToNumber before selecting the
exponent's ToNumber conversion.
This restores the ordering already specified by the
[Number exponentiation registry](../registries/script-exponentiation.md#shared-frozen-mathpow).
In profile 58, the shared numeric-pair path can run the exponent hook after a
left BigInt primitive has already been found.
Changing that observed predecessor sequence would change replay, so the corrected
call is selected with the successor schedule.

## Alternatives

Narrowing an arbitrary shift count before deciding direction and saturation
would turn valid wide right shifts into failures or different shifts.
A bitwise window without the guard byte cannot distinguish an over-cap negative
magnitude from a fitting signed representation in every case.
Rejecting a power from its width upper bound can refuse a mathematically fitting
result.
Exponent prefixes make each selected multiplication part of the requested power
and avoid a speculative terminal square.

The Number kernel can serve both native power and exponentiation after their
respective conversion steps.
Sharing the numeric-pair conversion would make the earlier ToNumber failure
and the later operator type check indistinguishable to guest hooks.
