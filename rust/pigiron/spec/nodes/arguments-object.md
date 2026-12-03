---
id: arguments-object
kind: behaviour
target: rust
world: closed
prefix: ARGUMENTS
depends: [reflect-call, intrinsic-manifest-v16, object-descriptors, closure-record]
sources: [upstream:ecma262-unmapped-arguments, upstream:ecma262-arguments-instantiation, upstream:ecma262-arguments-tag, upstream:ecma262-arguments-thrower, upstream:ecma262-arguments-ordinary, upstream:ses-arguments-permits]
---

# Ordinary strict arguments objects

## Contract

Profile 36 implements the ordinary unmapped arguments object in admitted strict Script.
It has one persistent identity and uses the existing ordinary descriptor operations.
The [execution registry](../registries/script-arguments-object.md) fixes the authenticated
profile row, private brand, initialization and work.
The [qualification registry](../registries/arguments-object-test262.md) fixes the native
witnesses and official inventory.

## Requirements

- **ARGUMENTS-BINDING-1** — At admitted strict function entry create and bind a fresh
  ordinary object from the actual argument list before formal initialization.
  Inherit lexical lookup for arrows and existing function entry points.
- **ARGUMENTS-SHAPE-1** — Install the specified own descriptors, key order, prototype and
  canonical aliases. Read and write of the restricted property throw ordinary guest TypeError.
- **ARGUMENTS-BRAND-1** — Persist the internal slot's presence in object metadata.
  Only the default Object.prototype.toString tag depends on it.
- **ARGUMENTS-METER-1** — Debit deterministic work before copying or staging and keep
  ordinary point locality and delivery rollback.
- **ARGUMENTS-COMPAT-1** — Gate the new semantics and record under the authenticated
  profile row and replay all predecessors under their own tuples.
- **ARGUMENTS-QUAL-1** — Obtain native language, cold transfer, point-work and official
  Test262 evidence before profile selection.

## Vectors

| Requirement | Probe | Outcome |
| --- | --- | --- |
| ARGUMENTS-BINDING-1 | Pass missing, explicit undefined and surplus values through default, rest and arrow witnesses. | The list reflects supplied values. The rest Array and formal cells remain independent. Arrows find the enclosing binding. |
| ARGUMENTS-SHAPE-1 | Reflect descriptors and keys, extract the thrower and iterator, then attempt mutation. | Exact attributes and aliases. Length and iterator are ordinary mutable properties, and both callee accessor operations throw. |
| ARGUMENTS-BRAND-1 | Compare a descriptor/prototype lookalike and a real object with modified keys and prototype after cold transfer. | The fallback tag is Arguments only for the real object. A String toStringTag overrides it on either object. |
| ARGUMENTS-METER-1 | Compare one-short and exact debits and bounded reads with small and large saved objects. | Incomplete construction rolls back. A point lookup or default brand check does bounded work independent of arity. |
| ARGUMENTS-COMPAT-1 | Reopen frozen profile 35 bytes and inject tag 1d or substitute profile 36 metadata. | Legacy bytes retain their observations and costs. Mismatched profiles or record tags fail before the affected execution. |
| ARGUMENTS-QUAL-1 | Run strict official inventory alongside the native direct and replay controls. | Evidence reports actual stages and applicability. Official and direct observations are kept independently. |

## Decisions

[Ordinary strict arguments profile](../decisions/arguments-object-profile.md).

## Open questions

Native Rust, SQLite and retained-profile results are recorded in the
[qualification registry](../registries/arguments-object-test262.md).
