---
id: array-prototype-to-string-admission
kind: decision
target: rust
status: convention
affects:
  - ARRSTR-ARRAY-1
  - ARRSTR-TYPED-JOIN-1
  - ARRSTR-ALIAS-1
  - ARRSTR-WORK-1
  - ARRSTR-TURN-1
  - ARRSTR-ABI-1
  - ARRSTR-QUAL-1
  - INTRINSIC-ARRAY-STRING-ID-1
  - INTRINSIC-ARRAY-STRING-LIFT-1
  - INTRINSIC-ARRAY-STRING-SHAPE-1
  - INTRINSIC-ARRAY-STRING-ALIAS-1
  - INTRINSIC-ARRAY-STRING-QUERY-1
  - INTRINSIC-ARRAY-STRING-GLOBALS-1
sources: [upstream:ecma262-array-prototype-to-string, upstream:ecma262-typed-array-prototype-to-string, upstream:ecma262-typed-array-prototype-join, upstream:ecma262-array-string-to-object, upstream:ecma262-integrity, upstream:hardenedjs, upstream:test262-interpretation]
---

# Stage Array string methods in a native successor

## Decision

Use the [profile 56 candidate](../nodes/array-prototype-to-string.md) and the
[cumulative v25 manifest](../nodes/intrinsic-manifest-v25.md).
Array.prototype owns the standard method in the successor.
Add the identical method to the abstract typed-array prototype alongside the genuine
branded Uint8Array Join so the default typed alias produces the standard byte list.
Use the inherited locked descriptor policy.
Keep profile 55 and the existing property assignment, shadowing and Object.prototype
policies unchanged.

Reuse the ordinary metered property walk, dispatch and intrinsic fallback.
After separator conversion, the typed Join can reject a result known to exceed the
existing UTF-16 cap without reading any byte.
The remaining typed byte reads retain their ordinary order and the output remains
bounded by the existing String limit.
This method introduces no new staging, fuel, heap or transfer mechanism.
Fuel and Resource failure retain whole-turn rollback.
Report original Test262 outcomes separately from isolated diagnostics and directed
locked-realm witnesses.

BigInt ToObject needs a genuine branded wrapper and its canonical prototype,
as tracked in the [Array compatibility frontier](../holes/array-compatibility-frontier.md).
The successor retains that release dependency.
Other typed-array brands, detachment and resize also require their own admissions.

## Alternatives

A direct call to Array.prototype.join would bypass a receiver's ordinary join lookup
and fail to return the result of a custom callable.
Reading a mutable or shadowable toString as fallback would expose extra guest effects.
An alias without the typed Join would fall back to the object tag for ordinary
Uint8Array instances. Reusing generic Array.join as the typed method would admit
invalid receivers and observe a shadowing length.
An eager copy of an otherwise legal view would materialize up to its whole backing
before checking the existing String bound.
A size rejection before separator conversion would suppress permitted guest effects
and exceptions.
