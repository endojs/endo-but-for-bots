---
id: intrinsic-manifest-v25
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-ARRAY-STRING
depends: [intrinsic-manifest-v24]
sources: [upstream:ecma262-array-prototype-to-string, upstream:ecma262-typed-array-prototype-to-string, upstream:ecma262-typed-array-prototype-join, upstream:ecma262-integrity, upstream:hardenedjs]
---

# Locked intrinsic manifest v25

## Contract

Native profile 56 selects `locked-realm-bootstrap-v25`.
The leaf adds two native callables and three own property edges to the v24 graph.
It defines the fixed intrinsic shape and canonical callable identities.
The successor execution contract governs each method's behavior.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v25` at `gen/intrinsic-manifest-v25`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is the locked sibling package
`pigiron-intrinsic-manifest-v24` at `../intrinsic-manifest-v24`.
Build the safe Rust library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v24` refers to `pigiron_intrinsic_manifest_v24`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v24
with their original identities.
`Dispatch` has variants `Absent`, `Native` and `ThrowTypeError`.
`Key` has variants `String(&'static str)` and `Symbol(SymbolId)`.
`ScalarSlot` has variants `BooleanData(bool)` and `NumberData(u64)`.
These types implement `Clone`, `Copy`, `Debug`, `Eq` and `PartialEq`.
`SymbolId` also implements `Hash` and exposes `name(self) -> &'static str`.

Define an opaque revision-local `Id` implementing
`Clone`, `Copy`, `Debug`, `Eq`, `Hash` and `PartialEq`.
The six revision-local record and value types below implement
`Clone`, `Copy`, `Debug`, `Eq` and `PartialEq`.

```rust
pub const PROFILE: &str = "locked-realm-bootstrap-v25";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v24(id: v24::Id) -> Self;
    pub fn as_v24(self) -> Option<v24::Id>;
}

pub enum Value {
    Undefined,
    NumberBits(u64),
    String(&'static str),
    Object(Id),
    Symbol(SymbolId),
}

pub enum Property {
    Data { value: Value, writable: bool },
    Accessor { get: Option<Id>, set: Option<Id> },
}

pub struct OwnProperty {
    pub key: Key,
    pub enumerable: bool,
    pub configurable: bool,
    pub property: Property,
}

pub struct Object {
    pub prototype: Option<Id>,
    pub call: Dispatch,
    pub construct: Dispatch,
    pub extensible: bool,
    pub own: &'static [OwnProperty],
}

pub enum GlobalValue {
    Static(Value),
    CompartmentGlobal,
    CompartmentConstructor,
}

pub struct Global {
    pub name: &'static str,
    pub value: GlobalValue,
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
}

pub fn objects() -> &'static [Id];
pub fn intrinsic(name: &str) -> Option<Id>;
pub fn object(id: Id) -> &'static Object;
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty>;
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty>;
pub fn scalar_slot(id: Id) -> Option<ScalarSlot>;
pub fn initial_globals() -> &'static [Global];
pub fn is_protected(name: &[u16]) -> bool;

// The following two functions are reexports.
pub fn symbol(name: &str) -> Option<SymbolId>;
pub fn symbols() -> &'static [SymbolId];
```

The predecessor exposes the same record shapes and query signatures with its own
revision-local `Id`, `Value`, `Property`, `OwnProperty`, `Object`, `GlobalValue`
and `Global` types.
Its `Id` exposes `from_v23` and `as_v23` in place of the v25 lift and projection.
String and symbol descriptor queries search only the given object's own descriptors.
All returned references are to immutable manifest data.

## Requirements

- **INTRINSIC-ARRAY-STRING-ID-1** Enumerate exactly 222 canonical intrinsic names
  in UTF-8 byte order.
  The new names are `Array.prototype.toString` and `TypedArray.prototype.join`.
  The Array callable appears immediately before `Array.prototype.values`.
  The TypedArray callable appears immediately before `TypedArray.prototype.keys`.
  Each canonical name has one identity.
  The two new identities are distinct and have no v24 antecedents.
  Reserve identities before resolving edges and publish only the complete graph.
- **INTRINSIC-ARRAY-STRING-LIFT-1** Lift all 220 v24 intrinsic identities injectively.
  The `from_v24` and `as_v24` queries are inverse for those identities.
  Each lifted object's canonical name, call and construct roles, extensibility,
  scalar slot, prototype, descriptor flags and relative order of inherited own keys
  are preserved.
  Lift every referenced identity in a prototype, data value, getter or setter.
  Preserve absence of each optional edge.
  The only added own descriptors on lifted objects are the three edges below.
- **INTRINSIC-ARRAY-STRING-SHAPE-1** Both new callables have `Function.prototype`
  as prototype, native call, absent construct, no scalar slot and are nonextensible.
  Their complete ordered own keys are `length`, `name`.
  These are frozen data descriptors.
  For Array toString, the values are Number bits `0x0000_0000_0000_0000` and String
  `"toString"`.
  For TypedArray join, the values are Number bits `0x3ff0_0000_0000_0000` and String
  `"join"`.
  Each new frozen descriptor is nonwritable, nonenumerable and nonconfigurable.
  There are no new global recipes.
- **INTRINSIC-ARRAY-STRING-ALIAS-1** `Array.prototype` owns a frozen
  `toString` data property inserted immediately before its existing `values` key.
  Its value is the new Array toString callable.
  `TypedArray.prototype` owns a frozen `join` data property inserted immediately
  before its existing `keys` key.
  Its value is the new TypedArray join callable.
  `TypedArray.prototype` also owns a frozen `toString` data property inserted
  immediately before its existing `values` key.
  Its value is exactly the same Array toString callable exposed by the Array owner.
  The second owner edge does not create a canonical `TypedArray.prototype.toString`
  identity or a third callable.
- **INTRINSIC-ARRAY-STRING-QUERY-1** Expose the safe Rust API as declared.
  Look up intrinsic names by exact UTF-8 spelling.
  Look up own string descriptors by exact UTF-16 code units and own symbol
  descriptors by the registered symbol identities.
  Queries do not walk the prototype chain.
  Malformed UTF-16 keys, case variations, prefixes and suffixes are misses
  unless they exactly equal a declared key.
  References returned by queries denote immutable manifest data.
  No ordinal, hash or address carries wire meaning.
- **INTRINSIC-ARRAY-STRING-GLOBALS-1** Preserve all 30 v24 initial global
  recipes in predecessor order, including flags and lifted static values.
  Preserve the protected-name predicate over all UTF-16 queries.
  Reexport all 13 v24 symbols and their exact-name queries with the same identities.

## Vectors

Compare the canonical universe to an independent enumeration of the 220 v24 names
plus the two new names.
Use an independent expected order for new own keys before comparing every prior
descriptor, edge and flag on both changed owners and all unchanged objects.
Project each lifted identity back to v24, including the targets of data, prototype
and accessor edges, and verify the two new identities do not project.
Include the complete initial global recipes, registered symbols and protected-name results.

| Query or record | Expected |
| --- | --- |
| `Array.prototype.toString` | One canonical native, nonconstructible, nonextensible callable with Function.prototype, no scalar slot and frozen `length` 0 then `name` toString |
| `TypedArray.prototype.join` | A distinct canonical native, nonconstructible, nonextensible callable with Function.prototype, no scalar slot and frozen `length` 1 then `name` join |
| Own `toString` on Array.prototype and TypedArray.prototype | Two frozen descriptors with identical callable identities, each before its owner's `values` key |
| Own `join` on TypedArray.prototype | Frozen descriptor with the join callable identity before `keys` |
| Canonical name `TypedArray.prototype.toString` | Missing |
| Own `join` and `toString` on Uint8Array.prototype | Missing, even though both are inherited |
| New canonical names and owner descriptors queried in v24 | Missing |
| Otherwise matching UTF-8 names or UTF-16 keys with case variation, NUL, prefix, suffix or BOM | Missing |
| Otherwise matching UTF-16 keys with an added high code unit or unpaired surrogate | Missing |

Check both alias descriptor flags and callable identity separately.
Qualify independent checks and semantic mutations for the lifted graph and globals,
new callable metadata, exact queries, owner key order and alias identity before locking.

## Decisions

Extend the [v24 manifest](intrinsic-manifest-v24.md) with the methods described by
[Array toString](../upstream/ecma262-array-prototype-to-string.md),
[TypedArray toString](../upstream/ecma262-typed-array-prototype-to-string.md)
and [TypedArray join](../upstream/ecma262-typed-array-prototype-join.md).
Apply the inherited locked descriptor policy to the two new callables and all three owner edges.

## Open questions

None.
