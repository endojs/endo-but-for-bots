---
id: intrinsic-manifest-v26
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-BIGINT-OBJECT
depends: [intrinsic-manifest-v25]
sources: [upstream:ecma262-bigint-objects, upstream:ecma262-integrity, upstream:hardenedjs]
---

# Locked intrinsic manifest v26

## Contract

Native profile 57 selects `locked-realm-bootstrap-v26` under both `57` and
`57+consumer-invoke-1`.
The leaf adds six native callables, one ordinary prototype object and one global
recipe to the v25 graph.
It supplies canonical intrinsic identities and their frozen metadata.
The [BigInt execution contract](bigint-guest-objects.md) governs guest conversion,
method dispatch, internal wrapper data and checkpoint validation.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v26` at `gen/intrinsic-manifest-v26`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is the locked sibling package
`pigiron-intrinsic-manifest-v25` at `../intrinsic-manifest-v25`.
Build the safe Rust library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v25` refers to `pigiron_intrinsic_manifest_v25`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v25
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
pub const PROFILE: &str = "locked-realm-bootstrap-v26";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v25(id: v25::Id) -> Self;
    pub fn as_v25(self) -> Option<v25::Id>;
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
Its `Id` exposes `from_v24` and `as_v24` in place of the v26 lift and projection.
String and symbol descriptor queries search only the given object's own descriptors.
All returned references are to immutable manifest data.

## Requirements

- **INTRINSIC-BIGINT-OBJECT-ID-1** Enumerate exactly 229 canonical intrinsic names
  in UTF-8 byte order.
  The following seven additions comprise a consecutive block immediately before the
  predecessor identity `Boolean`, in this exact order:

  | Position in block | Canonical identity |
  | --- | --- |
  | 0 | `BigInt` |
  | 1 | `BigInt.asIntN` |
  | 2 | `BigInt.asUintN` |
  | 3 | `BigInt.prototype` |
  | 4 | `BigInt.prototype.toLocaleString` |
  | 5 | `BigInt.prototype.toString` |
  | 6 | `BigInt.prototype.valueOf` |

  Each canonical name has one distinct identity.
  The seven additions have no v25 antecedents.
  Reserve identities before resolving edges and publish only the complete graph.
  The name-backed intrinsic Value codec under the successor tuple uses the existing
  `07 11` prefix followed by the canonical UTF-8 name for each of these identities.
  The leaf contributes their exact names, with no ordinal, alias, hash or address
  granted wire meaning.
- **INTRINSIC-BIGINT-OBJECT-LIFT-1** Lift all 222 v25 intrinsic identities injectively.
  The `from_v25` and `as_v25` queries are inverse for those identities.
  Preserve each lifted object's canonical name, call and construct roles, extensibility,
  scalar slot, prototype, and complete ordered own descriptors, including flags and value
  or accessor roles.
  Lift every identity in a prototype, data value, getter or setter.
  Preserve absence of each optional edge.
  Inherited aliases still share their respective canonical identities.
- **INTRINSIC-BIGINT-OBJECT-SHAPE-1** All seven additions are nonextensible, with no
  manifest scalar slot.
  Each of the six callable objects has `Function.prototype` as its prototype and
  `Dispatch::Native` for call.
  BigInt has `Dispatch::ThrowTypeError` for construct, which advertises the distinct
  construct entry used by IsConstructor and alternate NewTarget.
  All five methods have `Dispatch::Absent` for construct.
  The ordinary `BigInt.prototype` has `Object.prototype` as its prototype,
  `Dispatch::Absent` for call and construct, and no BigInt data brand.
  All own descriptors listed below are nonwritable, nonenumerable and nonconfigurable
  data descriptors.
  These are the complete descriptor lists, in order.

  | Owner | Ordered own descriptors and values |
  | --- | --- |
  | `BigInt` | `length` Number bits `0x3ff0_0000_0000_0000`, `name` String `"BigInt"`, `prototype` Object `BigInt.prototype`, `asUintN` Object `BigInt.asUintN`, `asIntN` Object `BigInt.asIntN` |
  | `BigInt.asIntN` | `length` Number bits `0x4000_0000_0000_0000`, `name` String `"asIntN"` |
  | `BigInt.asUintN` | `length` Number bits `0x4000_0000_0000_0000`, `name` String `"asUintN"` |
  | `BigInt.prototype` | `constructor` Object `BigInt`, `toLocaleString` Object `BigInt.prototype.toLocaleString`, `toString` Object `BigInt.prototype.toString`, `valueOf` Object `BigInt.prototype.valueOf`, well-known Symbol `toStringTag` with String value `"BigInt"` |
  | `BigInt.prototype.toLocaleString` | `length` Number bits `0x0000_0000_0000_0000`, `name` String `"toLocaleString"` |
  | `BigInt.prototype.toString` | `length` Number bits `0x0000_0000_0000_0000`, `name` String `"toString"` |
  | `BigInt.prototype.valueOf` | `length` Number bits `0x0000_0000_0000_0000`, `name` String `"valueOf"` |

  The Symbol descriptor uses the predecessor's `symbol("toStringTag")` identity and
  is distinct from every string key.
  `toLocaleString` and `toString` are distinct callable identities.
  A method's optional arguments do not contribute to the length metadata.
- **INTRINSIC-BIGINT-OBJECT-GLOBALS-1** Produce exactly 31 initial global recipes.
  Preserve the complete relative order, flags and contents of the 30 v25 recipes,
  lifting static values and retaining the dynamic compartment recipes.
  Insert the `BigInt` recipe immediately before the existing `Boolean` recipe.
  Its value is `GlobalValue::Static(Value::Object(BigInt))`, using the canonical BigInt
  identity, and its writable, enumerable and configurable flags are false.
  `is_protected` returns true for the exact UTF-16 spelling of `BigInt` and otherwise
  returns the predecessor predicate for the supplied code units.
  Reexport all thirteen v25 symbols and exact-name queries with their original identities.
- **INTRINSIC-BIGINT-OBJECT-QUERY-1** Expose the safe Rust API as declared.
  Look up intrinsic and symbol names by exact UTF-8 spelling, and own string descriptors
  by exact UTF-16 code units.
  Own queries do not walk prototype edges.
  Unknown names, case variations, prefixes, suffixes, embedded NUL or BOM, and malformed
  UTF-16 keys miss unless they exactly equal a declared key.
  Return references to immutable manifest data.
  The method names `BigInt.parseInt` and `BigInt.prototype[Symbol.toStringTag]` have
  no intrinsic registration. The corresponding string keys `parseInt` on BigInt and
  `toStringTag` and `Symbol.toStringTag` on its prototype are absent.

## Vectors

| Probe | Expected |
| --- | --- |
| Compare v26 enumeration with the 222 v25 names and the seven exact additions | 229 names, sorted by UTF-8 bytes, unique and consecutive BigInt block before Boolean |
| Project every lifted identity and compare all v25 objects, scalar slots, prototypes and complete own descriptors | Identity inverse, preserved flags and order, independently lifted getter and setter slots. The Array and TypedArray toString alias from v25 still shares one identity |
| Query each new row independently against the row table above | Exact owner and method identities, complete frozen descriptor sets, exact lengths and names, exact prototype and dispatch roles and all missing scalar slots |
| Query BigInt and either static method for `construct`, and BigInt.prototype for call and construct | ThrowTypeError for BigInt construct, Absent for method construct and both ordinary prototype dispatch slots |
| Compare both BigInt text method IDs and ask for the own tag by symbol vs nearby strings | Distinct callables, only the existing well-known symbol key yields the frozen BigInt tag |
| Query each new name and the global in v25, and project each new ID using `as_v25` | Misses in v25, no predecessor identities, no v25 protection for BigInt |
| Compare complete global recipes and protected queries | A single frozen BigInt recipe before Boolean, exact predecessor lift otherwise, known protection for exact BigInt code units only |
| Probes for aliases, inherited keys, proposal names, case differences, NUL, BOM, prefixes, suffixes and unpaired surrogate code units | Exact queries return misses for the altered names and non-owned keys |

Use independent enumeration of the v25 universe and independent expected literals for
new rows and their own descriptor order.
Qualify semantic mutations for exhaustiveness, inverse lifting, wrong construct role,
prototype brand and dispatch, metadata length and name, frozen descriptor shape,
symbol-key substitution, inherited alias identity, exact queries and global order.

## Decisions

Lift [manifest v25](intrinsic-manifest-v25.md) and use the owner shape described by
[ECMA-262 BigInt Objects](https://262.ecma-international.org/16.0/index.html#sec-bigint-objects)
under the inherited frozen descriptor policy.
The [standard built-in metadata rule](https://262.ecma-international.org/16.0/index.html#sec-ecmascript-standard-built-in-objects)
counts required parameters. The optional radix therefore leaves BigInt.prototype.toString
with length zero, as exercised by the [pinned Test262 inventory](../registries/bigint-boxing-test262.md).

## Open questions

None.
