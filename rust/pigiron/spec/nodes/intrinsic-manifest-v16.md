---
id: intrinsic-manifest-v16
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V16
depends: [intrinsic-manifest-v15]
sources: [upstream:ecma262-reflect-object, upstream:ecma262-reflect-apply, upstream:ecma262-reflect-construct]
---

# Locked intrinsic manifest v16

## Contract

Lift v15 bijectively to `locked-realm-bootstrap-v16`.
Change the existing `Reflect` descriptor's own-key sequence to
`apply`, `construct`, `ownKeys`, `Symbol.toStringTag`.
The two new keys hold exact references to the corresponding canonical IDs below.
Each new key is a nonwritable, nonenumerable, nonconfigurable data property.
The v15 `Reflect` prototype, tag, dispatch and extensibility are inherited.
Every other v15 descriptor, global recipe, protected name, alias and symbol is inherited.

| Canonical ID | Prototype ID | Call role | Construct role | Ordered own data properties |
| --- | --- | --- | --- | --- |
| `Reflect.apply` | `Function.prototype` | Native | Absent | `length` = 3, `name` = "apply" |
| `Reflect.construct` | `Function.prototype` | Native | Absent | `length` = 2, `name` = "construct" |

Each new function is nonextensible, and its two own descriptors are nonwritable,
nonenumerable and nonconfigurable.
It has no own `prototype` key or scalar slot.
The new IDs are present in the canonical object enumeration and native name lookup.
The v15 `Reflect.ownKeys` ID, descriptor and dispatch remain intact.

### Rust contract

Use the [v15 interface](intrinsic-manifest-v15.md#rust-contract), its shared types and
revision-local identity-bearing types.
Set PROFILE to `locked-realm-bootstrap-v16`.

```rust
impl Id {
    pub fn from_v15(id: pigiron_intrinsic_manifest_v15::Id) -> Self { /* ... */ }
    pub fn as_v15(self) -> Option<pigiron_intrinsic_manifest_v15::Id> { /* ... */ }
}
```

Enumerate the byte-sorted merge of canonical IDs.
Use exact UTF-8 ID lookup, UTF-16 string key lookup and registered symbol identity.

## Requirements

- **INTRINSIC-V16-ID-1** — Round-trip every v15 identity. Exactly two IDs lack a v15 projection.
- **INTRINSIC-V16-SHAPE-1** — Expose precisely the two callable shapes and the two property
  edges with the stated order and locked descriptors. Preserve every other v15 descriptor.

## Vectors

| Requirement | Probe | Outcome |
| --- | --- | --- |
| INTRINSIC-V16-ID-1 | Enumerate and project all IDs. Look up both new IDs, case and near-name variants, and suffix NUL. | Only the two exact canonical names are added. |
| INTRINSIC-V16-SHAPE-1 | Compare all v15 shapes after lifting identities, then inspect Reflect and traverse both added edges. | Only the registered Reflect edges and functions differ. Both functions are distinct, frozen and nonconstructible. |

## Decisions

[Reflect call profile](../decisions/reflect-call-profile.md) selects v16.

## Open questions

None.
