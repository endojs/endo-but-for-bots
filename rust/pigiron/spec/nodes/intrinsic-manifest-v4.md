---
id: intrinsic-manifest-v4
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V4
depends: [intrinsic-manifest-v3]
---

# Locked intrinsic manifest v4

## Contract

The String iterator development profile selects `locked-realm-bootstrap-v4`.
Derive it from the complete [v3 manifest](intrinsic-manifest-v3.md) by applying
the following replacement and addition, using the inherited manifest notation.

| Identity | Prototype | Own descriptors in order |
| --- | --- | --- |
| String.prototype | Object.prototype | length=0, constructor=String, toString/0, valueOf/0, @iterator/0 |
| StringIteratorPrototype | Iterator.prototype | next/0, @toStringTag="String Iterator" |

`StringIteratorPrototype` names ECMAScript's %StringIteratorPrototype%.
Its call and construct policies are Absent.
It inherits the shared Iterator prototype's identity method and constructor accessor.
Its only own keys are those in the table.
`String.prototype[@@iterator]` and `StringIteratorPrototype.next` are distinct
canonical native functions with Absent construct, prototype `Function.prototype`,
and own length and name in that order.
Both lengths are zero.
The names are respectively `[Symbol.iterator]` and `next`.
Apply the inherited lockdown attributes to all rows.

## Rust contract

Depend on the generated v3 manifest for all predecessor metadata.
Re-export its Dispatch, Key and SymbolId unchanged.
Version the types containing object edges to admit the added identities.

```rust
pub use pigiron_intrinsic_manifest_v3::{Dispatch, Key, SymbolId};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(/* private */);

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v3(id: pigiron_intrinsic_manifest_v3::Id) -> Self;
    pub fn as_v3(self) -> Option<pigiron_intrinsic_manifest_v3::Id>;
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

pub const PROFILE: &str = "locked-realm-bootstrap-v4";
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

- **INTRINSIC-V4-ID-1** — The complete enumeration is the exact byte-sorted merge
  of the v3 enumeration with only `String.prototype[@@iterator]`,
  `StringIteratorPrototype` and `StringIteratorPrototype.next`.
  Use exact UTF-8 lookup, including the bracket spelling of the factory and case
  of the prototype.
  Reject alternative spellings such as `String.prototype[Symbol.iterator]` and
  all three new names through each earlier view.
  Bridge every v3 ID to the same name and identity in v4 with a reversible
  projection for precisely the shared entries.
- **INTRINSIC-V4-SHAPE-1** — Apply only the two table changes and new function rows.
  `String.prototype` retains its empty StringData behavior.
  The native factory is distinct from the shared identity method.
  String, Array and Map Iterator next functions remain distinct.
  The prototype itself has no iterator instance brand.
  Query own string keys by exact UTF-16 code units and symbol keys by identity.
  An own-property query for an inherited or missing key returns None.
- **INTRINSIC-V4-CLOSED-1** — Close every v4 edge within v4, including lifted v3
  descriptors, symbol keys, native functions and prototype references.
  Select the view before lookup, descriptor access or dispatch.
  Compare descriptor references to the same object as equal and hash them alike.
  Metadata queries invoke no guest code and require no VM or backing store.
- **INTRINSIC-V4-HOST-1** — The browser embedding can initialize and query all intrinsic
  metadata without supplying host entropy. Linking and using the manifest in a
  `wasm32-wasip1` executable introduces no `wasi_snapshot_preview1.random_get` import.
- **INTRINSIC-V4-GLOBALS-1** — Reuse v3's ordered global recipes, protected names
  and well-known symbol identities.
  Iterator instance creation and the String prototype link make all additions
  reachable. No global or constructor named StringIterator is installed.

## Vectors

For **INTRINSIC-V4-ID-1** and **INTRINSIC-V4-CLOSED-1**, compare the complete
merged name enumeration and unchanged v3 graph against the predecessor.
The three new names sort as `String.prototype[@@iterator]`,
`StringIteratorPrototype`, then `StringIteratorPrototype.next`.
The v3 projection is absent for each added name.
For **INTRINSIC-V4-SHAPE-1**, compare exact descriptors, own-key order, metadata
and dispatch. The iterator symbol appears after all four String prototype string
keys. The prototype's Symbol.toStringTag is the literal `String Iterator`.
Exercise exact-name failures including case changes, near matches, embedded NUL,
a UTF-8 BOM and leading or trailing whitespace.
For **INTRINSIC-V4-GLOBALS-1**, compare all global recipes, protected names and
symbol rows with v3.
The graph checks require no guest evaluator.

## Integration boundary

The [String iterator registry](../registries/script-string-iterators.md)
governs profile selection, native dispatch, persistent state and guest work.
The v3 manifest remains an independently verified dependency.

## Decisions

- [String iterator manifest compatibility](../decisions/string-iterator-manifest-compatibility.md)
  governs the successor manifest view, identity bridge and browser host imports.

## Open questions

None for the manifest metadata.
