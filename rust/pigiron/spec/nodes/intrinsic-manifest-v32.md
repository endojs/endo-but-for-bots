---
id: intrinsic-manifest-v32
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-NUMGLOBAL
depends: [intrinsic-manifest-v31]
sources: [upstream:ecma262-numeric-global-predicates, upstream:ecma262-parse-int-prefix, upstream:ecma262-parse-float-prefix, upstream:ecma262-number-parser-identities, upstream:ecma262-object-built-in-metadata, upstream:hardenedjs]
---

# Locked intrinsic manifest v32

## Contract

Expose the immutable successor to the locked v31 manifest for the four numeric globals.
The unit describes the intrinsic graph and initial-global recipes for trusted Rust callers.
It can be queried independently of guest execution, engine initialization, or a store.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v32` at `gen/intrinsic-manifest-v32`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is `pigiron-intrinsic-manifest-v31` at
`../intrinsic-manifest-v31`.
Build a safe library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v31` refers to `pigiron_intrinsic_manifest_v31`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v31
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
pub const PROFILE: &str = "locked-realm-bootstrap-v32";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v31(id: v31::Id) -> Self;
    pub fn as_v31(self) -> Option<v31::Id>;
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
types and conversions to v30.
The shared symbol and key types and symbol functions retain their v31 Rust identities.
Returned references expose immutable metadata with process lifetime.
Reference addresses and the initialization strategy are outside the standalone contract.

## Requirements

- **INTRINSIC-NUMGLOBAL-IDS-1** Return 258 IDs in ascending UTF-8 byte order,
  comprising the 254 v31 IDs and four distinct IDs named exactly `isFinite`,
  `isNaN`, `parseFloat` and `parseInt`.
  `intrinsic` resolves only canonical spellings.
  `Number.parseFloat` and `Number.parseInt` are property paths and fail this
  canonical-name lookup.
  The lift and its inverse round-trip all inherited IDs and preserve names.
  The four new IDs have no v31 projections.
- **INTRINSIC-NUMGLOBAL-GRAPH-1** Lift inherited prototypes, object values,
  getter and setter edges across every record.
  Preserve all inherited flags, relative order, slot bits, and all other
  metadata.
  Index inherited String keys by complete UTF-16 spelling and Symbol keys by
  identity as in v31. Preserve the thirteen shared Symbol IDs, their order,
  symbols and symbol lookup.
- **INTRINSIC-NUMGLOBAL-EDGES-1** Insert the two frozen data rows `parseFloat`
  and `parseInt` on Number in that order between `NEGATIVE_INFINITY` and
  `POSITIVE_INFINITY`.
  Each row references the same unqualified ID as its corresponding global
  recipe, with all three flags false.
  No other inherited object gains rows or changes.
- **INTRINSIC-NUMGLOBAL-FUNCTIONS-1** Each new ID has Function.prototype as
  prototype, Native call, Absent construct, false extensibility and no scalar
  slot.
  Its only own keys in order are length and name, frozen data rows.
  Name is its unqualified canonical name.
  Length is `NumberBits(0x4000_0000_0000_0000)` for parseInt and
  `NumberBits(0x3ff0_0000_0000_0000)` for the other three.
- **INTRINSIC-NUMGLOBAL-GLOBALS-1** Return the 33 inherited initial recipes in
  their relative order, lifting static object IDs and retaining all other recipe
  details, including both dynamic Compartment variants.
  Append `isFinite`, `isNaN`, `parseFloat` and `parseInt` in that order.
  Each new recipe is a frozen static Object reference to the same-named ID.
- **INTRINSIC-NUMGLOBAL-PROTECT-1** The v32 protection predicate is the union of
  the v31 predicate and exact UTF-16 spellings of the four new global names.

## Vectors

| Input | Expected | Requirements |
| --- | --- | --- |
| Enumerate all IDs, then query and project all inherited and all four new IDs | Sorted 258-element union, 254 matching inverse projections and four additions with absent v31 lookups and projections | INTRINSIC-NUMGLOBAL-IDS-1 |
| Query `Number.parseFloat`, `Number.parseInt`, `ParseInt`, `parseInt\0` and `isNaN ` by canonical name | Each absent | INTRINSIC-NUMGLOBAL-IDS-1 |
| Compare Number's entire ordered own inventory | `length, name, EPSILON, isFinite, isInteger, isNaN, isSafeInteger, MAX_SAFE_INTEGER, MAX_VALUE, MIN_SAFE_INTEGER, MIN_VALUE, NaN, NEGATIVE_INFINITY, parseFloat, parseInt, POSITIVE_INFINITY, prototype` | INTRINSIC-NUMGLOBAL-EDGES-1 |
| Query the two additions on Number, Number.prototype, Object and BigInt, using exact spelling, uppercase, full member path and exact spelling followed by U+D800 | Only Number's two exact keys resolve. Flags are false and IDs equal the matching static recipe references | INTRINSIC-NUMGLOBAL-EDGES-1, INTRINSIC-NUMGLOBAL-GRAPH-1, INTRINSIC-NUMGLOBAL-GLOBALS-1 |
| Compare all predecessor records after dropping the two rows and normalizing IDs by name, plus the entire Symbol inventory | Exact graph and Symbol equality. Retain and distinguish `Number.isFinite` and `Number.isNaN` from the new globals | INTRINSIC-NUMGLOBAL-GRAPH-1, INTRINSIC-NUMGLOBAL-IDS-1 |
| New object records and prototype, own descriptor, own symbol and scalar queries | Exact native-call records with only the frozen length and name rows, no scalar slots, and no own Symbol keys | INTRINSIC-NUMGLOBAL-FUNCTIONS-1 |
| Enumerate recipes and query protection for all four new names, every predecessor recipe, `eval`, `Function`, both qualified paths, BOM-prefixed and NUL-suffixed names | Exact 37 recipes with preserved order of the first 33. The four additions, predecessor recipes, eval and Function are protected. Qualified and altered spellings are unprotected | INTRINSIC-NUMGLOBAL-GLOBALS-1, INTRINSIC-NUMGLOBAL-PROTECT-1 |

## Decisions

The [numeric global admission decision](../decisions/numeric-global-native66-admission.md)
fixes canonical spellings and the ordered additions.
The existing manifest interface and provider retention decisions govern the
standalone and integrated provider.

## Open questions

None.
