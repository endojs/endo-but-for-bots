---
id: intrinsic-manifest-v15
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V15
depends: [intrinsic-manifest-v14]
sources: [upstream:ecma262-typed-iterator-entry, upstream:ecma262-typed-iterator-keys, upstream:ecma262-typed-iterator-values, upstream:ecma262-typed-iterator-alias]
---

# Locked intrinsic manifest v15

## Contract

The Uint8Array Iteration profile selects `locked-realm-bootstrap-v15`.
Lift v14 identities bijectively, including its global recipes, protected names, symbols,
aliases, prototypes and dispatch roles.
Extend `TypedArray.prototype` to the following exact own-key order:
`constructor`, `buffer`, `byteLength`, `byteOffset`, `entries`, `keys`, `length`,
`subarray`, `values`, `Symbol.iterator`, `Symbol.toStringTag`.
The new properties are nonwritable, nonenumerable and nonconfigurable data properties.
The two iterator property values `values` and `Symbol.iterator` are the same identity.

| ID | Prototype ID | Call and construct roles | Ordered own keys and values |
| --- | --- | --- | --- |
| `TypedArray.prototype.entries` | `Function.prototype` | Native, absent | length = 0, name = "entries" |
| `TypedArray.prototype.keys` | `Function.prototype` | Native, absent | length = 0, name = "keys" |
| `TypedArray.prototype.values` | `Function.prototype` | Native, absent | length = 0, name = "values" |

The functions are nonextensible and their own descriptors are nonwritable,
nonenumerable and nonconfigurable data descriptors.
They have no scalar slot or own `prototype` property.
`Uint8Array.prototype` inherits the methods via its existing prototype edge.
It receives no new own property.
The existing Array methods and `ArrayIteratorPrototype` retain their identities
and descriptors.
There is no additional native name for the symbol alias and no new global recipe.

### Rust contract

Use the [v14 Rust interface](intrinsic-manifest-v14.md#rust-contract), its shared types,
and revision-local identity-bearing types.
Set PROFILE to `locked-realm-bootstrap-v15`.

```rust
impl Id {
    pub fn from_v14(id: pigiron_intrinsic_manifest_v14::Id) -> Self { /* ... */ }
    pub fn as_v14(self) -> Option<pigiron_intrinsic_manifest_v14::Id> { /* ... */ }
}
```

Enumerate the byte-sorted merge of canonical IDs and use exact UTF-8 ID lookup,
UTF-16 property key lookup and registered symbol identity.

## Requirements

- **INTRINSIC-V15-ID-1** Round-trip every v14 identity in both directions.
  Exactly three added canonical IDs lack a v14 projection.
- **INTRINSIC-V15-SHAPE-1** Expose precisely the new callable shapes and their four
  property edges with exact order and locked descriptors.
  Preserve all predecessor IDs, descriptors and relative own-key order.

## Vectors

| Requirement | Probe | Outcome |
| --- | --- | --- |
| INTRINSIC-V15-ID-1 | Enumerate all IDs, project them to v14 and look up exact spellings independently. Include case changes, suffix NUL, prefix BOM and the symbol spelling as invalid ID probes. | Only the three names in the table have no predecessor projection. An alias edge does not add an identity or a spelling accepted by ID lookup. |
| INTRINSIC-V15-SHAPE-1 | Inspect the abstract and the concrete prototypes, then traverse the alias and all callable edges with exact descriptors and roles. | The own keys and inherited receiver-visible values match the contract. All new functions are frozen and distinct, and the alias is exact. No Array method identity equals its TypedArray counterpart. |

## Decisions

- [Uint8Array iterator profile](../decisions/uint8array-iteration-profile.md)
  selects v15 and preserves all historical manifests.

## Open questions

None.
