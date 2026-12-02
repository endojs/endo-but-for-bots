---
id: intrinsic-manifest-v7
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V7
depends: [intrinsic-manifest-v6]
---

# Locked intrinsic manifest v7

## Contract

The Exact Math Script profile selects `locked-realm-bootstrap-v7`.
Derive the complete graph from the [v6 manifest](intrinsic-manifest-v6.md).
Keep all predecessor identities and own descriptors, prototypes, dispatch,
extensibility, symbols and relative global order. Add the canonical Math object
and exactly the thirteen native method identities listed below.

Math is nonextensible, has prototype Object.prototype and both dispatch slots
Absent. Its own string keys are the following constants in table order, followed
by the method keys in their table order. Its sole own symbol key comes last:
the well-known toStringTag, with String Value `"Math"`.
All of its descriptors are data descriptors with writable, enumerable and
configurable flags false. Its own method properties reference their respective
new canonical objects. No random or additional Math method identity is present.

| Constant | NumberBits, hexadecimal |
| --- | --- |
| E | 0x4005bf0a8b145769 |
| LN10 | 0x40026bb1bbb55516 |
| LN2 | 0x3fe62e42fefa39ef |
| LOG10E | 0x3fdbcb7b1526e50e |
| LOG2E | 0x3ff71547652b82fe |
| PI | 0x400921fb54442d18 |
| SQRT1_2 | 0x3fe6a09e667f3bcd |
| SQRT2 | 0x3ff6a09e667f3bcd |

| Math method key | Canonical identity | Length |
| --- | --- | --- |
| abs | Math.abs | 1 |
| ceil | Math.ceil | 1 |
| clz32 | Math.clz32 | 1 |
| floor | Math.floor | 1 |
| fround | Math.fround | 1 |
| f16round | Math.f16round | 1 |
| imul | Math.imul | 2 |
| max | Math.max | 2 |
| min | Math.min | 2 |
| round | Math.round | 1 |
| sign | Math.sign | 1 |
| sqrt | Math.sqrt | 1 |
| trunc | Math.trunc | 1 |

Each method is nonextensible, has Function.prototype as its prototype, Native
call dispatch and Absent construct dispatch. Its only own keys are length
then name. All flags are false. The length Number satisfies the table, with
one encoded as `0x3ff0000000000000` and two as `0x4000000000000000`.
The exact name String is its Math method key.

In the initial global list add the data recipe Math immediately after Map and
before Object. It has static canonical Math object value and all flags false.
The exact UTF-16 name Math joins the protected names. Other global recipes and
protected names follow v6. The installed global and method flags reflect Realm
lockdown. Standard ES2025 pre-lockdown global Math and function properties of
Math have writable and configurable true and enumerable false. The eight
numeric constants retain standard frozen flags. The standard Symbol.toStringTag
data property is nonwritable, nonenumerable and configurable before lockdown.

## Rust contract

Depend on generated v6 for predecessor metadata and reuse Dispatch, Key and
SymbolId unchanged. Version the types containing object edges.

```rust
pub use pigiron_intrinsic_manifest_v6::{Dispatch, Key, SymbolId};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(/* private */);

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v6(id: pigiron_intrinsic_manifest_v6::Id) -> Self;
    pub fn as_v6(self) -> Option<pigiron_intrinsic_manifest_v6::Id>;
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

pub const PROFILE: &str = "locked-realm-bootstrap-v7";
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

- **INTRINSIC-V7-ID-1** Enumerate the exact byte-sorted merge of predecessor names,
  Math and the listed method identities. Name lookup compares exact UTF-8 bytes.
  Bridge each predecessor identity bijectively. Every new identity projects to
  None in v6. References to the same identity compare and hash alike.
- **INTRINSIC-V7-SHAPE-1** Expose the exact Math row, method rows, numeric bits,
  flags and key order above. Own string queries match exact UTF-16 code units and
  own symbol queries match their identities. A missing or inherited key returns
  None. Math and its methods have no other own keys.
- **INTRINSIC-V7-GRAPH-1** Lift all existing object references to v7 and close all
  descriptor, prototype and global edges within v7. Querying any metadata requires
  no backing-store lookup, VM, guest call or platform math computation.
- **INTRINSIC-V7-GLOBALS-1** Preserve all v6 global recipes and protected names
  apart from the exact additions above. The Math global resolves to the same object
  as canonical Math lookup. Every well-known SymbolId and its lookup and enumeration
  order agree exactly with v6.
- **INTRINSIC-V7-HOST-1** A linked `wasm32-wasip1` metadata consumer querying
  this view requires no `wasi_snapshot_preview1.random_get` or external clock,
  numeric approximation or stateful platform service.

## Vectors

- **INTRINSIC-V7-ID-1**, **INTRINSIC-V7-GRAPH-1** Enumerate both views and compare
  the ordered names, predecessor identity bridges and shapes after lifting. The
  difference is exactly Math and thirteen method identities. `math`,
  `Math.MAX`, `Math.max\0` and `\uFEFFMath` all fail lookup.
- **INTRINSIC-V7-SHAPE-1** Query every Math descriptor and compare complete
  order with the tables, check for no additional keys, verify constant bits and
  inspect every method identity's exact shape. Own string lookup for
  `toString` returns None on Math and own lookup for `prototype` returns None
  on Math.max. Math.random and Math.hypot are absent from identity and own lookup.
- **INTRINSIC-V7-GLOBALS-1** Query global order and values and compare with v6
  after removing Math. Protection adds Math alone. Strings `math` and `Math\0`
  are not protected by the new rule. Compare all Symbol tokens, names and order.
- **INTRINSIC-V7-HOST-1** Inspect the linked Wasm metadata consumer imports and
  execute the same metadata checks on native and through the Wasm adapter.

## Integration boundary

The [exact Math registry](../registries/script-math.md) specifies profile
admission, native call semantics, persistence and metering.

## Decisions

The [Math manifest convention](../decisions/math-manifest-compatibility.md) records
the version bridge and initial key ordering (INTRINSIC-V7-ID-1, INTRINSIC-V7-SHAPE-1,
INTRINSIC-V7-GRAPH-1, INTRINSIC-V7-GLOBALS-1, INTRINSIC-V7-HOST-1).

## Open questions

None for the exact metadata.
