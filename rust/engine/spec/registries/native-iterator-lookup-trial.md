---
id: native-iterator-lookup-trial
kind: registry
target: rust
depends: [native-array-item-attributes, native-delivery-accounting]
affects: [IH-ARR-SOURCE-1, IH-ACC-PROFILE-1, IH-ACC-RECEIPT-1, IH-DLV-WORK-1, IH-DLV-ROLLBACK-1]
---

# Checked ordinary iterator method lookup

The [prototype-depth experiment](../../targets/native/evidence/m3/iterator-depth/README.md)
observed the same receipt for 2 and 514 owners during a fallback lookup of `next`.
The longer lookup performed 1,546 slot reads without a delivery meter check.
Use a fresh combined catalog identified by `IH-M3-S1-T1-D2`.
It inherits the [D1 selection and capture rules](native-combined-discovery-trial.md),
S1 Array sort and T1 TypedArray sort. Bind all four definitions to its identity.

## Scope and price

When constructing a TypedArray from an object through the iterable fallback, price the
ordinary part of the source's `@@iterator` lookup and the resulting iterator's single
`next` lookup. The same rules apply when a guest getter or method starts another such
construction. Other property reads by guest code use their own normal execution rules.
The direct optimized capture, static `TypedArray.from` and iteration-result property
reads retain their existing selection and charges.

For each non-null owner in the ordinary lookup, settle 16,384 raw and check interruption
before reading its named chain. Settle 16,384 raw and check interruption before reading
each raw named slot, including internal slots and the first matching property ID.
End that owner's scan at its first match or at the end of the chain.
A null terminator costs zero. Read the chain once and resolve the descriptor from the
selected slot. Cache warmth and backing-store layout have no effect on the charge.
An early hit skips the remainder of that owner's chain and all later owners.
On a miss preserve the established exotic own-property behavior for the requested key,
then continue through the prototype if needed.

Pass the original receiver to the chosen getter and iterator method.
Preserve receiver, binding, trap order and current dispatch metering when a Proxy or
an active iterator Proxy context takes over the read.
D2 adds no ordinary-traversal charge inside the delegated operation.
Internal dispatch polls or guest work already incurred retain their ordinary charges.
An exhausted budget or interrupted traversal stops before the unpaid work or any following
getter invocation. Use the existing native rollback and private replay contract.

## Evidence

Hold output fixed while changing prototype depth and named-slot count independently.
Compare D1 and D2 on the same guest and check the expected raw delta per additional owner
or examined slot. Cover early hits, misses, receiver-sensitive accessors, nested conversion,
delegation, interruption, exact and one-short fuel, cold reopen and private replay.
Check the direct capture path and an unrelated iterator operation as controls.
Pricing delegated Proxy continuations and pending intrinsic installation remains open.
