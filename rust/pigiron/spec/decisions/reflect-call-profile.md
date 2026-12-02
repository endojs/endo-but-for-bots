---
id: reflect-call-profile
kind: decision
target: rust
status: convention
affects: [REFLECTCALL-APPLY-1, REFLECTCALL-CONSTRUCT-1, REFLECTCALL-LIST-1, REFLECTCALL-METER-1, REFLECTCALL-COMPAT-1, REFLECTCALL-QUAL-1, INTRINSIC-V16-ID-1, INTRINSIC-V16-SHAPE-1, AOT-FORMAT-1, STORE-COMPATIBILITY-1]
sources: [upstream:ecma262-reflect-apply, upstream:ecma262-reflect-construct, upstream:ecma262-reflect-create-list]
---

# Public Reflect call profile

## Decision

Stage both methods under profile 35 with manifest v16, wire 2 and a dedicated
checkpoint and work tuple, including the retained consumer delivery suffix.
Use the inherited call and construction dispatch after a shared array-like list read.
Keep native list state synchronous and charged within the originating delivery.
Use exact v15 manifest and v34 artifact and checkpoint interpretation for older lineages.
Keep the engine-free release selector unchanged and qualify native execution first.
The existing lockdown, runtime compilation, Proxy and proper-tail-call boundaries apply.

## Alternatives

Iterable spread inspects a different protocol and changes observable effects.
Reusing Function.prototype.apply at its public entry would accept absent and null lists.
Moving validation after list reads would run guest code on invalid targets.
Constructing with the target and replacing the result's prototype could expose the wrong
receiver to guest code and mutate an object result returned by the constructor.
