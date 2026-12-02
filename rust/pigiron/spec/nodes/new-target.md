---
id: new-target
kind: behaviour
target: rust
world: closed
prefix: NEWTARGET
depends: [base-classes]
sources: [upstream:ecma262-new-target-syntax, upstream:ecma262-new-target-native, upstream:ecma262-new-target-meta, upstream:ecma262-new-target-script, upstream:ecma262-new-target-arrows, upstream:ecma262-new-target-environment, upstream:ecma262-class-call, upstream:ecma262-class-construct, upstream:ecma262-class-prototype, upstream:ecma262-class-bound-forwarding]
---

# Lexical new.target

## Contract

The [registry](../registries/script-new-target.md) fixes the profile 33 Script
semantics, wire encoding, durable state, tariffs and acceptance vectors.

## Requirements

- **NEWTARGET-GRAMMAR-1** — Admit the MetaProperty under the correct lexical grammar
  with strict early errors and unchanged independent syntax gates.
- **NEWTARGET-DISPATCH-1** — Initialize each function's context before parameters and
  preserve effective target identity through the existing constructible paths.
- **NEWTARGET-CAPTURE-1** — Preserve lexical target identity through nested arrows,
  escaping closures and suspension without scope searches or guest lookup.
- **NEWTARGET-VERIFY-1** — Check exact profile, artifact, entry and lexical creation
  roles, including unreachable loads and transitive forwarding.
- **NEWTARGET-STORE-1** — Validate bounded owners and references during cold dispatch,
  resume and explicit transfer. Preserve historical rows and codec identity.
- **NEWTARGET-METER-1** — Charge deterministic work before execution or storage and
  preserve transactional rollback boundaries on engine failure.
- **NEWTARGET-QUAL-1** — Require native Rust acceptance, SQLite replay and exact
  predecessor controls before Wasm and IndexedDB parity.

## Vectors

The registry fixes canonical envelope and companion bytes, direct Script witnesses,
and native wire, storage, fuel and compatibility checks.

## Decisions

[Lexical new.target profile](../decisions/new-target-profile.md).

## Open questions

None for the admitted lexical target slice.
