---
id: intrinsic-manifest-v5
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V5
depends: [intrinsic-manifest-v4]
---

# Locked intrinsic manifest v5

## Contract

The Promise Methods Script profile selects `locked-realm-bootstrap-v5`.
Derive the complete view from the [v4 manifest](intrinsic-manifest-v4.md)
with the following own-property row replacement, using the inherited notation.

| Identity | Prototype | Own descriptors in order |
| --- | --- | --- |
| Promise.prototype | Object.prototype | catch/1, constructor=Promise, finally/1, then/2, @toStringTag="Promise" |

The constructor, then and Symbol.toStringTag rows retain their previous values
and relative order. The table pins the PigIron canonical order for initial keys.
The added methods are distinct canonical built-ins with native call and absent
construct, each with prototype Function.prototype and only the own keys
length then name. Their names are respectively `catch` and `finally` and
both lengths are one. Apply the inherited lockdown attributes to every row.

## Rust contract

Depend on the generated v4 manifest for all predecessor metadata.
Re-export its Dispatch, Key and SymbolId unchanged.
Version the types containing object edges to admit the added identities.

```rust
pub use pigiron_intrinsic_manifest_v4::{Dispatch, Key, SymbolId};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(/* private */);

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v4(id: pigiron_intrinsic_manifest_v4::Id) -> Self;
    pub fn as_v4(self) -> Option<pigiron_intrinsic_manifest_v4::Id>;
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

pub const PROFILE: &str = "locked-realm-bootstrap-v5";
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

- **INTRINSIC-V5-ID-1** Enumerate the exact byte-sorted merge of v4 names and
  `Promise.prototype.catch` and `Promise.prototype.finally`. Resolve names
  by exact UTF-8 bytes. Bridge each v4 identity bijectively with its v5 name.
  The projection of either new identity into v4 is None and both names are
  absent from all earlier views.
- **INTRINSIC-V5-SHAPE-1** Apply the listed row change and the two new rows.
  Promise.prototype remains an ordinary object without Promise instance slots.
  All published descriptors and functions are frozen. Own string keys match by
  exact UTF-16 and own symbols match by identity. Lookup of a missing or inherited
  property returns None.
- **INTRINSIC-V5-CLOSED-1** Close every descriptor and prototype edge within v5,
  including lifted v4 rows. References to the same object compare and hash alike.
  Metadata lookup requires no VM, guest call or backing-store operation.
- **INTRINSIC-V5-HOST-1** Linking and querying this view in a
  `wasm32-wasip1` executable requires no `wasi_snapshot_preview1.random_get`.
- **INTRINSIC-V5-GLOBALS-1** Reuse the exact v4 initial global recipes, protected
  names and well-known symbol identities and order. Both added methods are reached
  by descriptors on the existing canonical Promise prototype.

## Vectors

- **INTRINSIC-V5-ID-1** Enumerate all names, project each shared row to v4,
  and check the two identity differences and reverse lookup. Reject case changes,
  embedded NUL, UTF-8 BOM, leading whitespace and trailing whitespace.
- **INTRINSIC-V5-SHAPE-1**, **INTRINSIC-V5-CLOSED-1** Query the five ordered
  Promise.prototype keys and each method's two ordered keys, call policy and
  prototype. The two name strings differ and both length values are Number one.
  All descriptor flags are false. Promise.prototype.catch has no own call,
  prototype, or Symbol.toStringTag property. Each inherited object reference
  resolves to its v5 identity.
- **INTRINSIC-V5-GLOBALS-1** Compare all global recipes, protected names and symbol
  rows with v4. **INTRINSIC-V5-HOST-1** Inspect the imports of the linked Wasm
  metadata check and execute it using the browser host.

## Integration boundary

The [Promise method registry](../registries/script-promise-methods.md) supplies
profile selection, guest behavior, persistence and metering.

## Decisions

The [Promise method manifest compatibility decision](../decisions/promise-method-manifest-compatibility.md)
governs the separate manifest and bridge.

## Open questions

None for the manifest metadata.
