---
id: intrinsic-manifest-v8
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V8
depends: [intrinsic-manifest-v7]
---

# Locked intrinsic manifest v8

## Contract

The Array Methods Script profile selects `locked-realm-bootstrap-v8`.
Derive the graph from the [v7 manifest](intrinsic-manifest-v7.md).
Keep all predecessor identities, descriptors, dispatch, prototypes, extensibility,
globals and symbols. Add exactly the four method identities below and four frozen
data edges to the existing Array and Array.prototype nodes.

The complete own string-key order of Array is `length`, `name`, `prototype`,
`isArray`. It has no own symbol keys.
The complete own string-key order of Array.prototype is `length`, `constructor`,
`entries`, `forEach`, `join`, `keys`, `map`, `pop`, `push`, `values`.
Its sole own symbol key is the existing Symbol.iterator alias, last, with
the same canonical value Array.prototype.values. Array.prototype retains
its predecessor Array exotic shape, prototype and length descriptor.
All existing metadata, including v7's Math root and methods, lifts unchanged
apart from the specified Array and Array.prototype additions.

| Canonical identity | Owner | Own key on owner | Function name | Length |
| --- | --- | --- | --- | --- |
| Array.isArray | Array | isArray | isArray | 1 |
| Array.prototype.forEach | Array.prototype | forEach | forEach | 1 |
| Array.prototype.pop | Array.prototype | pop | pop | 0 |
| Array.prototype.push | Array.prototype | push | push | 1 |

Each new method is a distinct nonextensible object with Function.prototype
as prototype, Native call and Absent construct. Its only own keys are length
then name. Encode length 0 as NumberBits(0x0000000000000000) and length 1
as NumberBits(0x3ff0000000000000). Names are exact String Values.
The new own owner and function properties are data descriptors. Writable,
enumerable and configurable are false. Standard ES2025 pre-lockdown properties
on the constructor and prototype are writable and configurable and
nonenumerable. The installed owners follow the frozen Realm descriptors.

## Rust contract

Depend on generated v7 for predecessor metadata and reuse Dispatch, Key and
SymbolId unchanged. Version the types containing object edges.

```rust
pub use pigiron_intrinsic_manifest_v7::{Dispatch, Key, SymbolId};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(/* private */);

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v7(id: pigiron_intrinsic_manifest_v7::Id) -> Self;
    pub fn as_v7(self) -> Option<pigiron_intrinsic_manifest_v7::Id>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    Undefined,
    NumberBits(u64),
    String(&'static str),
    Object(Id),
    Symbol(SymbolId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Property {
    Data { value: Value, writable: bool },
    Accessor { get: Option<Id>, set: Option<Id> },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnProperty {
    pub key: Key,
    pub enumerable: bool,
    pub configurable: bool,
    pub property: Property,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Object {
    pub prototype: Option<Id>,
    pub call: Dispatch,
    pub construct: Dispatch,
    pub extensible: bool,
    pub own: &'static [OwnProperty],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GlobalValue {
    Static(Value),
    CompartmentGlobal,
    CompartmentConstructor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Global {
    pub name: &'static str,
    pub value: GlobalValue,
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
}

pub const PROFILE: &str = "locked-realm-bootstrap-v8";
pub fn objects() -> &'static [Id];
pub fn intrinsic(name: &str) -> Option<Id>;
pub fn object(id: Id) -> &'static Object;
pub fn own_string(id: Id, key: &[u16]) -> Option<&'static OwnProperty>;
pub fn own_symbol(id: Id, key: SymbolId) -> Option<&'static OwnProperty>;
pub fn symbols() -> &'static [SymbolId];
pub fn symbol(name: &str) -> Option<SymbolId>;
pub fn initial_globals() -> &'static [Global];
pub fn is_protected(name: &[u16]) -> bool;
```

## Requirements

- **INTRINSIC-V8-ID-1** Enumerate exactly the byte-sorted merge of v7 and the four
  new method names. Lookup uses exact UTF-8 bytes. Bridge each v7 ID bijectively.
  The added identities project to None in v7. References to the same identity
  compare and hash alike.
- **INTRINSIC-V8-SHAPE-1** Provide the ordered Array and Array.prototype keys and
  exact descriptor rows above. Expose the four exact callable rows and keep
  the existing Array.prototype.values alias. Match own String keys by exact
  UTF-16 and own Symbol keys by identity. Missing or inherited keys return None.
- **INTRINSIC-V8-GRAPH-1** Lift every prototype, descriptor and global object
  reference into the same canonical v8 identity. All edges close within the
  graph. Metadata queries require no guest call, VM, or backing-store operation.
- **INTRINSIC-V8-GLOBALS-1** Reuse v7 initial global recipes, protected names and
  well-known symbol identities and order. The Array global refers to the same
  canonical v8 Array as identity lookup. Math and its methods retain the same
  canonical v7-to-v8 bridge.
- **INTRINSIC-V8-HOST-1** A linked `wasm32-wasip1` metadata consumer querying
  this view requires no entropy or clock service.

## Vectors

- **INTRINSIC-V8-ID-1** Compare v7 and v8 sorted enumerations and round trip every
  predecessor. Project exactly the four new IDs to None. Reject `array.isArray`,
  `Array.prototype.foreach`, `Array.prototype.push\0` and `\uFEFFArray.isArray`.
- **INTRINSIC-V8-SHAPE-1**, **INTRINSIC-V8-GRAPH-1** Compare complete ordered
  Array and Array.prototype records with the contract. The existing own
  Symbol.iterator descriptor aliases the canonical v8 values function. Check the four frozen data edges
  and both metadata slots, call and construct policies, prototype and exact
  name and length bits. Own lookup of inherited `call` and an unassigned own
  `prototype` on every added function returns None. Compare all lifted
  predecessor rows apart from the four inserted descriptors.
- **INTRINSIC-V8-GLOBALS-1** Compare all global names, recipes, flags, protected
  names and symbol lookup/order with v7 after lifting. Inspect the canonical
  Array global and Math.max reached from the Math global.
- **INTRINSIC-V8-HOST-1** Inspect linked Wasm imports and run the corresponding
  native/Wasm metadata vectors.

## Integration boundary

The [Array methods registry](../registries/script-array-methods.md) supplies
profile selection, dispatch, persistence and metering. Array exotic brand
recognition belongs to runtime dispatch, which already distinguishes heap Array
metadata and canonical Array.prototype from ordinary objects.

## Decisions

The [Array manifest convention](../decisions/array-method-manifest-compatibility.md)
records the bridge and key insertion order (INTRINSIC-V8-ID-1, INTRINSIC-V8-SHAPE-1,
INTRINSIC-V8-GRAPH-1, INTRINSIC-V8-GLOBALS-1, INTRINSIC-V8-HOST-1).

## Open questions

None for the metadata.
