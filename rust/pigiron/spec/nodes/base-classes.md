---
id: base-classes
kind: behaviour
target: rust
world: closed
prefix: BASECLASS
depends: [uint8array-iteration]
sources: [upstream:ecma262-class-syntax, upstream:ecma262-class-evaluation, upstream:ecma262-class-call, upstream:ecma262-class-construct, upstream:ecma262-class-name, upstream:ecma262-class-super-reference]
---

# Public base classes

## Contract

The [ABI registry](../registries/script-base-class-abi.md) specifies profile 32.
The [qualification registry](../registries/base-classes-test262.md) specifies the official
selected cases and the release inventory.

## Requirements

- **BASECLASS-SCOPE-1** — Enforce strict class grammar and early errors.
  Track outer declaration initialization and the immutable inner class binding separately.
  Infer anonymous class names at the grammar's NamedEvaluation sites.
- **BASECLASS-ROLE-1** — Verify and preserve exact constructor and member roles from
  AOT entry through creation, retained companion validation and invocation.
  Reject normal class calls before parameter or guest body work.
- **BASECLASS-CREATE-1** — Form the standard prototype pair and descriptors.
  Evaluate and convert keys once in source order and preserve method and arrow homes.
- **BASECLASS-CONSTRUCT-1** — Use effective new target and ordinary receiver allocation.
  Implement explicit object return, primitive fallback, and default parameter-free entry.
- **BASECLASS-RESUME-1** — Suspend and restore private class formation state at the exact
  verified site and progress, including nested work, rejection and injected completion.
- **BASECLASS-STORE-1** — Authenticate admission, Code and persisted class authority.
  Validate support points during selected cold loads and before transfer publication.
- **BASECLASS-METER-1** — Debit deterministic bounded work before the associated operations
  and preserve staging, frontiers, output and prior tuples on rollback.
- **BASECLASS-QUAL-1** — Pass exact ABI, native fresh-SQLite, strict inventory, compatibility
  and native-to-browser parity suites in the prescribed order.

## Vectors

The ABI registry fixes wire examples, behavior and corruption vectors, and native
delivery, suspension and rollback checks. The qualification registry fixes Test262 cases.

## Decisions

[Public base class profile](../decisions/base-class-profile.md).

## Open questions

None for the admitted public base class slice.
