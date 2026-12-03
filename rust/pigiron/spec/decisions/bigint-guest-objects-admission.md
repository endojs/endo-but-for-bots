---
id: bigint-guest-objects-admission
kind: decision
target: rust
status: convention
affects: [BIGINT-OBJECT-BOX-1, BIGINT-OBJECT-BRAND-1, BIGINT-OBJECT-CALL-1, BIGINT-OBJECT-STATIC-1, BIGINT-OBJECT-TEXT-1, BIGINT-OBJECT-NUMBER-1, BIGINT-OBJECT-MANIFEST-1, BIGINT-OBJECT-STATE-1, BIGINT-OBJECT-WORK-1, BIGINT-OBJECT-QUAL-1, INTRINSIC-BIGINT-OBJECT-ID-1, INTRINSIC-BIGINT-OBJECT-LIFT-1, INTRINSIC-BIGINT-OBJECT-SHAPE-1, INTRINSIC-BIGINT-OBJECT-GLOBALS-1, INTRINSIC-BIGINT-OBJECT-QUERY-1]
sources: [upstream:ecma262-bigint-objects, upstream:ecma262-tobigint-and-string-integers, upstream:ecma262-number-explicit-bigint, upstream:ecma262-array-string-to-object, upstream:ecma262-integrity, upstream:hardenedjs, upstream:test262-interpretation]
---

# Admit the coherent BigInt object surface

## Decision

Use the [proposed native tuple](../nodes/bigint-guest-objects.md) for the next BigInt
development slice.
A complete BigInt owner graph and genuine wrapper advance the admitted borrowed Array,
Object, primitive property, and explicit conversion paths together.
Expose the protected callable BigInt, branded methods, both width functions and the
existing Number boundary in the same tuple.
The construct role distinguishes using BigInt as another constructor's NewTarget from
trying to construct BigInt itself.
The locale method uses decimal under the existing deterministic no-Intl policy.

A fixed wrapper header and separately bounded companion preserve the existing cost of
ordinary header reads and guest prototype operations.
The brand follows the wrapper when its prototype changes.
Native and browser handoff validate the encoded wrapper state before admitting it.
Opening and executing a predecessor retains its own immutable manifest, value admission,
work schedule and behavior.

Runtime StringIntegerLiteral parsing can share pure magnitude arithmetic with the source
literal compiler while using the runtime UTF-16 grammar and deterministic fuel.
Integral binary64 conversion works on exact bits, and explicit conversion back to Number
tests discarded bits for exact rounding.
Static width operations consume operands under ToIndex and ToBigInt before exact result
bounds can refuse storage.
These paths must have reviewed conversion work and scratch bounds before qualification.

## Alternatives

An ordinary Object with only a BigInt prototype would expose a tag but could not deliver
the authenticated valueOf behavior or durable slot ownership.
Branding the intrinsic prototype with zero would violate borrowed-call semantics.
Marking BigInt as lacking [[Construct]] would reject valid uses of IsConstructor and
alternate NewTarget.
Admitting Number coercion through ToNumber would change implicit and arithmetic errors.
Using a host locale, a decimal floating-point round trip, or a requested 2**bits buffer
would weaken determinism, exactness, or current resource bounds.
