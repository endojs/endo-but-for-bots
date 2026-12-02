---
id: uint8array-iteration-profile
kind: decision
target: rust
status: convention
affects: [LANG-BINARY-1, INTRINSIC-LIBRARY-1, STORE-COMPATIBILITY-1, METER-SCHEDULE-1, INTRINSIC-V15-ID-1, INTRINSIC-V15-SHAPE-1, UINT8ITER-CREATE-1, UINT8ITER-CREATE-2, UINT8ITER-NEXT-1, UINT8ITER-NEXT-2, UINT8ITER-PROTOCOL-1, UINT8ITER-STORE-1, UINT8ITER-STORE-2, UINT8ITER-METER-1, UINT8ITER-QUAL-1]
sources: [upstream:ecma262-typed-iterator-validate, upstream:ecma262-typed-iterator-alias, upstream:ecma262-typed-iterator-next]
---

# Uint8Array iterator release boundary

## Decision

Admit the three standard typed-array iterator methods and their default symbol alias
for the existing fixed, unshared Uint8Array. The standard Array Iterator and cursor
already cover this receiver when a guest borrows a generic Array method.
The new frozen intrinsic surface needs its own manifest revision and profile tuple.
Select profile 31 and manifest v15 as the engineering convention for this slice.
Implement new methods at the ordinary intrinsic call boundary.
Reuse the shared Array Iterator brand, heap records, prototypes and consumer paths.

The backing buffer extent and internal view length of an admitted object are fixed.
Guest properties named `length`, `byteLength`, `byteOffset` and `buffer` do not change those slots.
An overlapping view can change backing bytes between steps and between deliveries.
Read those bytes when each step runs.
Apply bounded point acquisition to the profile 31 typed-receiver branch of shared next,
including iterators produced by generic Array methods in that profile.
Keep the older manifest, branch and schedule available under their original tuples.

Resizable buffers, length-tracking views, transfer and detachment remain separate
release requirements. Before adding those features, qualify the current witness rules using
live extent changes, invalid creation, the preserved cursor on an active out-of-bounds throw,
and exhaustion before consulting a now invalid receiver.
Preserve the ECMAScript release denominator while those requirements are open.

## Alternatives

A separate Uint8Array Iterator brand would expose the wrong shared prototype and add a
distinct cursor and restore codec for state already represented by the Array Iterator.
A cached page or copied byte vector on the iterator would lose live alias updates or
introduce eager work at creation.
Adding only an alias to `Array.prototype.values` would allow wrong receivers and would
give the native TypedArray method the wrong function identity.
Bundling resizable and detached buffer support would require new buffer states, length-tracking
records, page truncation, more constructor and native methods, and independent qualification.
