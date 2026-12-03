---
id: assignment-patterns-profile
kind: decision
target: rust
status: convention
affects: [ASNPAT-GRAMMAR-1, ASNPAT-EFFECTS-1, ASNPAT-REST-1, ASNPAT-CLOSE-1, ASNPAT-LOOPS-1, ASNPAT-RESTART-1, ASNPAT-COMPAT-1, ASNPAT-QUAL-1]
sources: [upstream:ecma262-assignment-pattern-cover, upstream:ecma262-assignment-pattern-evaluation, upstream:ecma262-assignment-pattern-loop]
---

# Strict destructuring assignment profile

## Decision

Add one cumulative strict Script row for AssignmentPattern evaluation in expressions
and synchronous for-of and for-in assignment heads.
This closes the separate increment reserved by the binding pattern registry and
shares semantics already required in profile 41 for for-await-of assignment heads.
Reuse locked intrinsic manifest v17.
Keep all prior tuple, execution and authority guarantees.

## Alternatives

The evidence and boundaries in the qualification registry favor a feature used
for iterables, object extraction, swapping values, and common loop idioms.
AssignmentTargetType conformance beyond assignment patterns is a separate
static-semantics increment dominated by generated negatives.
Named ordinary, synchronous generator, and async generator expressions already
have recursive-name paths, and the remaining async-function group mixes name and
parameter grammar with other admission gaps.
RegExp and BigInt have independent value, intrinsic, and persistence domains.
Changes to eval-based applicability depend on separate policy and conformance review.
