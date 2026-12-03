---
id: bigint-comparison-admission
kind: decision
target: rust
status: convention
affects: [BIGINT-COMPARE-ORDER-1, BIGINT-COMPARE-EQUAL-1, BIGINT-COMPARE-NUMBER-1, BIGINT-COMPARE-INTEGER-1, BIGINT-COMPARE-STRING-1, BIGINT-COMPARE-WORK-1, BIGINT-COMPARE-ABI-1, BIGINT-COMPARE-QUAL-1]
sources: [upstream:ecma262-bigint-comparison, upstream:ecma262-relational-evaluation, upstream:ecma262-loose-equality-evaluation, upstream:ecma262-stringtobigint-comparison, upstream:test262-interpretation]
---

# Stage exact BigInt comparisons in a native successor

## Decision

Use the [profile 58 candidate](../nodes/bigint-guest-comparison.md) for the exact
BigInt comparison paths within existing loose equality and relational operators.
Complete same-kind integer ordering and mixed Number and String comparisons in this slice.
Keep the existing SameValue and strict equality paths, primitive coercion dispatch,
BigInt storage and intrinsic metadata.
Left and right guest evaluations and hooks retain their order for all operators,
including the reversed relational forms.

Select the successor explicitly with a separate schedule and otherwise unchanged
Script and checkpoint framing.
Profile 57 remains able to open and replay its own complete native tuple.
Leave bitwise, shift and exponentiation qualification to their own admission records.

## Alternatives

Routing finite Numbers through rounded BigInt or integers through binary64 would lose the
exact distinctions needed at the precision, fraction and exponent boundaries.
Routing Strings through Number would admit the wrong grammar and lose exact value.
Invoking explicit BigInt conversion as a guest function would add hooks and SyntaxError
semantics where the comparison expects an unequal or unordered result.
A shared magnitude comparator can compare admitted canonical byte views without rotating
a reversed relational operator's observable coercion order.
