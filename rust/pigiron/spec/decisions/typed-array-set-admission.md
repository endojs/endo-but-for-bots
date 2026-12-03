---
id: typed-array-set-admission
kind: decision
target: rust
status: convention
affects: [typed-array-set, intrinsic-manifest-v22]
sources: [upstream:ecma262-typed-array-set, upstream:ecma262-typed-array-set-from-typed-array, upstream:ecma262-typed-array-set-from-array-like, upstream:ecma262-string-built-in-metadata, upstream:ecma262-integrity]
---

# Stage native Uint8Array set

## Decision

Use the candidate [native tuple](../registries/script-typed-array-set.md) and
[locked manifest v22](../nodes/intrinsic-manifest-v22.md) for the new method.
Keep the ECMAScript call order and completion rules for the admitted Uint8Array
and array-like source domains.
Apply the existing byte-range tariff to typed copies and the inherited
array-like Get, conversion and indexed work schedule to live writes.
Use bounded page work and the existing delivery overlay, callable reference,
and exact checkpoint transfer contracts.
This engineering convention stages native development within the existing profile
and manifest policy. Released profiles, their budgets, and host eligibility stay
as already admitted. Native and browser release qualification keep their
existing gates.

## Alternatives

Adding the identity to a retained manifest would alter its frozen property graph
and which references its authenticated checkpoints accept.
Collecting array-like values before conversion would change observable Get and
write order. A full same-buffer byte snapshot would increase memory with the
copied span when fixed-buffer overlap can be handled in bounded page scratch.
