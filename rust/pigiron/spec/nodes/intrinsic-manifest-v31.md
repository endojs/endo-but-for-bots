---
id: intrinsic-manifest-v31
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-ARRSEARCH
depends: [intrinsic-manifest-v30]
sources: [upstream:ecma262-array-forward-search, upstream:ecma262-array-backward-search, upstream:ecma262-object-built-in-metadata, upstream:hardenedjs]
---

# Locked intrinsic manifest v31

## Contract

Expose the immutable successor to the locked v30 manifest for development of native
Array search.
The unit describes the intrinsic graph and initial-global recipes for trusted Rust callers.
It can be queried independently of guest execution, engine initialization, or a store.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v31` at `gen/intrinsic-manifest-v31`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is `pigiron-intrinsic-manifest-v30` at
`../intrinsic-manifest-v30`.
Build a safe library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v30` refers to `pigiron_intrinsic_manifest_v30`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v30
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
pub const PROFILE: &str = "locked-realm-bootstrap-v31";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v30(id: v30::Id) -> Self;
    pub fn as_v30(self) -> Option<v30::Id>;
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
types and conversions to v29.
The shared symbol and key types and symbol functions retain their v30 Rust identities.
Returned references expose immutable metadata with process lifetime.
Reference addresses and the initialization strategy are outside the standalone contract.

## Requirements

- **INTRINSIC-ARRSEARCH-ID-1** Return exactly 254 IDs from `objects()` in ascending
  UTF-8 byte order of their distinct names. Lift all 251 v30 IDs and add
  exactly `Array.prototype.includes`, `Array.prototype.indexOf` and
  `Array.prototype.lastIndexOf`. Resolve only exact canonical names in `intrinsic`.
  `PROFILE` is `locked-realm-bootstrap-v31`.
- **INTRINSIC-ARRSEARCH-LIFT-1** `Id::from_v30` maps each v30 ID to the v31 ID
  with the same name. `Id::as_v30` inverts that lift for every inherited ID
  and returns `None` for the three additions. Each new method has a distinct
  identity. All three names fail exact lookup in v30.
- **INTRINSIC-ARRSEARCH-GRAPH-1** For each inherited ID, preserve call, construct,
  extensibility and scalar slot. Lift the optional prototype edge and all object,
  getter and setter edges to their corresponding revision-local IDs.
  Preserve accessor absences, data variants, non-object bits and strings, keys,
  flags and relative row order. Only Array.prototype gains rows. In particular
  its Symbol.iterator still aliases its values method and the existing shared
  Array and TypedArray toString descriptors still reference the same lifted method.
- **INTRINSIC-ARRSEARCH-ARRAY-1** Array.prototype has this exact own-key sequence.
  The last key is the registered Symbol.iterator and all others are Strings.
  The manifest registry resolves this symbol with `symbol("iterator")`.
  Both `symbol("Symbol.iterator")` and an Array.prototype String-key lookup
  for `"Symbol.iterator"` return None.

  ```text
  length, constructor, entries, every, filter, forEach, includes, indexOf,
  join, keys, lastIndexOf, map, pop, push, reduce, reduceRight, some, toString,
  values, Symbol.iterator
  ```

  Insert includes and indexOf in that order between forEach and join. Insert
  lastIndexOf between keys and map. Each new row is a data property with the
  corresponding canonical method ID and false writable, enumerable and
  configurable flags.
- **INTRINSIC-ARRSEARCH-METHOD-1** Each new ID has prototype Function.prototype,
  Native call, Absent construct, false extensibility and no scalar slot.
  Its only own properties are the String keys length and name in that order.
  Both are data rows with false writable, enumerable and configurable flags.
  Length is `NumberBits(0x3ff0_0000_0000_0000)` and name is the corresponding
  `String("includes")`, `String("indexOf")` or `String("lastIndexOf")`.
- **INTRINSIC-ARRSEARCH-QUERY-1** `own_string` matches only the complete UTF-16
  code-unit sequence of an owned String key. `own_symbol` matches only an owned
  Symbol key by identity. Both return the corresponding descriptor or `None`.
  Keep the v30 shared thirteen Symbol IDs, their inventory order, names and exact
  UTF-8 lookups. Array, TypedArray.prototype and Uint8Array.prototype acquire no
  search rows. The three additions have no own Symbol rows.
- **INTRINSIC-ARRSEARCH-GLOBALS-1** Return the 33 v30 initial global recipes
  in order, preserving names, flags, variants and non-object data, with static
  object IDs lifted. Array and Object still resolve to their lifted constructors.
  Preserve the dynamic CompartmentGlobal and CompartmentConstructor variants.
- **INTRINSIC-ARRSEARCH-PROTECT-1** Preserve the exact v30 predicate for every
  UTF-16 name. All three complete names and their unqualified keys are unprotected.

## Vectors

String literals use Rust escapes. Encode own String queries as UTF-16. Append
any explicit hexadecimal code unit after encoding the String prefix.

| Observation | Input | Expected | Requirement |
| --- | --- | --- | --- |
| Inventory and inverse | Every v30 and v31 ID, plus the three canonical names above | Sorted exact union, 251 round trips, three distinct new IDs with absent projections and no v30 lookup | INTRINSIC-ARRSEARCH-ID-1, INTRINSIC-ARRSEARCH-LIFT-1 |
| Canonical misses | `Array.prototype.IndexOf`, `Array.prototype.indexOf\0`, `Array.prototype.lastIndex`, `Array.prototype.includes\u{feff}`, `indexOf`, `TypedArray.prototype.indexOf` | All absent | INTRINSIC-ARRSEARCH-ID-1 |
| Compare retained graph | Every v30 object and its successor with only the three declared rows removed | Equal metadata after edge-name normalization. Array iterator points to values, shared Array and TypedArray toString points to Array.prototype.toString, and Object.entries and Object.values retain distinct IDs from Array methods | INTRINSIC-ARRSEARCH-GRAPH-1 |
| Array prototype inventory | All 20 rows | Exact sequence above with the new canonical edges carrying three false flags and the inherited iterator Symbol last | INTRINSIC-ARRSEARCH-ARRAY-1 |
| Function records | All three new IDs | Exact native and absent dispatch, nonextensible, no scalar slot, Function.prototype parent, only the two frozen name and length rows | INTRINSIC-ARRSEARCH-METHOD-1 |
| Own query identity | Array.prototype with each exact search key, registered Symbol.iterator and String `Symbol.iterator` | Three exact own rows and the retained Symbol row. String spelling of the Symbol misses | INTRINSIC-ARRSEARCH-QUERY-1 |
| Own String misses | Array.prototype with `IndexOf`, `index`, `indexOf\0`, ` includes`, `\u{feff}lastIndexOf`, `includes` followed by `0xd800`, and `Array.prototype.includes` | All absent | INTRINSIC-ARRSEARCH-QUERY-1 |
| Owner boundary | All three search keys on Array, Object.prototype, TypedArray.prototype and Uint8Array.prototype. Query `prototype`, `call` and every Symbol on the new method objects | All absent. Shared symbol inventory and lookups match v30 | INTRINSIC-ARRSEARCH-QUERY-1 |
| Recipes and protection | Compare every recipe, every one-unit UTF-16 slice, all new qualified and bare names, `Array`, `Object`, `Proxy`, `Array\0` and `\u{feff}Array` | 33 recipes with equal names, flags and values after edge-name normalization. The predicates agree. Array, Object and Proxy are protected, and modified and new spellings are unprotected | INTRINSIC-ARRSEARCH-GLOBALS-1, INTRINSIC-ARRSEARCH-PROTECT-1 |

Derive a retained graph oracle from the locked v30 public contract. Compare raw
descriptors and referenced names independently of the successor conversions.
Transcribe method metadata from the cited Array clauses and standard built-in
metadata rules, and flags and key order from the lockdown and this contract.

## Decisions

The [intrinsic manifest interface](../decisions/intrinsic-manifest-interface.md)
places guest encoding and dispatch in the VM. The existing encoding is bytes
`07 11` followed by the canonical UTF-8 name. The v31 additions are name
extensions under the [explicit native tuple](../decisions/array-search-native65-admission.md).

The [provider retention decision](../decisions/intrinsic-metadata-retention.md)
governs the integrated provider. The standalone checks decide contents and exact
lookup results. Reference addresses are outside the standalone contract.

## Open questions

None for the standalone manifest.
