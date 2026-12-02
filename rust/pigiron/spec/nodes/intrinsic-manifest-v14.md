---
id: intrinsic-manifest-v14
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V14
depends: [intrinsic-manifest-v13]
sources: [upstream:ecma262-promise-combinators]
---

# Locked intrinsic manifest v14

## Contract

The Promise Combinators profile selects `locked-realm-bootstrap-v14`.
Lift v13 bijectively, including its global recipes, protected names, symbols, aliases,
prototypes, dispatch roles and descriptors. Extend the Promise constructor's ordered own keys
to `length`, `name`, `prototype`, `all`, `allSettled`, `any`, `reject`, `resolve`,
and the existing `Symbol.species` accessor. Both additions are data properties whose
writable, enumerable and configurable flags are false. Their values are the respective
distinct new identities in this table.

| ID | Prototype ID | Call and construct roles | Own keys and values |
| --- | --- | --- | --- |
| `Promise.allSettled` | `Function.prototype` | Native, absent | length = 1, name = "allSettled" |
| `Promise.any` | `Function.prototype` | Native, absent | length = 1, name = "any" |

Both functions are nonextensible. All their own descriptors are nonwritable, nonenumerable
and nonconfigurable data descriptors. Neither has a scalar slot.
The predecessor Promise prototype and species getter are unchanged.

### Rust contract

Use the [v13 Rust interface](intrinsic-manifest-v13.md#rust-contract), its shared types
and revision-local identity-bearing types. Set PROFILE to `locked-realm-bootstrap-v14`.

```rust
impl Id {
    pub fn from_v13(id: pigiron_intrinsic_manifest_v13::Id) -> Self { /* ... */ }
    pub fn as_v13(self) -> Option<pigiron_intrinsic_manifest_v13::Id> { /* ... */ }
}
```

Enumerate the byte-sorted merge of canonical IDs. Compare canonical names by exact UTF-8
and property keys by exact UTF-16 units or the exact registered symbol identity.

## Requirements

- **INTRINSIC-V14-ID-1** Round-trip every predecessor identity in both directions.
  The two new identities have no predecessor view or alternate name.
- **INTRINSIC-V14-SHAPE-1** Expose the exact ordered constructor surface, method
  descriptors, call and construct roles and closure of all edges specified above.
  Global recipes and protected names lift without additions.

## Vectors

| Requirement | Probe | Outcome |
| --- | --- | --- |
| INTRINSIC-V14-ID-1 | Insert Promise.allSettled and Promise.any into v13 enumeration by byte ordering, then project all IDs | Only these two fail projection. Their canonical lookup succeeds. Promise.allsettled, Promise.Any, an initial BOM and a trailing NUL fail lookup. |
| INTRINSIC-V14-SHAPE-1 | Query Promise and both new IDs, including direct lookup and ordinary property traversal | Both properties and direct lookups lead to the exact identities above, each with its specified own keys, prototype and roles. All predecessor descriptors and relative key order, including Symbol.species, are preserved. |

Run the same manifest vectors on native and Wasm. The
[Promise Combinators registry](../registries/script-promise-combinators.md) defines dispatch,
state and checkpoint reference admission.

## Decisions

- [Promise Combinators profile](../decisions/promise-combinator-profile.md)
- [Locked realm capabilities](../decisions/realm-capabilities.md)

## Open questions

None.
