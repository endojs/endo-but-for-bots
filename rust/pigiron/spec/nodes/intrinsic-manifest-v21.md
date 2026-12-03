---
id: intrinsic-manifest-v21
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-ARRCB
depends: [intrinsic-manifest-v20]
sources: [upstream:ecma262-array-every, upstream:ecma262-array-filter, upstream:ecma262-array-some, upstream:ecma262-array-species-getter, upstream:ecma262-string-built-in-metadata, upstream:ecma262-integrity, upstream:hardenedjs]
---

# Locked intrinsic manifest v21

## Contract

The profile 49 VM uses the v21 graph. The leaf is a safe Rust crate with
the v20 declarations and shapes, except for the renamed lift and projection.

```rust
pub const PROFILE: &str = "locked-realm-bootstrap-v21";
impl Id {
    pub fn from_v20(id: v20::Id) -> Self;
    pub fn as_v20(self) -> Option<v20::Id>;
}
```

## Requirements

- **INTRINSIC-ARRCB-ID-1** The native profile 49 tuple selects
  `locked-realm-bootstrap-v21`. Lift all 212 v20 identities and preserve their
  canonical UTF-8 names, dispatch roles, scalar slots, extensibility, descriptors
  and reference edges except for the four additions below. Lift both accessor
  slots, data-value references, prototypes and static global recipes.
  Reserve all identities before resolving any edge and publish a complete graph.
  Enumerate exactly 216 canonical names in UTF-8 byte order. Retain the 30 global
  recipes, protected-name predicate and 13 symbols, including the existing species
  identity. `map` and `forEach` are existing identities and descriptors.
- **INTRINSIC-ARRCB-SHAPE-1** Add `Array.get [@@species]`,
  `Array.prototype.every`, `Array.prototype.filter` and `Array.prototype.some`.
  Each is a nonextensible native callable with absent construct, Function.prototype
  prototype, no scalar slot and two ordered own data properties, length and name.
  All attributes of these data properties are false. The getter has
  length bits `0x0000_0000_0000_0000` and name `get [Symbol.species]`.
  The methods have length bits `0x3ff0_0000_0000_0000` and names
  `every`, `filter` and `some` respectively. The new Array species descriptor
  is an own nonenumerable nonconfigurable accessor with this getter and absent
  setter. It returns exactly the actual receiver. Complete ordered Array own
  keys are length, name, prototype, isArray, Symbol.species. The three installed
  Array.prototype properties are data links to the new identities with all
  attributes false. Complete Array.prototype order is length, constructor,
  entries, every, filter, forEach, join, keys, map, pop, push, some, values,
  Symbol.iterator. Preserve the alias from Symbol.iterator to values.
- **INTRINSIC-ARRCB-API-1** Generate the safe Rust leaf
  `pigiron-intrinsic-manifest-v21` depending on v20. Mirror its public API,
  including reexports, with `Id::from_v20` and `Id::as_v20` as the lift and
  projection pair. Projection inverts the injective lift and returns None
  exactly for the four added identities. Lookup uses exact canonical UTF-8
  names. Own string lookup uses exact UTF-16, including ill-formed misses,
  and own symbol lookup uses the existing registered symbol identity. No
  ordinal, hash or address carries wire meaning.

## Vectors

Enumerate v20 independently and compare all retained identities, associated
rows, both optional accessor slots, prototypes, scalar slots, data links, exact
lookup, initial globals, symbol identities and protected queries.
Assert exact owner key orders, ordinal sequence in the installed Array span
from Array through ArrayBuffer, omitted setters, metadata, absent construction
and frozen flags with literals independently copied from this contract.
Probe own-only lookup, Symbol.species versus its descriptive String spelling,
and exact short/prefix/suffix/case/NUL/BOM/unpaired-surrogate misses.
Exercise grant and Value decoding under v20 and v21, both native entry paths,
two compartments, and canonical getter extraction through reflection.
Qualify standalone generated checks against the exact crate, keep withheld
adversarial checks separate, and mutate lookup, lift, accessor linkage,
descriptors, key order, and metadata. Record hashes and native toolchain,
then lock the leaf independently of runtime integration.

## Decisions

[Native admission decision](../decisions/array-callback-admission.md).

## Open questions

Independent leaf generation and qualification are pending.
