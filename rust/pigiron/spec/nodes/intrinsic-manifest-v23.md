---
id: intrinsic-manifest-v23
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-ARRAY-REDUCTION
depends: [intrinsic-manifest-v22]
sources: [upstream:ecma262-array-reduction, upstream:ecma262-string-built-in-metadata, upstream:ecma262-integrity, upstream:hardenedjs]
---

# Locked intrinsic manifest v23

## Contract

Native profile 53 selects `locked-realm-bootstrap-v23`.
The leaf adds two native callables and two property edges to the v22 graph.
It describes the fixed intrinsic shape.
The successor execution contract governs the methods' behavior.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v23` at `gen/intrinsic-manifest-v23`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is the locked sibling package
`pigiron-intrinsic-manifest-v22` at `../intrinsic-manifest-v22`.
Build the safe Rust library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v22` refers to `pigiron_intrinsic_manifest_v22`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v22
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
pub const PROFILE: &str = "locked-realm-bootstrap-v23";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v22(id: v22::Id) -> Self;
    pub fn as_v22(self) -> Option<v22::Id>;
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
Its `Id` exposes `from_v21` and `as_v21` in place of the v23 lift and projection.
String and symbol descriptor queries search only the given object's own descriptors.
All returned references are to immutable manifest data.

## Requirements

- **INTRINSIC-ARRAY-REDUCTION-ID-1** Lift all 217 v22 identities and preserve their
  canonical UTF-8 names, call and construct roles, extensibility, scalar slots, descriptor
  flags, ordered own keys and reference edges, with the two new owner edges specified below.
  Lift prototypes, data-value references, both optional accessor slots and static global
  recipes. Reserve all identities before resolving edges and publish a complete graph.
  Enumerate exactly 219 canonical names in UTF-8 byte order, inserting
  `Array.prototype.reduce` and `Array.prototype.reduceRight` in that order between
  `Array.prototype.push` and `Array.prototype.some`.
  Preserve the v22 sequence of all 30 initial global recipes, their flags and lifted
  values, together with the protected-name predicate and all 13 symbols.
- **INTRINSIC-ARRAY-REDUCTION-SHAPE-1** Add distinct `Array.prototype.reduce` and
  `Array.prototype.reduceRight` identities.
  Each is nonextensible, has native call, absent construct, a `Function.prototype`
  prototype and no scalar slot.
  Each owns exactly the data properties `length` and `name` in that order.
  Both length values have bits `0x3ff0_0000_0000_0000`, and the names are `reduce`
  and `reduceRight` respectively.
  All four descriptors are nonwritable, nonenumerable and nonconfigurable.
  `Array.prototype` owns the nonwritable, nonenumerable and nonconfigurable data
  properties `reduce` and `reduceRight`, each referring to its corresponding identity.
  Its complete ordered own keys are `length`, `constructor`, `entries`, `every`,
  `filter`, `forEach`, `join`, `keys`, `map`, `pop`, `push`, `reduce`,
  `reduceRight`, `some`, `values`, `Symbol.iterator`.
  Preserve the alias from `Symbol.iterator` to `values`.
  Neither method has another owner, alias or global recipe in the manifest.
- **INTRINSIC-ARRAY-REDUCTION-API-1** Generate the safe Rust leaf
  `pigiron-intrinsic-manifest-v23` depending on v22.
  Mirror the v22 public API and reexports with `Id::from_v22` and `Id::as_v22`
  as the lift and projection pair.
  Projection inverts the injective lift and returns None exactly for the two added
  identities. Lookup uses exact canonical UTF-8 names.
  Own string lookup uses exact UTF-16 keys, including ill-formed misses.
  Own symbol lookup uses the existing registered symbol identity.
  No ordinal, hash or address carries wire meaning.

## Vectors

Enumerate v22 independently and compare every lifted row and edge after removing
the two new owner properties.
Compare both optional accessor slots, scalar slots, own property order, the complete
initial global recipe slice in predecessor order, registered symbols and protected queries.
Check the canonical-name neighbors, complete owner and callable key order, exact
descriptors and separate callable metadata, absent construction and locked flags
using independent literals.
Check own-only string and symbol lookup, retention of the iterator alias and exact
short, prefix, suffix, case, NUL, BOM, high-byte and unpaired-surrogate misses.
Check canonical value lookup under both revisions, including rejection of each new
identity by the predecessor.
Qualify independent checks against the exact crate.
Mutate identity mapping, lookup, owner placement, key order, prototype and descriptor
metadata. Record source hashes and toolchain and lock the leaf independently of
runtime integration.

## Decisions

This leaf extends the [locked v22 manifest](intrinsic-manifest-v22.md) with the methods
specified in [ECMA-262 16th edition](../upstream/ecma262-array-reduction.md).
The leaf preserves the established locked descriptor policy.

## Open questions

None.
