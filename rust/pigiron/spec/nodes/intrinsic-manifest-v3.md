---
id: intrinsic-manifest-v3
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V3
depends: [intrinsic-manifest]
---

# Locked intrinsic manifest v3

## Contract

The Indexed Map profile selects `locked-realm-bootstrap-v3`.
Derive it from the complete [v2 manifest](./intrinsic-manifest.md) by applying
the replacement and addition rows below with the manifest's existing notation.
All other objects, prototypes, dispatch policies, globals, protected names and well-known
symbols follow v2.
Every canonical object is nonextensible.
Every own descriptor has enumerable and configurable false, and every data descriptor has
writable false.

| Identity | Prototype | Own descriptors in order |
| --- | --- | --- |
| Map.prototype | Object.prototype | constructor=Map, clear/0, delete/1, entries/0, forEach/1, get/1, has/1, keys/0, set/2, get size, values/0, @iterator=Map.prototype.entries, @toStringTag="Map" |
| MapIteratorPrototype | Iterator.prototype | next/0, @toStringTag="Map Iterator" |

The exact additions to the canonical name enumeration, in byte order, are
`Map.prototype.clear`, `Map.prototype.entries`, `Map.prototype.forEach`,
`Map.prototype.keys`, `Map.prototype.values`, `MapIteratorPrototype`, and
`MapIteratorPrototype.next`.
Each added function is Native call, Absent construct, and has prototype
`Function.prototype` and own length and name in that order.
Each function name is its property name and each length is zero except forEach, whose
length is one.
The two prototype objects have Absent call and construct.
The Map constructor, its prototype link, and the existing methods and accessor retain their
canonical names and descriptors.
`Map.prototype[Symbol.iterator]` is a descriptor for the existing
`Map.prototype.entries` identity.
The string `Map.prototype[@@iterator]` is absent from canonical lookup.
`MapIteratorPrototype` has no own constructor or iterator method.
It inherits the existing Iterator constructor accessor and iterator identity method.
Array and Map native next are distinct native functions with distinct brand checks.

The v3 view retains shared wire names and the identity of shared entries in its own graph.
Compare canonical names by exact UTF-8 for admission and keep the selected view through
descriptor lookup, dispatch and global installation.
The earlier manifests keep their own lookup and reject every v3-only name.
Names, graph edges and the complete ordered enumeration are the contract.
Rust representation is private.

## Rust contract

Use the existing generated `pigiron_intrinsic_manifest` dependency as the v2 authority.
Re-export its `Dispatch`, `Key` and `SymbolId` unchanged.
The remaining types are profile 7 types because their object edges can target v3 additions.
The public declarations omit function bodies.

```rust
pub use pigiron_intrinsic_manifest::{Dispatch, Key, SymbolId};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(/* private */);

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v2(id: pigiron_intrinsic_manifest::Id) -> Self;
    pub fn as_v2(self) -> Option<pigiron_intrinsic_manifest::Id>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    Undefined,
    NumberBits(u64),
    String(&'static str),
    Object(Id),
    Symbol(SymbolId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Property {
    Data { value: Value, writable: bool },
    Accessor { get: Option<Id>, set: Option<Id> },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnProperty {
    pub key: Key,
    pub enumerable: bool,
    pub configurable: bool,
    pub property: Property,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Object {
    pub prototype: Option<Id>,
    pub call: Dispatch,
    pub construct: Dispatch,
    pub extensible: bool,
    pub own: &'static [OwnProperty],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalValue {
    Static(Value),
    CompartmentGlobal,
    CompartmentConstructor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Global {
    pub name: &'static str,
    pub value: GlobalValue,
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
}

pub const PROFILE: &str = "locked-realm-bootstrap-v3";
pub fn objects() -> &'static [Id];
pub fn intrinsic(name: &str) -> Option<Id>;
pub fn object(id: Id) -> &'static Object;
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty>;
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty>;
pub fn symbols() -> &'static [SymbolId];
pub fn symbol(name: &str) -> Option<SymbolId>;
pub fn initial_globals() -> &'static [Global];
pub fn is_protected(name: &[u16]) -> bool;
```

## Requirements

- **INTRINSIC-V3-ID-1** — Enumerate the exact union of the shared and added names,
  once each, sorted by ASCII bytes.
  Lookup is exact and each name round-trips.
  Shared IDs equal the result of `Id::from_v2` for their exact names and
  `as_v2` recovers the original v2 ID.
  Added identities have no v2 ID.
  Descriptor references to the same object compare equal and hash identically,
  including the Map iterator alias and named entries method.
- **INTRINSIC-V3-SHAPE-1** — Provide the complete ordered own descriptors and prototype,
  call and construct metadata specified above.
  Compare own string keys by exact UTF-16 code units and own symbol keys by identity.
  Preserve own-key partition order.
  The lookup functions invoke no guest code, read no VM state and allocate no guest objects.
- **INTRINSIC-V3-CLOSED-1** — Preserve canonical graph closure and freezing.
  All prototype paths terminate at null and all descriptor references belong to v3.
  Every object and descriptor has the required locked flags.
- **INTRINSIC-V3-GLOBALS-1** — Preserve the exact ordered v2 global recipes, flags,
  protected names and symbol enumeration.
  Map and Iterator global recipes reference the same respective canonical objects as the
  corresponding constructor descriptors.
  Lookup protects each initial global plus eval and Function, using exact UTF-16 comparison.

## Vectors

- **INTRINSIC-V3-ID-1** — Derive exact v3 and v2 enumeration sets independently.
  Compare their difference to the seven names above, verify ASCII byte ordering and exact
  lookup round-trips, and check that neither view admits the alias spelling.
- **INTRINSIC-V3-SHAPE-1** — Compare the exact ordered own descriptors, flags, lengths,
  names and prototype paths of the two changed rows.
  Verify that the Map iterator alias and entries descriptor hold the exact same
  canonical function and that the iterator protocol method comes from Iterator.prototype.
- **INTRINSIC-V3-CLOSED-1** — Check the flags of all object and descriptor entries.
  Walk the prototype chains to null and verify that every reference stays in the
  admitted graph, including the cycle through Map.prototype.constructor.
- **INTRINSIC-V3-GLOBALS-1** — Compare the ordered global recipes, identity bridge,
  well-known symbols and protection against v2, including case-mismatched lookups and
  a query containing an unpaired surrogate.

## Integration boundary

The VM owns native dispatch, iterator slots, and the guest-level acceptance vectors in
the [Map traversal registry](../registries/script-map-iteration.md).
The [Indexed Map profile](../registries/script-map-profile.md) governs selection, guest work
and wire-level rejection.
The v2 manifest remains an independently verified dependency.

## Decisions

- [Indexed Map manifest compatibility](../decisions/map-manifest-compatibility.md)
  specifies the separate v3 view and identity bridge.

## Open questions

None for the manifest metadata.
