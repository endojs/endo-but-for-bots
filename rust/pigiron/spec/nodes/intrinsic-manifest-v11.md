---
id: intrinsic-manifest-v11
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V11
depends: [intrinsic-manifest-v10]
---

# Locked intrinsic manifest v11

## Contract

The Durable Set profile selects `locked-realm-bootstrap-v11`.
Lift the full v10 graph bijectively, preserving all descriptors, slots,
prototype edges, symbols, calls, constructs and relative global recipe order.
The Set recipe points to the shared Set constructor, between Reflect and
String in the recipe order. Reserve the exact protected name `Set`.
Use the inherited protected constructor global flags, all false.

| Object | Prototype | Call | Construct | Own string keys in order | Own symbol keys in order |
| --- | --- | --- | --- | --- | --- |
| Set | Function.prototype | Native | Native | length, name, prototype | Symbol.species |
| Set.prototype | Object.prototype | Absent | Absent | constructor, add, clear, delete, entries, forEach, has, keys, size, values | Symbol.iterator, Symbol.toStringTag |
| SetIteratorPrototype | Iterator.prototype | Absent | Absent | next | Symbol.toStringTag |

Every new object is nonextensible. All own data entries have writable,
enumerable and configurable false. Accessors have configurable and enumerable
false and an absent setter. This is the inherited locked [override decision].
Set.length is 0 and Set.name is "Set". The constructor and prototype links
point to the canonical objects. Set.prototype and SetIteratorPrototype have
no heap collection or iterator brand. All new IDs have no scalar slot.
The two toStringTag values are "Set" and "Set Iterator" respectively.
SetIteratorPrototype has no own constructor or iterator property.

| Canonical native function identity | Name | Length |
| --- | --- | --- |
| Set.get [@@species] | get [Symbol.species] | 0 |
| Set.prototype.add | add | 1 |
| Set.prototype.clear | clear | 0 |
| Set.prototype.delete | delete | 1 |
| Set.prototype.entries | entries | 0 |
| Set.prototype.forEach | forEach | 1 |
| Set.prototype.has | has | 1 |
| Set.prototype.get size | get size | 0 |
| Set.prototype.values | values | 0 |
| SetIteratorPrototype.next | next | 0 |

Each function in the table is a distinct native callable with no construct
dispatch, Function.prototype as prototype, and length and name as its only own
keys in that order. The species accessor uses the first identity, and the size
accessor uses Set.prototype.get size. Bind both keys and Symbol.iterator to
Set.prototype.values, with the same frozen descriptor flags as values.
Set.prototype.keys and Set.prototype[@@iterator] are absent canonical names.
The species accessor returns the receiver unchanged. The alias, descriptor
and name conventions follow the pinned Set clause and the established Promise
species and Map size canonical spellings.

The seven ES2025 composition properties are absent from this manifest.
No own descriptor exists for a string spelling of a symbol property.

## Rust contract

Use the [v10 Rust interface](intrinsic-manifest-v10.md#rust-contract), including
ScalarSlot and scalar_slot. Keep its shared Dispatch, Key, SymbolId and
ScalarSlot types. Version types carrying Id. Replace the identity bridge with
`from_v10` and `as_v10` with their predecessor direction and behavior.
Keep the same query semantics and exact UTF-8 canonical and UTF-16 property
lookup. Set PROFILE to `locked-realm-bootstrap-v11`.

## Requirements

- **INTRINSIC-V11-ID-1** Expose the exact byte-sorted merge of v10 with the thirteen
  exact new identities, exact-name lookup and the v10 bridge.
- **INTRINSIC-V11-SHAPE-1** Expose the complete own surfaces, prototype edges,
  native dispatch, alias identity and descriptor flags defined above. Preserve v10
  scalar metadata and symbol identity through the lift.
- **INTRINSIC-V11-GLOBALS-1** Lift the recipes and protected names with the one
  Set addition. All edges close without looking up a guest object or host service.

## Vectors

- **INTRINSIC-V11-ID-1** Enumerate and round-trip every ID. Check old view rejection
  and bridge completeness. Probe capitalization, trailing NUL, BOM and prefix
  near misses and the absence of canonical identities for the two aliases.
- **INTRINSIC-V11-SHAPE-1** Compare full own keys and exact descriptors. Verify
  identity of values, keys and Symbol.iterator and distinct entries. Check the
  ordered species and tag symbol descriptors, get size and get species names,
  getters without setters, missing composition descriptors and independent
  Set/Map iterator next identities. Probe exact UTF-16 and symbol lookup.
- **INTRINSIC-V11-GLOBALS-1** Compare all old recipes and protected names after
  lifting. Check Set flags, constructor identity and relative recipe order.
  Validate closure under native and Wasm queries.

## Integration boundary

The [durable Set registry](../registries/script-durable-set.md) specifies dispatch,
persistence and admission.

## Decisions

- [Durable Set storage and manifest](../decisions/durable-set-storage.md)

## Open questions

None.

[override decision]: ../decisions/prototype-overrides.md
