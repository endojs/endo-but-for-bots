---
id: intrinsic-manifest-v9
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V9
depends: [intrinsic-manifest-v8]
---

# Locked intrinsic manifest v9

## Contract

The Number Exponentiation Script profile selects `locked-realm-bootstrap-v9`.
Derive the graph from the [v8 manifest](intrinsic-manifest-v8.md). Keep all
predecessor identities, descriptors, dispatch, prototypes, extensibility, globals
and symbols. Add exactly one identity, `Math.pow`, and one frozen data edge
from Math with key `pow` and value Object(Math.pow).

The complete Math own string-key order is `E`, `LN10`, `LN2`, `LOG10E`,
`LOG2E`, `PI`, `SQRT1_2`, `SQRT2`, `abs`, `ceil`, `clz32`, `floor`,
`fround`, `f16round`, `imul`, `max`, `min`, `pow`, `round`, `sign`, `sqrt`,
`trunc`. The sole own symbol key remains the final Symbol.toStringTag, with
String value `"Math"`.

Math.pow is a distinct nonextensible object with Function.prototype as prototype,
Native call and Absent construct. Its only own keys are `length` followed by
`name`, with values NumberBits(0x4000000000000000) and String("pow").
The new owner and function properties are data descriptors with writable,
enumerable and configurable flags false.

## Rust contract

Depend on generated v8 for predecessor metadata and reuse Dispatch, Key and
SymbolId unchanged. Version the types containing object edges.

```rust
pub use pigiron_intrinsic_manifest_v8::{Dispatch, Key, SymbolId};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(/* private */);

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v8(id: pigiron_intrinsic_manifest_v8::Id) -> Self;
    pub fn as_v8(self) -> Option<pigiron_intrinsic_manifest_v8::Id>;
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

pub const PROFILE: &str = "locked-realm-bootstrap-v9";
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

- **INTRINSIC-V9-ID-1** Enumerate exactly the byte-sorted merge of v8 and
  `Math.pow`. Lookup uses exact UTF-8 bytes. Bridge each v8 identity bijectively.
  The new ID projects to None in v8. References to the same identity compare
  and hash alike.
- **INTRINSIC-V9-SHAPE-1** Provide the exact Math key order, frozen owner edge
  and exact function row above. Match own String keys by exact UTF-16 and own
  Symbol keys by identity. Missing or inherited keys return None.
- **INTRINSIC-V9-GRAPH-1** Lift all predecessor rows and edges unchanged apart
  from the Math insertion. Every prototype, descriptor and global object edge
  resolves in the v9 graph. Metadata queries require no guest call, VM or
  backing-store operation.
- **INTRINSIC-V9-GLOBALS-1** Lift v8 global recipes, flags, protected names,
  symbol IDs and symbol order unchanged. The Math global and intrinsic lookup
  resolve to the same Math, whose pow edge resolves to the canonical Math.pow.
- **INTRINSIC-V9-HOST-1** A linked `wasm32-wasip1` metadata consumer querying
  this view requires no entropy or clock service.

## Vectors

- **INTRINSIC-V9-ID-1** Compare sorted enumerations and round trip every v8 ID.
  Only Math.pow projects to None. Look up Math.pow exactly and reject `math.pow`,
  `Math.POW`, `Math.pow\0` and `\uFEFFMath.pow`. Compare and hash its lookup and
  descriptor identities.
- **INTRINSIC-V9-SHAPE-1** Compare the complete Math key order and new descriptors
  against the contract. Own lookup of `pow` on Math returns the same frozen edge.
  Own lookup rejects `POW`, a leading BOM, a trailing NUL and a trailing unpaired
  surrogate. Inspect the concluding Symbol.toStringTag descriptor and the
  function's exact length bits, name, prototype, extensibility and dispatch slots.
  Own `call` and `prototype` on Math.pow, and any symbol on that function, return
  None.
- **INTRINSIC-V9-GRAPH-1** Compare every predecessor row after translating v8
  object references. Remove the one inserted Math descriptor for the comparison.
  Resolve every object edge and confirm the alias at Array.prototype[Symbol.iterator]
  still points to Array.prototype.values.
- **INTRINSIC-V9-GLOBALS-1** Compare all global names, lifted recipes, flags,
  protected names and symbol lookup/order with v8. Reach the canonical Math.pow
  by looking up `pow` from the Math global.
- **INTRINSIC-V9-HOST-1** Inspect linked Wasm imports and run the same metadata
  vectors in native and Wasm builds.

## Integration boundary

The [exponentiation registry](../registries/script-exponentiation.md) supplies
profile selection, dispatch, persistence and metering.

## Decisions

- [Power manifest compatibility](../decisions/power-manifest-compatibility.md)

## Open questions

None for the metadata.
