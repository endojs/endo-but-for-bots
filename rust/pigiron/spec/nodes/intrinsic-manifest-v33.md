---
id: intrinsic-manifest-v33
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-WEAK
depends: [intrinsic-manifest-v32]
sources: [upstream:ecma262-weakmap, upstream:ecma262-weakset, upstream:hardenedjs]
---

# Locked intrinsic manifest v33

## Contract

Expose the immutable successor to the locked v32 manifest for WeakMap and WeakSet.
The unit describes the intrinsic graph and initial-global recipes for trusted Rust callers.
It can be queried independently of guest execution, engine initialization, or a store.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v33` at `gen/intrinsic-manifest-v33`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is `pigiron-intrinsic-manifest-v32` at
`../intrinsic-manifest-v32`.
Build a safe library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v32` refers to `pigiron_intrinsic_manifest_v32`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v32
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
pub const PROFILE: &str = "locked-realm-bootstrap-v33";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v32(id: v32::Id) -> Self;
    pub fn as_v32(self) -> Option<v32::Id>;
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

The predecessor has the same query surface and record shapes, with its own revision-local
types and conversions to v31.
The shared symbol and key types and symbol functions retain their v32 Rust identities.
Returned references expose immutable metadata with process lifetime.
Reference addresses and the initialization strategy are outside the standalone contract.

### Added records

| Canonical ID | Prototype | Call | Construct | Own keys in order | Length |
| --- | --- | --- | --- | --- | --- |
| WeakMap | Function.prototype | Native | Native | length, name, prototype | 0 |
| WeakMap.prototype | Object.prototype | Absent | Absent | constructor, delete, get, has, set, Symbol.toStringTag | — |
| WeakMap.prototype.delete | Function.prototype | Native | Absent | length, name | 1 |
| WeakMap.prototype.get | Function.prototype | Native | Absent | length, name | 1 |
| WeakMap.prototype.has | Function.prototype | Native | Absent | length, name | 1 |
| WeakMap.prototype.set | Function.prototype | Native | Absent | length, name | 2 |
| WeakSet | Function.prototype | Native | Native | length, name, prototype | 0 |
| WeakSet.prototype | Object.prototype | Absent | Absent | constructor, add, delete, has, Symbol.toStringTag | — |
| WeakSet.prototype.add | Function.prototype | Native | Absent | length, name | 1 |
| WeakSet.prototype.delete | Function.prototype | Native | Absent | length, name | 1 |
| WeakSet.prototype.has | Function.prototype | Native | Absent | length, name | 1 |

## Requirements

- **INTRINSIC-WEAK-IDS-1** Return the byte-sorted union of the 258 v32 IDs and the
  eleven IDs in the table below. Canonical lookup uses their exact spellings.
  The inherited lift and projection are inverse and preserve names. Each of the
  eleven additions has no v32 projection.
- **INTRINSIC-WEAK-LIFT-1** Lift every inherited ID in prototype, descriptor,
  accessor, and global recipe fields. Preserve all v32 record metadata, own
  order, scalar slots, Symbol identities and enumeration, and relative global order.
- **INTRINSIC-WEAK-SHAPE-1** All eleven additions are nonextensible, have no
  scalar slot and have only the own data rows listed below in the given order.
  Every row has writable, enumerable and configurable false. Every length row
  is binary64 NumberBits for the table's integer. Every name row is a String
  containing the unqualified constructor or method name. Each constructor's
  prototype row and its prototype's constructor row are matching Object
  references. Prototype method rows are Object references to the same-named table
  IDs, and each final Symbol row is the String naming the constructor.
  String keys named `toStringTag` or `@@toStringTag` have no row.

- **INTRINSIC-WEAK-GLOBALS-1** Append WeakMap and WeakSet, in that order, to
  the 37 v32 recipes. Each appended recipe is a static Object with the
  same-named constructor ID and all three descriptor flags false. Extend
  protection by exactly the complete UTF-16 names WeakMap and WeakSet.
  No new global recipe points to a prototype or method.

## Vectors

| Input | Expected | Requirements |
| --- | --- | --- |
| Enumerate IDs and round-trip each inherited ID, then project every table ID | Exact 269-element union in byte order, 258 inverse projections and eleven absent v32 projections | INTRINSIC-WEAK-IDS-1 |
| Query `weakMap`, `WeakSet.prototype.get`, `WeakMap.prototype[@@toStringTag]` and `WeakMap\0` | All absent | INTRINSIC-WEAK-IDS-1 |
| Compare complete inherited graphs after normalizing references by canonical name | Exact equality, including all shared Symbol IDs, Number parser alias edges and dynamic Compartment recipes | INTRINSIC-WEAK-LIFT-1 |
| Reflect both prototypes and all nine callable rows, resolving every edge and descriptor by typed key | Exact table order, flags, and native dispatch. Both Symbol descriptors resolve and String lookalikes and Symbol.iterator miss. Length bits are positive zero, `3ff0000000000000` for one and `4000000000000000` for two | INTRINSIC-WEAK-SHAPE-1 |
| Enumerate recipes and test protection for exact new names, `WeakMap.prototype`, `WeakSet\0`, WeakRef and FinalizationRegistry | Exact 39 recipes with preserved prefix and the two appended constructors. Only exact new names among these probes are protected | INTRINSIC-WEAK-GLOBALS-1 |

## Decisions

The [profile admission](../decisions/weak-native67-admission.md) fixes the
ordered additions and inherited shape (INTRINSIC-WEAK-IDS-1,
INTRINSIC-WEAK-LIFT-1, INTRINSIC-WEAK-SHAPE-1, INTRINSIC-WEAK-GLOBALS-1).

## Open questions

None.
