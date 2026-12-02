---
id: new-target-profile
kind: decision
target: rust
status: convention
affects: [LANG-PROFILE-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, METER-SCHEDULE-1, NEWTARGET-GRAMMAR-1, NEWTARGET-DISPATCH-1, NEWTARGET-CAPTURE-1, NEWTARGET-VERIFY-1, NEWTARGET-STORE-1, NEWTARGET-METER-1, NEWTARGET-QUAL-1]
sources: [upstream:ecma262-new-target-meta, upstream:ecma262-new-target-environment, upstream:ecma262-class-construct, upstream:ecma262-class-bound-forwarding]
---

# Lexical new.target profile

## Decision

Assign profile 33, wire 2, base checkpoint format `33` and schedule
`pigiron-script-work-33` with the unchanged `locked-realm-bootstrap-v15` manifest.
The retained consumer tuple uses checkpoint format `33+consumer-invoke-1` and delivery
schedule `pigiron-script-work-33+consumer-invoke-1`.
The [registry](../registries/script-new-target.md) defines both canonical rows.
Qualify lexical target identity for the existing construction forms before admitting
derived constructor bodies and their mutable receiver binding.
Use a direct activation slot and an immutable companion owned by each arrow whose
verified code can load or forward the slot.
Restore the slot from the exact owning callable on suspension resume, without a new
frame payload.

## Alternatives

Capturing a mutable environment cell would require more durable identity and mutation
validation for the immutable target.
Capturing all targets would stage a new point even for arrows that never observe or
forward the value.
Combining this row with class heritage would couple effective-target transport to the
separate receiver and class formation state transitions.
