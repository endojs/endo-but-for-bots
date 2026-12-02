---
id: intrinsic-manifest-v13
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V13
depends: [intrinsic-manifest-v12]
sources: [upstream:ecma262-generator-objects, upstream:ecma262-generatorfunction-objects]
---

# Locked intrinsic manifest v13

## Contract

The Synchronous Generators profile selects `locked-realm-bootstrap-v13`.
Lift v12 bijectively, including descriptors, own-key order, prototypes, symbols,
dispatch, global recipes and protected names. Add the following six canonical IDs.
Every added object is nonextensible. Every new own descriptor is a data descriptor
with writable, enumerable and configurable false. The order shown is the own-key order.
No added intrinsic has a scalar slot.

| ID | Prototype ID | Call and construct roles | Own keys and values |
| --- | --- | --- | --- |
| `Generator.prototype` | `Iterator.prototype` | Absent, absent | constructor = GeneratorFunction.prototype, next = Generator.prototype.next, return = Generator.prototype.return, throw = Generator.prototype.throw, Symbol.toStringTag = "Generator" |
| `Generator.prototype.next` | `Function.prototype` | Native, absent | length = 1, name = "next" |
| `Generator.prototype.return` | `Function.prototype` | Native, absent | length = 1, name = "return" |
| `Generator.prototype.throw` | `Function.prototype` | Native, absent | length = 1, name = "throw" |
| `GeneratorFunction.prototype` | `Function.prototype` | Absent, absent | constructor = InertGeneratorFunction, prototype = Generator.prototype, Symbol.toStringTag = "GeneratorFunction" |
| `InertGeneratorFunction` | `InertFunction` | ThrowTypeError, ThrowTypeError | length = 1, name = "GeneratorFunction", prototype = GeneratorFunction.prototype |

The table uses `Generator.prototype` for ECMAScript's
`%GeneratorPrototype%`, also known as `%GeneratorFunction.prototype.prototype%`.
Only the table spelling is a canonical identity name.
All edges reach the referenced identities, including the inherited iterator identity
method. There is no additional own Symbol.iterator entry or global.
No prototype or intrinsic receiver carries a source generator brand.

## Rust contract

Use the [v12 Rust interface](intrinsic-manifest-v12.md#rust-contract), preserving the
shared types and using revision-local identity-bearing types.
Set PROFILE to `locked-realm-bootstrap-v13`. Provide an `Id::from_v12` lift and
`Id::as_v12` projection. Enumerate the byte-sorted merge of canonical IDs.
Canonical-name lookup compares exact UTF-8. Property lookup compares exact UTF-16
for strings or the exact registered well-known symbol identity.

## Requirements

- **INTRINSIC-V13-ID-1** Round-trip all predecessor identities across the bridge.
  The six new names have no predecessor view and have no additional lookup spelling.
- **INTRINSIC-V13-SHAPE-1** Expose the exact graph, descriptor and dispatch table
  above with no new global recipe or protected name. Resolve each edge to the
  same identity used by direct canonical lookup.

## Vectors

- **INTRINSIC-V13-ID-1** Compare the exact merged enumeration and predecessor
  projection. Compare property identity with canonical ID lookup after reopen and
  reject alternate spellings, wrong case, BOM, trailing NUL and added suffixes.
- **INTRINSIC-V13-SHAPE-1** Compare all six ordered own surfaces and test data
  flags, distinct methods, both inert dispatch paths and the inherited iterator method.
  Compare function prototype identity, the generator prototype alias reached through
  the function prototype, and both tag values. Run the checks in native and Wasm.

## Integration boundary

The [Synchronous Generators registry](../registries/script-generators.md) specifies
syntactic functions, guest dispatch, and checkpoint reference handling.

## Decisions

- [Locked realm capabilities](../decisions/realm-capabilities.md)
- [Synchronous generator profile choices](../decisions/synchronous-generator-profile.md)

## Open questions

None.
