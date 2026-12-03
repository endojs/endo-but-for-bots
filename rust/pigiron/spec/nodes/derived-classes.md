---
id: derived-classes
kind: behaviour
target: rust
world: closed
prefix: DERIVEDCLASS
depends: [base-classes, new-target]
sources: [upstream:ecma262-class-syntax, upstream:ecma262-class-evaluation, upstream:ecma262-class-construct, upstream:ecma262-class-super-call, upstream:ecma262-class-this-binding, upstream:ecma262-class-super-reference, upstream:ecma262-class-prototype, upstream:ecma262-class-bound-forwarding, upstream:ses-compartment-construction]
---

# Public derived classes

## Contract

The [semantic registry](../registries/script-derived-classes.md) stages public
heritage and derived construction for profile 34.
The [qualification registry](../registries/derived-classes-test262.md) fixes
independent observations and the native qualification boundary.

## Requirements

- **DERIVEDCLASS-HERITAGE-1** — Evaluate public heritage in the class lexical
  scope, form both live prototype chains, and preserve ordering and abrupt
  completion through class definition and suspension.
- **DERIVEDCLASS-SUPER-1** — Resolve SuperCall in the exact lexical constructor
  context and forward the effective new target and actual arguments.
- **DERIVEDCLASS-RECEIVER-1** — Share the activation's receiver binding with
  lexical arrows and enforce its one-time initialization and constructor
  completion semantics.
- **DERIVEDCLASS-NATIVE-1** — Apply each admitted native constructor's
  distinct-target algorithm with the proper observable order, prototype and
  internal brand.
- **DERIVEDCLASS-VERIFY-1** — Prove constructor, lexical capture and formation
  stages even in unreachable code and authenticate corresponding saved roles.
- **DERIVEDCLASS-RECOVER-1** — Resume bounded durable state and distinguish
  guest abrupt completion from failure with rollback of the delivery.
- **DERIVEDCLASS-COMPAT-1** — Admit only the registered lineage and preserve
  predecessor interpretation and storage bytes.
- **DERIVEDCLASS-METER-1** — Charge authorized work before execution and
  enforce inherited depth, argument, prototype, storage and fuel limits.
- **DERIVEDCLASS-QUAL-1** — Require native Script, storage, verifier and pinned
  Test262 evidence before declaring qualification.

## Vectors

The qualification registry fixes independent strict Script results, native
constructor order, lexical and durable state transitions, predecessor
controls, and an exact Test262 development inventory.

## Decisions

[Profile staging](../decisions/derived-classes-profile.md).

## Open questions

The native implementation and its qualification reports are recorded in the
[derived-class registry](../registries/derived-classes-test262.md).
Release-level Test262 coverage and browser parity are tracked separately.
