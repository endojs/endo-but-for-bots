---
id: intrinsic-manifest-v34
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-FINALIZATION
depends: [intrinsic-manifest-v33]
sources: [upstream:ecma262-finalization-registry-objects, upstream:ecma262-ordinary-own-property-keys, upstream:hardenedjs]
---

# Locked intrinsic manifest v34

## Contract

Expose the immutable successor to the locked v33 manifest with FinalizationRegistry
alongside the inherited WeakMap and WeakSet surface.
The unit describes the intrinsic graph and initial-global recipes for trusted Rust callers.
It can be queried independently of guest execution, engine initialization, or a store.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v34` at `gen/intrinsic-manifest-v34`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is `pigiron-intrinsic-manifest-v33` at
`../intrinsic-manifest-v33`.
Build a safe library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v33` refers to `pigiron_intrinsic_manifest_v33`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v33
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
pub const PROFILE: &str = "locked-realm-bootstrap-v34";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v33(id: v33::Id) -> Self;
    pub fn as_v33(self) -> Option<v33::Id>;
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
types and conversions to v32.
The shared symbol and key types and symbol functions retain their v33 Rust identities.
Returned references expose immutable metadata with process lifetime.
Reference addresses and the initialization strategy are outside the standalone contract.

### Added records

| Canonical ID | Prototype | Call | Construct | Own keys in order | Length |
| --- | --- | --- | --- | --- | --- |
| FinalizationRegistry | Function.prototype | Native | Native | length, name, prototype | 1 |
| FinalizationRegistry.prototype | Object.prototype | Absent | Absent | constructor, register, unregister, Symbol.toStringTag | — |
| FinalizationRegistry.prototype.register | Function.prototype | Native | Absent | length, name | 2 |
| FinalizationRegistry.prototype.unregister | Function.prototype | Native | Absent | length, name | 1 |

The constructor's native call entry describes the same built-in function's call and construct
dispatch as for WeakMap and WeakSet in v33.
The native behavior for a call with undefined NewTarget throws TypeError, as specified by the
[release contract](finalization-registry.md) and [ECMAScript 2025 §26.2][registry].
The records describe metadata for a future realm bootstrap.
The release contract governs instance branding, registration and consumer-scheduled cleanup.

## Requirements

- **INTRINSIC-FINALIZATION-IDS-1** Return 273 distinct IDs in ascending UTF-8 byte order.
  The inventory consists of the 269 v33 IDs and the four IDs in the table.
  The profile string is `locked-realm-bootstrap-v34`.
  Canonical lookup uses exact spellings.
  The inherited lift and projection are inverse and preserve canonical names.
  Each added ID has no v33 projection.
- **INTRINSIC-FINALIZATION-LIFT-1** Lift every inherited ID in prototype, descriptor,
  accessor and global recipe fields.
  Preserve all other v33 record metadata, own-property order, scalar slots, Symbol
  identities and enumeration, and the relative order of inherited global recipes.
  Preserve inherited string and symbol descriptor lookups.
- **INTRINSIC-FINALIZATION-SHAPE-1** All four additions are nonextensible and lack scalar
  slots.
  Their only own properties are the data rows in the table, in the listed order,
  with writable, enumerable and configurable all false.
  Each `length` is the binary64 `NumberBits` for the listed integer.
  The three callable records have `name` values of `String("FinalizationRegistry")`,
  `String("register")` and `String("unregister")` respectively.
  The constructor and prototype refer to each other through their `prototype` and
  `constructor` rows.
  The two method rows refer to the matching method IDs.
  The final prototype row is keyed by the existing `Symbol.toStringTag` identity and has
  the string value `FinalizationRegistry`.
  String lookup compares exact UTF-16 code units. Symbol lookup compares symbol identities.
  Both queries inspect own rows only.
- **INTRINSIC-FINALIZATION-GLOBALS-1** Append the single `FinalizationRegistry` recipe to
  the 39 v33 recipes.
  The appended recipe is `Static(Object(id))` for the constructor and has writable,
  enumerable and configurable all false.
  Extend protection by precisely the complete UTF-16 name `FinalizationRegistry`.
- **INTRINSIC-FINALIZATION-EQUALITY-1** Two Rust values of the same revision-local record or
  value type compare equal exactly when variants match where applicable and every field
  compares equal.
  Compare strings by content, `NumberBits` by all 64 bits and optional IDs by presence
  and identity.
  Compare own-property slices by length and elements in order, regardless of storage
  address.
  Apply the same rules to caller-constructed values and manifest entries.

## Vectors

| Input | Expected | Requirements |
| --- | --- | --- |
| Read the profile, enumerate IDs, look up every exact name and project each ID to v33 | `locked-realm-bootstrap-v34`, exactly 273 names in byte order, 269 inverse mappings and four absent projections | INTRINSIC-FINALIZATION-IDS-1 |
| Query `finalizationRegistry`, `%FinalizationRegistry%`, `FinalizationRegistry.prototype.cleanupSome` and `WeakRef` | All absent | INTRINSIC-FINALIZATION-IDS-1 |
| Compare each inherited object, descriptor lookup, scalar slot and global recipe to v33 after lifting referenced IDs | Complete equality, including WeakMap and WeakSet edges, Number alias edges, shared symbol identities and dynamic Compartment recipes | INTRINSIC-FINALIZATION-LIFT-1 |
| Inspect the four added objects, each own row and each link | Exact table order and dispatch, all flags false, no scalar slots, the three callable names and lengths with bits `3ff0000000000000`, `4000000000000000` and `3ff0000000000000` respectively, and the exact constructor, prototype and method identities | INTRINSIC-FINALIZATION-SHAPE-1 |
| Look up the tag via `Symbol.toStringTag`, via the string lookalikes `@@toStringTag`, `toStringTag` and `Symbol.toStringTag`, and via `Symbol.iterator`. Look up inherited `toString` and `register` with a trailing NUL | Only the exact symbol resolves, with string value `FinalizationRegistry` | INTRINSIC-FINALIZATION-SHAPE-1 |
| Enumerate recipes and test protection for `FinalizationRegistry`, the lowercase-first spelling, the prototype name, the exact name with trailing NUL, WeakMap, WeakSet and WeakRef | Forty recipes with the lifted prefix and one appended static constructor. Protection holds for exactly the constructor name, WeakMap and WeakSet among these probes | INTRINSIC-FINALIZATION-GLOBALS-1 |
| Compare copied records whose equal strings and property slices reside at distinct addresses. Then change one field at a time, including a number bit, a flag, an accessor ID, a dispatch variant, a recipe variant, slice order and slice length | All copies compare equal and each changed pair compares unequal | INTRINSIC-FINALIZATION-EQUALITY-1 |

## Decisions

The [release contract](finalization-registry.md#contract) selects the constructor and methods
from [ECMAScript 2025 §26.2][registry].
The standalone manifest uses the inherited locked descriptors and protection rules.

## Open questions

None.

[registry]: https://262.ecma-international.org/16.0/#sec-finalization-registry-objects
