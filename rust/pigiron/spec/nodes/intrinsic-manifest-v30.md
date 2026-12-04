---
id: intrinsic-manifest-v30
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-OBJENUM
depends: [intrinsic-manifest-v29]
sources: [upstream:ecma262-object-entries, upstream:ecma262-object-values, upstream:ecma262-object-built-in-metadata, upstream:hardenedjs]
---

# Locked intrinsic manifest v30

## Contract

Expose the immutable successor to the locked v29 manifest for development of native
Object enumeration.
The unit describes the intrinsic graph and initial-global recipes for trusted Rust callers.
It can be queried independently of guest execution, engine initialization, or a store.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v30` at `gen/intrinsic-manifest-v30`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is `pigiron-intrinsic-manifest-v29` at
`../intrinsic-manifest-v29`.
Build a safe library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v29` refers to `pigiron_intrinsic_manifest_v29`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v29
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
pub const PROFILE: &str = "locked-realm-bootstrap-v30";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v29(id: v29::Id) -> Self;
    pub fn as_v29(self) -> Option<v29::Id>;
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
types and conversions to v28.
The shared symbol and key types and symbol functions retain their v29 Rust identities.
Returned references expose immutable metadata with process lifetime.
Reference addresses and the initialization strategy are outside the standalone contract.

## Requirements

- **INTRINSIC-OBJENUM-EQUALITY-1** Two Rust values of the same revision-local type
  (`Value`, `Property`, `OwnProperty`, `Object`, `GlobalValue`, or `Global`)
  compare equal exactly when their variants, if present, match and every field
  compares equal.
  Compare strings by content, `NumberBits` by all 64 bits, and optional IDs by
  presence and identity.
  Compare own-property slices by length and their elements in order, including all
  flags and nested property values, regardless of where the slices are stored.
  This rule applies to records constructed by Rust callers as well as manifest entries.
- **INTRINSIC-OBJENUM-ID-1** Return exactly 251 IDs from `objects()` in ascending
  UTF-8 byte order of their distinct names.
  Form the inventory by lifting the 249 v29 IDs and adding exactly `Object.entries`
  and `Object.values`. These names denote distinct identities.
  `intrinsic(name)` returns the enumerated ID with that exact UTF-8 spelling, or
  `None` when there is no such name.
  `PROFILE` is `locked-realm-bootstrap-v30`.
- **INTRINSIC-OBJENUM-LIFT-1** For each v29 ID, `Id::from_v29` preserves its name and
  returns the ID for that name in v30.
  `Id::as_v29` inverts that lift on all 249 inherited IDs and returns `None` for both
  additions. Neither new name resolves in v29.
  Inherited aliases continue to refer to the same lifted IDs.
  The new methods have identities distinct from the inherited Array methods of the same
  unqualified names.
- **INTRINSIC-OBJENUM-GRAPH-1** For each lifted ID, preserve the v29 call and construct
  roles, extensibility, scalar slot and prototype with its optional edge lifted.
  Lift all inherited own descriptors without reordering them relative to one another.
  Preserve each key, each flag, each data or accessor variant, all non-object value bits
  and strings, and accessor absences. Lift every embedded object, getter and setter ID.
  The Object constructor gains exactly the two additional rows specified below.
  Other inherited objects retain their complete own descriptor sequences.
- **INTRINSIC-OBJENUM-OBJECT-1** The lifted Object constructor has exactly these
  String keys in order. Insert `entries` after `defineProperty` and `values` after
  `setPrototypeOf`.

  ```text
  length, name, prototype, assign, create, defineProperties, defineProperty,
  entries, freeze, getOwnPropertyDescriptor, getOwnPropertyDescriptors,
  getOwnPropertyNames, getOwnPropertySymbols, getPrototypeOf, isExtensible,
  isFrozen, isSealed, keys, preventExtensions, seal, setPrototypeOf, values
  ```

  Each new row is a data property with its respective new canonical Object value
  and false writable, enumerable and configurable flags.
- **INTRINSIC-OBJENUM-METHOD-1** Each new method has prototype `Function.prototype`,
  `Native` call, `Absent` construct, false extensibility and no scalar slot.
  Each has exactly two own String keys in order, `length` and `name`.
  Their respective data values are `NumberBits(0x3ff0_0000_0000_0000)` and
  `String("entries")` or `String("values")` according to the method.
  Both rows have false writable, enumerable and configurable flags.
- **INTRINSIC-OBJENUM-QUERY-1** For every ID and UTF-16 input slice, return the own
  String descriptor whose full encoded code-unit sequence equals the input, or
  `None` if absent.
  For any `SymbolId`, `own_symbol` returns the matching own Symbol descriptor by
  identity, or `None` if absent.
  Both queries are restricted to the specified owner's own rows.
  The same thirteen symbols have the same identities, names, order and exact
  UTF-8 lookup results as in v29.
- **INTRINSIC-OBJENUM-GLOBALS-1** Return the 33 v29 initial global recipes in their
  existing order, preserving each recipe name, flags and value variant.
  Preserve each static non-object value exactly and lift IDs inside static object values.
  In particular `Object` remains a static recipe for the lifted constructor,
  `globalThis` remains `CompartmentGlobal`, and `Compartment` remains
  `CompartmentConstructor`. The VM resolves the latter two recipes for each
  compartment at initialization.
- **INTRINSIC-OBJENUM-PROTECT-1** Return the v29 protection result for every UTF-16
  input slice. The new names `Object.entries` and `Object.values`, and the bare
  keys `entries` and `values`, are unprotected.

## Vectors

Quoted names use Rust string escapes. Own String queries encode the quoted spelling as
UTF-16, and concatenation with an explicit code unit preserves it even if it is an
unpaired surrogate. Run each variation separately.

| Observation | Input | Expected | Requirement |
| --- | --- | --- | --- |
| Compare metadata | Independently stored equal own-property sequences, then sequences with one entry changed, reordered, or removed | Equal in the first case and unequal in the other three | INTRINSIC-OBJENUM-EQUALITY-1 |
| Compare descriptors and recipes | Change one field at a time, including a Data property's writable flag, an accessor's setter, a static recipe's payload, and a number's sign bit | Each pair compares unequal | INTRINSIC-OBJENUM-EQUALITY-1 |
| Compare inventories and inverses | Every v29 ID and every v30 ID | Sorted set union with exactly the two added names, 249 inverse pairs, two absent projections | INTRINSIC-OBJENUM-ID-1, INTRINSIC-OBJENUM-LIFT-1 |
| Canonical intrinsic lookup | `Object.entries`, `Object.values`, and `Object.keys` | Three distinct IDs and the third projects to v29 | INTRINSIC-OBJENUM-ID-1, INTRINSIC-OBJENUM-LIFT-1 |
| Array aliases | `Array.prototype.entries`, `Array.prototype.values`, and the Array prototype Symbol.iterator row | Both methods project to v29 and remain distinct from the new Object methods; the Symbol.iterator row still references the lifted Array.prototype.values ID | INTRINSIC-OBJENUM-LIFT-1, INTRINSIC-OBJENUM-GRAPH-1 |
| Exact intrinsic misses | `object.entries`, `Object.Entries`, `Object.valu`, `Object.values\0`, `Object.entries\u{feff}`, ` Object.values`, `Map\0` | `None` for each | INTRINSIC-OBJENUM-ID-1 |
| Compare retained graph | Every lifted ID; compare v29 rows to v30 after removing only the two additions from Object | Identical metadata after translating every ID edge, including accessor getter and setter absences | INTRINSIC-OBJENUM-GRAPH-1 |
| Compare Object own rows | All 22 keys and descriptors in sequence | Full order above and distinct method edges with three false flags | INTRINSIC-OBJENUM-OBJECT-1 |
| Compare method records | Both new IDs | Only frozen length 1 and unqualified name, native call, absent construct, Function.prototype parent, nonextensible, absent scalar slot | INTRINSIC-OBJENUM-METHOD-1 |
| Exact UTF-16 queries | Object with `entries` and `values` | Each returns its respective own row | INTRINSIC-OBJENUM-QUERY-1 |
| Exact UTF-16 misses | Object with `Entries`, `entrie`, `entries\0`, `values `, `\u{feff}values`, `values` followed by `0xd800`, and `Object.entries` | `None` for each | INTRINSIC-OBJENUM-QUERY-1 |
| Owner boundaries | Object.prototype, Proxy, and Reflect with `entries` and `values`; each new method with `prototype` and `call` | `None` for each | INTRINSIC-OBJENUM-QUERY-1 |
| Symbol boundary | Every symbol on Object and the new methods, and toStringTag on Reflect | No Symbol rows on Object or the two methods; Reflect returns its inherited toStringTag row, with value `String("Reflect")` | INTRINSIC-OBJENUM-QUERY-1 |
| String and Symbol separation | Reflect with String `Symbol.toStringTag` and String `toStringTag` | `None` for both | INTRINSIC-OBJENUM-QUERY-1 |
| Global recipe comparison | All v29 and v30 recipes in order | 33 matching recipes after ID lift, with both dynamic recipe variants intact | INTRINSIC-OBJENUM-GLOBALS-1 |
| Protected names | Every recipe name, `Proxy`, new qualified and bare method names, `proxy`, `Proxy\0`, `\u{feff}Proxy`, `A`, and every one-unit UTF-16 slice | v29 predicate for each; `Proxy` is protected and all listed non-recipe spellings are unprotected | INTRINSIC-OBJENUM-PROTECT-1 |

Derive the retained graph oracle by traversing the locked predecessor's public contract.
Compare names, flags, bits, keys and the names of referenced IDs independently of the
successor's conversions when comparing the graphs.
For the delta, transcribe the two method names and arity from the pinned Object clauses
and the pinned standard built-in metadata rules in the sources above.
Derive the frozen flags from the lockdown baseline and the insertion order from this
contract. This oracle uses the specified metadata rather than reflection on a host engine.

## Decisions

The [record equality decision](../decisions/manifest-record-equality.md) governs
comparisons by trusted Rust callers.

The [intrinsic manifest interface](../decisions/intrinsic-manifest-interface.md) places
canonical guest encoding, compartment initialization and dispatch in the VM.
The existing named Value encoding is bytes `07 11` followed by the canonical UTF-8
name, unchanged for all inherited names.
Native profile validation must refuse the two new names under the predecessor tuple.
The standalone unit supplies canonical names and metadata for this validation.

The [provider retention decision](../decisions/intrinsic-metadata-retention.md) governs
the integrated native provider and its VM adapter, including calls into this leaf.
Integrated warm paths must retain only finite metadata bounded by the admitted inventory,
independent of hit and miss history, with no guest spelling interning.
Qualify that bound by auditing retained storage and exercising warm hits and misses.
The standalone metadata checks decide contents and lookup results; a storage ceiling
and pointer equality are outside the standalone contract.

## Open questions

None for the standalone manifest.
The development reservation does not assign an executing tuple or establish release or
browser support.
