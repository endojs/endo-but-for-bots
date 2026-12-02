---
id: intrinsic-manifest-v6
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V6
depends: [intrinsic-manifest-v5]
---

# Locked intrinsic manifest v6

## Contract

The Reflection Keys Script profile selects `locked-realm-bootstrap-v6`.
Derive the complete graph from the [v5 manifest](intrinsic-manifest-v5.md).
Keep the canonical Object identity and its descriptor values, attribute flags,
prototype, dispatch, extensibility and relative key order. Insert the two
frozen nonenumerable data properties immediately after `getOwnPropertyDescriptor`,
with `getOwnPropertyNames` first. Its complete own string key order is
`length`, `name`, `prototype`, `create`, `defineProperty`, `freeze`,
`getOwnPropertyDescriptor`, `getOwnPropertyNames`, `getOwnPropertySymbols`,
`getPrototypeOf`, `isExtensible`, `isFrozen`, `keys`, `preventExtensions`,
`setPrototypeOf`.
Its own symbol key list is empty.

| New canonical identity | Prototype | Call | Construct | Own descriptors in order |
| --- | --- | --- | --- | --- |
| Object.getOwnPropertyNames | Function.prototype | Native | Absent | length=1, name="getOwnPropertyNames" |
| Object.getOwnPropertySymbols | Function.prototype | Native | Absent | length=1, name="getOwnPropertySymbols" |

Both added functions are nonextensible. The length value is binary64 Number one.
All data flags on the four function metadata descriptors and the two Object
method descriptors are false. The new Object properties refer to their canonical
functions in the table. No other descriptor, global, prototype or symbol row is added,
deleted or replaced.

## Rust contract

Depend on the generated v5 manifest for predecessor metadata.
Re-export its Dispatch, Key and SymbolId unchanged.
Version types containing object edges to admit the added identities.

```rust
pub use pigiron_intrinsic_manifest_v5::{Dispatch, Key, SymbolId};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(/* private */);

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v5(id: pigiron_intrinsic_manifest_v5::Id) -> Self;
    pub fn as_v5(self) -> Option<pigiron_intrinsic_manifest_v5::Id>;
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

pub const PROFILE: &str = "locked-realm-bootstrap-v6";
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

- **INTRINSIC-V6-ID-1** Enumerate the exact byte-sorted merge of v5 canonical names
  and the two new canonical names. Lookup compares exact UTF-8 bytes.
  Bridge every v5 identity bijectively by canonical name. Both new names are absent
  in v5 and their v5 projection is None.
- **INTRINSIC-V6-SHAPE-1** Reflect the listed Object key order and two new
  function rows. Match own string keys by exact UTF-16 and own symbols by identity.
  A missing or inherited property returns None.
- **INTRINSIC-V6-CLOSED-1** Lift every v5 object edge to the same canonical identity
  in v6, including the prototype and descriptor edges of globals and intrinsic objects.
  All edges close within v6. References to the same identity compare and hash alike.
  Metadata lookup requires no VM, guest call or backing-store operation.
- **INTRINSIC-V6-HOST-1** A linked `wasm32-wasip1` executable querying this
  metadata has no `wasi_snapshot_preview1.random_get` import.
- **INTRINSIC-V6-GLOBALS-1** Reuse v5 initial global recipes, protected names and
  well-known symbol identities and order. For every Rust string `s`, `symbol(s)`
  returns exactly the same `Option<SymbolId>` as v5, including unknown and
  noncanonical spellings. Expose the two added methods through the
  existing Object constructor and its canonical method edges.

## Vectors

- **INTRINSIC-V6-ID-1** Enumerate names, project each shared identity to v5 and
  round trip it. Only `Object.getOwnPropertyNames` and `Object.getOwnPropertySymbols`
  project to None. `object.getOwnPropertyNames`, `Object.getOwnPropertyNames\0`
  and `\uFEFFObject.getOwnPropertyNames` fail lookup.
- **INTRINSIC-V6-SHAPE-1**, **INTRINSIC-V6-CLOSED-1** Look up Object and compare
  its full ordered own list with the contract. Look up both inserted string keys
  and check that each frozen descriptor points to its distinct function identity.
  Check both function rows for length then name, binary64 length bits
  `0x3ff0000000000000`, frozen flags, nonextensibility, dispatch and canonical
  Function.prototype identity. Own lookup for `call`, `prototype`,
  Symbol.toStringTag or a leading U+FEFF before `name` returns None on both functions.
  Compare the lifted rows with v5 except for the two inserted descriptors.
- **INTRINSIC-V6-GLOBALS-1** Compare all global recipes, protected name tests and
  ordered symbol identities with v5. Compare both successful and absent
  `symbol(s)` results for canonical names, source notation, embedded NUL,
  leading or trailing whitespace, and Unicode variants. The existing Object global refers to the
  same canonical v6 Object as introspection does.
- **INTRINSIC-V6-HOST-1** Inspect the imports of the linked metadata check and
  execute the same check in the browser host.

## Integration boundary

The [reflection registry](../registries/script-reflection-keys.md) supplies Script
profile selection, dispatch semantics, persistence and metering.

## Decisions

The [reflection key manifest convention](../decisions/reflection-key-manifest-compatibility.md)
sets the version bridge, key insertion order, and predecessor metadata reuse
(INTRINSIC-V6-ID-1, INTRINSIC-V6-SHAPE-1, INTRINSIC-V6-CLOSED-1,
INTRINSIC-V6-HOST-1, INTRINSIC-V6-GLOBALS-1).

## Open questions

None for the manifest metadata.
