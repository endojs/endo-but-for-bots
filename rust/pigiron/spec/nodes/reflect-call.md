---
id: reflect-call
kind: behaviour
target: rust
world: closed
prefix: REFLECTCALL
depends: [derived-classes, new-target, intrinsic-manifest-v16]
sources: [upstream:ecma262-reflect-apply, upstream:ecma262-reflect-construct, upstream:ecma262-reflect-create-list, upstream:ecma262-reflect-array-like-length, upstream:ecma262-reflect-to-length, upstream:ecma262-reflect-roles, upstream:ecma262-class-construct, upstream:ecma262-class-bound-forwarding, upstream:ses-compartment-construction]
---

# Public Reflect call and construction

## Contract

Profile 35 exposes the locked `Reflect.apply` and `Reflect.construct` methods.
The [execution registry](../registries/script-reflect-call.md) defines dispatch,
resource accounting and the compatibility tuple.
The [qualification registry](../registries/reflect-call-test262.md) records native
oracles and the pinned official inventory.

## Requirements

- **REFLECTCALL-APPLY-1** — Check the callable role before reading the list, then
  forward the receiver and completed list through ordinary call.
- **REFLECTCALL-CONSTRUCT-1** — Check the target and any explicitly supplied new target
  before reading the list, then preserve effective-target and ordinary constructor semantics.
- **REFLECTCALL-LIST-1** — Observe object validation, length lookup and coercion, indexed
  Get order, exact arguments and abrupt completion.
- **REFLECTCALL-METER-1** — Bound synchronous scratch and reentry, debit deterministic
  work before execution, and roll back failed deliveries.
- **REFLECTCALL-COMPAT-1** — Admit only registered tuples and preserve v34 identity,
  wire, records and work. Use existing native identifiers and saved roles.
- **REFLECTCALL-QUAL-1** — Require native Script, storage, manifest and pinned Test262
  evidence before declaring qualification.

## Vectors

The qualification registry fixes native ordering, role and constructor witnesses,
bounded work, recovery and independent predecessor controls.

## Decisions

[Reflect call profile](../decisions/reflect-call-profile.md).

## Open questions

The native adapter and retained predecessor passed the documented profile qualification.
See the [native results](../registries/reflect-call-test262.md).
