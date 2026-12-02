---
id: intrinsic-manifest-v12
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V12
depends: [intrinsic-manifest-v11]
---

# Locked intrinsic manifest v12

## Contract

The Set Composition profile selects `locked-realm-bootstrap-v12`.
Lift the full v11 graph bijectively. Preserve all scalar metadata, prototypes,
global recipes, protected names, symbols, aliases, descriptors and dispatch.
Extend only the Set.prototype surface with seven own data entries.
Each entry is a distinct nonextensible native callable with Function.prototype
as its prototype and absent construct dispatch and scalar slot.
Its only own keys in order are length and name, with values 1 and the
corresponding method name below. All data descriptors for the new properties
and new functions have writable, enumerable and configurable false.
Apply the existing [locked override decision].

| Own Set.prototype property | Canonical function identity |
| --- | --- |
| difference | Set.prototype.difference |
| intersection | Set.prototype.intersection |
| isDisjointFrom | Set.prototype.isDisjointFrom |
| isSubsetOf | Set.prototype.isSubsetOf |
| isSupersetOf | Set.prototype.isSupersetOf |
| symmetricDifference | Set.prototype.symmetricDifference |
| union | Set.prototype.union |

Use the [Set clause order]. The complete Set.prototype own string key order is
constructor, add, clear, delete, difference, entries, forEach, has, intersection,
isDisjointFrom, isSubsetOf, isSupersetOf, keys, size, symmetricDifference, union,
values. The own symbol keys remain Symbol.iterator and Symbol.toStringTag in
that order. Constructor/species and Set Iterator Prototype shapes remain v11.

## Rust contract

Use the [v11 Rust interface](intrinsic-manifest-v11.md#rust-contract).
Keep the shared Dispatch, Key, SymbolId and ScalarSlot types.
Use version-local Id and corresponding Id-carrying return types.
Set PROFILE to `locked-realm-bootstrap-v12`.
The immediate predecessor bridge is

```rust
impl Id {
    pub fn from_v11(id: pigiron_intrinsic_manifest_v11::Id) -> Self { /* ... */ }
    pub fn as_v11(self) -> Option<pigiron_intrinsic_manifest_v11::Id> { /* ... */ }
}
```

Keep the exact UTF-8 canonical and UTF-16 property lookup semantics.
Enumerate IDs in byte-sorted canonical-name order, including the seven additions.

## Requirements

- **INTRINSIC-V12-ID-1** Expose exactly the lifted IDs and seven new identities.
  Round-trip every lifted ID. No new ID has a predecessor view.
- **INTRINSIC-V12-SHAPE-1** Expose the ordered Set.prototype extension and exact
  function and property descriptors. Lift all other own surfaces, edges,
  native dispatch metadata, symbols and alias identities.
- **INTRINSIC-V12-GLOBALS-1** Lift the recipe and protected-name tables unchanged
  under the identity bridge. Keep the complete graph closed.

## Vectors

- **INTRINSIC-V12-ID-1** Enumerate and compare the byte-sorted merge.
  Verify bridge round trips and new identity rejection in v11. Probe
  capitalization, prefixes, trailing NUL, BOM and symbol spellings.
- **INTRINSIC-V12-SHAPE-1** Compare exact string and symbol orders and
  descriptors before and after lift. Verify all seven callable/nonconstructible
  functions, exact names and lengths, absent scalar slots and distinct IDs.
  Query native and Wasm. Preserve the size getter, species getter and the
  single values/keys/Symbol.iterator identity.
- **INTRINSIC-V12-GLOBALS-1** Compare each recipe and protected name in order.
  Check that all property and prototype edges close with matching dispatch and
  no host or guest lookups. Probe the unchanged Set global flags.

## Integration boundary

The [Set composition registry](../registries/script-set-composition.md) defines
dispatch, result and admission semantics.

## Decisions

- [Set composition snapshot and manifest](../decisions/set-composition-snapshot.md)

## Open questions

None.

[locked override decision]: ../decisions/prototype-overrides.md
[Set clause order]: https://262.ecma-international.org/16.0/#sec-properties-of-the-set-prototype-object
