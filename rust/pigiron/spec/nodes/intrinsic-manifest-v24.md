---
id: intrinsic-manifest-v24
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-FROM-CODE-POINT
depends: [intrinsic-manifest-v23]
sources: [upstream:ecma262-string-from-code-point, upstream:ecma262-string-built-in-metadata, upstream:ecma262-integrity, upstream:hardenedjs]
---

# Locked intrinsic manifest v24

## Contract

Native profile 55 selects `locked-realm-bootstrap-v24`.
The leaf adds one native callable and one property edge to the v23 graph.
It describes the fixed intrinsic shape.
The successor execution contract governs the method's behavior.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v24` at `gen/intrinsic-manifest-v24`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is the locked sibling package
`pigiron-intrinsic-manifest-v23` at `../intrinsic-manifest-v23`.
Build the safe Rust library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v23` refers to `pigiron_intrinsic_manifest_v23`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v23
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
pub const PROFILE: &str = "locked-realm-bootstrap-v24";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v23(id: v23::Id) -> Self;
    pub fn as_v23(self) -> Option<v23::Id>;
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
Its `Id` exposes `from_v22` and `as_v22` in place of the v24 lift and projection.
String and symbol descriptor queries search only the given object's own descriptors.
All returned references are to immutable manifest data.

## Requirements

- **INTRINSIC-FROM-CODE-POINT-ID-1** Enumerate exactly 220 canonical intrinsic names
  in UTF-8 byte order.
  Insert `String.fromCodePoint` immediately after `String.fromCharCode` and before
  `String.prototype`.
  Each name has one identity. The new identity has no v23 antecedent.
  Reserve identities before resolving edges and publish only the complete graph.
- **INTRINSIC-FROM-CODE-POINT-LIFT-1** Lift all 219 v23 intrinsic identities injectively.
  The `from_v23` and `as_v23` queries are inverse for those identities.
  `as_v23` returns None for the new identity.
  Preserve every lifted object's canonical name, call and construct roles, extensibility,
  scalar slot, prototype, descriptor flags and order of inherited own keys.
  Lift every referenced identity in a prototype, data value, getter or setter.
  Preserve the absence of each optional edge.
  The sole added own descriptor on a lifted object is the String owner edge below.
- **INTRINSIC-FROM-CODE-POINT-SHAPE-1** The new `String.fromCodePoint` identity
  has `Function.prototype` as prototype, native call, absent construct,
  no scalar slot and is nonextensible.
  Its complete ordered own keys are `length`, `name`.
  These are frozen data descriptors with values Number bits `0x3ff0_0000_0000_0000`
  and String `"fromCodePoint"`, respectively.
  The `String` constructor owns a frozen data descriptor `fromCodePoint`
  referring to the new identity.
  Its complete ordered own keys are `length`, `name`, `prototype`,
  `fromCharCode`, `fromCodePoint`.
  Each new frozen descriptor is nonwritable, nonenumerable and nonconfigurable.
  The callable has one owner edge and no alias or global recipe.
- **INTRINSIC-FROM-CODE-POINT-QUERY-1** Expose the safe Rust API as declared.
  Look up intrinsic names by exact UTF-8 spelling.
  Look up own string descriptors by exact UTF-16 code units and own symbol
  descriptors by the registered symbol identities.
  Queries do not walk the prototype chain.
  Malformed UTF-16 keys, case variations, prefixes and suffixes are misses
  unless they exactly equal a declared key.
  References returned by queries denote immutable manifest data.
  No ordinal, hash or address carries wire meaning.
- **INTRINSIC-FROM-CODE-POINT-GLOBALS-1** Preserve all 30 v23 initial global
  recipes in predecessor order, including flags and lifted static values.
  Preserve the protected-name predicate over all UTF-16 queries.
  Reexport all 13 v23 symbols and their exact-name queries with the same identities.

## Vectors

Compare an independent enumeration of all v23 names against the lifted v24 names,
and project each lifted identity back to v23.
Compare every lifted row and edge after omitting the new String owner descriptor.
Compare accessor slots separately, preserve the sealed descriptor order, and compare
the complete initial global recipes, registered symbols and protected-name results.
Test the new callable's scalar absence, owner, canonical-name neighbors, key order,
metadata and descriptors with independent literals.
Use own-only string and symbol checks and exact UTF-8 and UTF-16 misses with case,
NUL, suffix, prefix, BOM, high units and unpaired surrogate keys.
The new identity has no v23 projection and its canonical name is absent in v23.
Qualify independent checks and semantic mutations for the identity mapping, queries,
owner, key order, prototype and callable metadata before locking the leaf.

## Decisions

Extend the [v23 manifest](intrinsic-manifest-v23.md) with the method specified by
[ECMA-262 16th edition](../upstream/ecma262-string-from-code-point.md).
Apply the inherited locked descriptor policy.
The [String integration contract](string-from-code-point.md) owns guest execution,
profile enrollment, durable reference validation and replay.

## Open questions

None.
