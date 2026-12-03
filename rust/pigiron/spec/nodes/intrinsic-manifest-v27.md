---
id: intrinsic-manifest-v27
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-OBJECT-DESCRIPTORS
depends: [intrinsic-manifest-v26]
sources: [upstream:ecma262-object-descriptor-definition, upstream:ecma262-object-descriptor-reflection, upstream:ecma262-integrity, upstream:hardenedjs]
---

# Locked intrinsic manifest v27

## Contract

Profile 60 selects `locked-realm-bootstrap-v27` under both `60` and
`60+consumer-invoke-1`.
The leaf adds two canonical Object static methods to v26 and otherwise lifts
the complete predecessor graph.
The [Object descriptor contract](object-descriptor-guest-family.md) covers
guest execution, metering and checkpoint admission.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v27` at `gen/intrinsic-manifest-v27`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is `pigiron-intrinsic-manifest-v26` at
`../intrinsic-manifest-v26`.
Build a safe library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v26` refers to `pigiron_intrinsic_manifest_v26`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v26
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
pub const PROFILE: &str = "locked-realm-bootstrap-v27";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v26(id: v26::Id) -> Self;
    pub fn as_v26(self) -> Option<v26::Id>;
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
Its `Id` exposes `from_v25` and `as_v25` in place of the v27 lift and projection.
String and symbol descriptor queries search only the given object's own descriptors.
All returned references are to immutable manifest data.

## Requirements

- **INTRINSIC-OBJECT-DESCRIPTORS-ID-1** Enumerate exactly 231 distinct canonical
  intrinsic names in UTF-8 byte order.
  The new identity `Object.defineProperties` appears immediately before
  `Object.defineProperty`. The new identity `Object.getOwnPropertyDescriptors`
  appears between `Object.getOwnPropertyDescriptor` and
  `Object.getOwnPropertyNames`.
  They have distinct identities and no v26 antecedents.
  Preserve the inherited canonical name-backed wire representation.
  A new callable has the existing `07 11` prefix and its exact canonical UTF-8
  name in the successor tuple's Value codec.

- **INTRINSIC-OBJECT-DESCRIPTORS-LIFT-1** Lift all 229 v26 IDs injectively.
  The `from_v26` and `as_v26` methods are inverse for all inherited IDs.
  Preserve name, prototype, call, construct, extensibility and scalar slot.
  Preserve the exact order, keys, flags and values of all inherited own rows.
  Lift IDs in prototypes, data values and both accessor positions.
  Preserve shared identities and the absence of every optional slot.
  The Object constructor is the only inherited owner with augmented own rows.

- **INTRINSIC-OBJECT-DESCRIPTORS-SHAPE-1** Insert the frozen Object own String row
  `defineProperties` immediately before `defineProperty` and the frozen row
  `getOwnPropertyDescriptors` immediately after `getOwnPropertyDescriptor` and
  before `getOwnPropertyNames`.
  Each is a nonwritable, nonenumerable, nonconfigurable data descriptor
  referencing the corresponding native callable.
  Both callables have prototype `Function.prototype`, native call,
  absent construct, no scalar slot, and nonextensible shape.
  Each has exactly two own properties in order, `length` and `name`.
  Those properties are nonwritable, nonenumerable and nonconfigurable.
  Their values are as follows.

  | Callable | `length` Number bits | `name` String |
  | --- | --- | --- |
  | `Object.defineProperties` | `0x4000_0000_0000_0000` | `defineProperties` |
  | `Object.getOwnPropertyDescriptors` | `0x3ff0_0000_0000_0000` | `getOwnPropertyDescriptors` |

- **INTRINSIC-OBJECT-DESCRIPTORS-GLOBALS-1** Preserve all 31 v26 global recipes
  in exact order with unchanged names and flags.
  Lift static reference Values, and retain the two dynamic compartment recipes.
  Preserve the entire protected global predicate.
  Reexport all 13 well-known Symbol identities and their exact lookup functions
  with no new or removed Symbols.

- **INTRINSIC-OBJECT-DESCRIPTORS-QUERY-1** Use exact UTF-8 intrinsic and Symbol
  names, and exact UTF-16 code units for own String descriptor queries.
  Own queries do not resolve inherited descriptors.
  Prefixes, suffixes, an embedded NUL or BOM, case variations and invalid UTF-16
  miss unless exactly present.
  Return immutable manifest data.
  The new methods do not exist in v26.
  Neither method becomes an own property on `Object.prototype` or a global.
  The plural spelling does not alias its singular counterpart.

## Vectors

| Probe | Expected |
| --- | --- |
| Enumerate v26 and v27 names independently | 229 and 231, exact UTF-8 sort and only the two additions |
| Project every lifted ID and compare every own row and reference | Same ordered content excluding the two explicitly inserted rows, inverse lifting for inherited IDs, no projection for either new ID |
| Query the two new Object properties and each complete callable shape | Exact row position, flags, dispatch, parent, name, length, and absent construction and scalar slots |
| Compare former own relations and inherited aliases including Array/TypedArray `toString` | Their referents and aliases remain identical under the lift |
| Compare complete global recipes, Symbol enumeration and protected queries | Exact predecessor semantics |
| Probe new exact spellings and near misses on each owner and in v26 | Only exact registrations on the right owner under v27 |

Use independent enumeration of the predecessor and independent expected literals
for new rows.
Qualify semantic mutations for exhaustive enumeration, position, inverse lift,
frozen flags, wrong construct role, name/length, accidental alias, inherited
identity, and exact query or global drift.

## Decisions

Use the [profile 60 family admission](../decisions/object-descriptor-family-admission.md)
and the frozen attribute policy of [manifest v26](intrinsic-manifest-v26.md).

## Open questions

None.
