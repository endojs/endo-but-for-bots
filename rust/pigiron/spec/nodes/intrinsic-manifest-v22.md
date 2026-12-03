---
id: intrinsic-manifest-v22
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-TA-SET
depends: [intrinsic-manifest-v21]
sources: [upstream:ecma262-typed-array-set, upstream:ecma262-string-built-in-metadata, upstream:ecma262-integrity, upstream:hardenedjs]
---

# Locked intrinsic manifest v22

## Contract

Native profile 51 selects `locked-realm-bootstrap-v22`.
The leaf adds one native callable and one property edge to the v21 graph.
It describes the fixed intrinsic shape.
The successor execution contract governs the method's behavior.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v22` at `gen/intrinsic-manifest-v22`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is the locked sibling package
`pigiron-intrinsic-manifest-v21` at `../intrinsic-manifest-v21`.
Build the safe Rust library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v21` refers to `pigiron_intrinsic_manifest_v21`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v21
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
pub const PROFILE: &str = "locked-realm-bootstrap-v22";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v21(id: v21::Id) -> Self;
    pub fn as_v21(self) -> Option<v21::Id>;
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
Its `Id` exposes `from_v20` and `as_v20` in place of the v22 lift and projection.
String and symbol descriptor queries search only the given object's own descriptors.
All returned references are to immutable manifest data.

## Requirements

- **INTRINSIC-TA-SET-ID-1** Lift all 216 v21 identities and preserve their canonical
  UTF-8 names, call and construct roles, extensibility, scalar slots, descriptor flags,
  ordered own keys and reference edges, with the single new owner edge specified below.
  Lift prototypes, data-value references, both optional accessor slots and static global recipes.
  Reserve all identities before resolving any edge and publish a complete graph.
  Enumerate exactly 217 canonical names in UTF-8 byte order, inserting
  `TypedArray.prototype.set` between `TypedArray.prototype.keys` and
  `TypedArray.prototype.subarray`.
  Preserve the v21 sequence of all 30 initial global recipes, including their flags
  and lifted values, together with the protected-name predicate and all 13 symbols.
- **INTRINSIC-TA-SET-SHAPE-1** Add `TypedArray.prototype.set` as a nonextensible object
  with native call, absent construct, `Function.prototype` prototype and no scalar slot.
  Its complete ordered own data properties are `length` and `name`, with length bits
  `0x3ff0_0000_0000_0000` and name `set`.
  Both properties are nonwritable, nonenumerable and nonconfigurable.
  The shared `TypedArray.prototype` owns the nonwritable, nonenumerable and nonconfigurable
  data property `set` referring to this identity.
  Its complete ordered own keys are `constructor`, `buffer`, `byteLength`, `byteOffset`,
  `entries`, `keys`, `length`, `set`, `subarray`, `values`, `Symbol.iterator`,
  `Symbol.toStringTag`.
  Preserve the alias from `Symbol.iterator` to `values`.
  `Uint8Array.prototype` inherits `set` through the existing prototype edge and retains
  exactly its own `constructor` and `BYTES_PER_ELEMENT` properties in that order.
  There is no additional canonical name, alias or global recipe for the method.
- **INTRINSIC-TA-SET-API-1** Generate the safe Rust leaf
  `pigiron-intrinsic-manifest-v22` depending on v21.
  Mirror the v21 public API and reexports with `Id::from_v21` and `Id::as_v21`
  as the lift and projection pair.
  Projection inverts the injective lift and returns None exactly for `TypedArray.prototype.set`.
  Lookup uses exact canonical UTF-8 names.
  Own string lookup uses exact UTF-16 keys, including ill-formed misses.
  Own symbol lookup uses the existing registered symbol identity.
  No ordinal, hash or address carries wire meaning.

## Vectors

Enumerate v21 independently and compare every lifted row and edge after removing the
one new owner property.
Compare both optional accessor slots, scalar slots, own property order, the complete
initial global recipe slice in predecessor order,
registered symbols and protected queries.
Assert the canonical-name neighbors, both owner key orders, the precise descriptor
and callable metadata, absent construction and frozen flags using independent literals.
Check own-only lookup on `Uint8Array.prototype`, retention of the iterator alias and exact
short, prefix, suffix, case, NUL, BOM and unpaired-surrogate misses.
Check canonical value lookup under v21 and v22, including rejection of the new identity
by the predecessor.
Qualify generated checks against the exact crate.
Keep withheld adversarial checks separate and mutate the lift, lookup, selected owner,
key order, prototype and descriptor metadata.
Record source hashes and toolchain, then lock the leaf independently of runtime integration.

## Decisions

This leaf extends the [locked v21 manifest](intrinsic-manifest-v21.md) with the method
specified in [ECMA-262 16th edition](../upstream/ecma262-typed-array-set.md).
The leaf preserves the established locked descriptor policy.

## Open questions

None.
