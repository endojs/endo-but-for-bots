---
id: derived-classes-profile
kind: decision
target: rust
status: convention
affects: [DERIVEDCLASS-HERITAGE-1, DERIVEDCLASS-SUPER-1, DERIVEDCLASS-RECEIVER-1, DERIVEDCLASS-COMPAT-1, DERIVEDCLASS-NATIVE-1, DERIVEDCLASS-VERIFY-1, DERIVEDCLASS-METER-1, DERIVEDCLASS-QUAL-1, AOT-FORMAT-1, STORE-COMPATIBILITY-1]
sources: [upstream:ecma262-class-evaluation, upstream:ecma262-class-super-call, upstream:ecma262-class-this-binding, upstream:ecma262-class-construct]
---

# Public derived class profile

## Decision

Stage public heritage under profile 34 using the inherited wire 2 Script
envelope, with its own checkpoint format and Script work schedule.
Use exact checkpoint and work schedule suffixes for the retained delivery row.
Stage explicit and default derived roles together, using the profile 33
effective-target operation and a separate shared receiver binding.
Qualify the native execution and storage paths first.
Require a versioned ABI and scalar work schedule before runtime implementation,
and acceptance evidence before enabling the profile in the selector.

## Alternatives

A constructor can return an object without binding its receiver, and an escaped
arrow can initialize that binding after construction returns.
Returning a replacement receiver or copying a receiver snapshot into each
arrow cannot express this transition.
Patching prototypes on native results after construction can reveal the wrong
prototype during guest callbacks and can mutate an existing object when the
constructor returns one.
