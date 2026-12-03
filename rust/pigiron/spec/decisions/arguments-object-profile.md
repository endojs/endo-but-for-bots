---
id: arguments-object-profile
kind: decision
target: rust
status: convention
affects: [ARGUMENTS-BINDING-1, ARGUMENTS-SHAPE-1, ARGUMENTS-BRAND-1, ARGUMENTS-METER-1, ARGUMENTS-COMPAT-1, ARGUMENTS-QUAL-1, HEAP-RECORDS-1, AOT-FORMAT-1, STORE-COMPATIBILITY-1]
sources: [upstream:ecma262-unmapped-arguments, upstream:ecma262-arguments-instantiation, upstream:ecma262-arguments-tag, upstream:ecma262-arguments-thrower]
---

# Ordinary strict arguments profile

## Decision

Stage the ordinary unmapped arguments object under profile 36.
Keep Script wire 2 and manifest v16.
Use dedicated checkpoint and work tuples, including the inherited retained-consumer suffix.
An exact new one-byte object metadata variant carries the internal slot presence.
Reuse ordinary point records, the existing shared ThrowTypeError and Array values identities,
and the inherited transfer, authority and consumer interfaces.
Keep the engine-free release selector and backend semantics inherited.
Strict Script admits no mapped arguments objects in this slice.
Release coverage for other grammar and host capabilities remains with their respective slices.

## Alternatives

Inferring the brand from callee, prototype or the iterator would let editable descriptors
change the fallback tag and let ordinary lookalikes acquire the brand.
An extra private record for the slot would add a read on the default tag path.
The single object metadata byte makes the slot a property of the identity without
adding mutable state.
A new manifest would duplicate v16, whose canonical graph already contains both functions
and whose descriptor edges are unchanged.
Adding the descriptors to legacy calls would change prior results, point bytes and work.
