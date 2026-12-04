---
id: intrinsic-manifest-v29
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-PROXY
depends: [intrinsic-manifest-v28]
sources: [upstream:ecma262-proxy-constructor, upstream:ecma262-reflect-methods, upstream:ecma262-object-assign, upstream:ecma262-object-is-sealed, upstream:ecma262-object-seal, upstream:ecma262-object-built-in-metadata, upstream:hardenedjs]
---

# Locked intrinsic manifest v29

## Contract

Extend the frozen v28 manifest with the Proxy constructor, Proxy.revocable and the
remaining Reflect methods, and expose the three Object methods required for
Proxy dispatch qualification in both reserved profile 62 variants.
The [guest contract](proxy-guest-family.md) specifies their execution.
Manifest lookup requires no compartment, store, or guest execution.
All names below are case-sensitive.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v29` at `gen/intrinsic-manifest-v29`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is `pigiron-intrinsic-manifest-v28` at
`../intrinsic-manifest-v28`.
Build a safe library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v28` refers to `pigiron_intrinsic_manifest_v28`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v28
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
pub const PROFILE: &str = "locked-realm-bootstrap-v29";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v28(id: v28::Id) -> Self;
    pub fn as_v28(self) -> Option<v28::Id>;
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
Its `Id` exposes `from_v27` and `as_v27` in place of the v29 lift and projection.
String and symbol descriptor queries search only the given object's own descriptors.
All returned references are to immutable manifest data.

## Requirements

- **INTRINSIC-PROXY-ID-1** Enumerate exactly 249 intrinsic IDs in UTF-8 byte order.
  Add two IDs named `Proxy` and `Proxy.revocable` and ten IDs named `Reflect.<method>`
  from the Reflect table below.
  Add `Object.assign`, `Object.isSealed` and `Object.seal` as specified in
  INTRINSIC-PROXY-OBJECT-1.
  The inherited `Object`, `Reflect.apply`, `Reflect.construct` and
  `Reflect.ownKeys` retain their identities under the lift.
  Every v28 ID round-trips through the injective lift and projection.
  Exactly the fifteen additions have no predecessor.
  Each new identity uses the canonical intrinsic name encoding for a persisted Value.

- **INTRINSIC-PROXY-LIFT-1** Preserve the prototype, call and construct roles,
  extensibility and scalar slot of every inherited ID.
  Preserve every inherited own descriptor in order, including its data or accessor
  shape, flags, keys, scalar values, lifted ID edges, accessor absences and aliases.
  The inherited Object and Reflect objects have the only own descriptor extensions,
  in the order specified below.
  The entire thirteen-symbol table retains its original identities and order.

- **INTRINSIC-PROXY-OBJECT-1** Extend the inherited Object constructor with three
  own rows. Its complete own-key sequence contains only String keys, in this order.
  The keys are `length`, `name`, `prototype`, `assign`, `create`,
  `defineProperties`, `defineProperty`, `freeze`, `getOwnPropertyDescriptor`,
  `getOwnPropertyDescriptors`, `getOwnPropertyNames`, `getOwnPropertySymbols`,
  `getPrototypeOf`, `isExtensible`, `isFrozen`, `isSealed`, `keys`,
  `preventExtensions`, `seal`, `setPrototypeOf`.
  The three new rows are nonwritable, nonenumerable, nonconfigurable data properties
  whose values are their distinct `Object.<key>` intrinsics.
  Each method has prototype `Function.prototype`, native call, absent construct,
  no scalar slot, and is nonextensible. Each has only `length` and `name` as
  own keys, in that order, with nonwritable, nonenumerable, nonconfigurable data
  properties. The method name is its unqualified String key.
  The lengths are Number 2 for `assign` and Number 1 for `isSealed` and `seal`,
  stored as exact binary64 bits.

- **INTRINSIC-PROXY-SHAPE-1** The Proxy constructor, Proxy.revocable and the ten new
  Reflect methods have prototype `Function.prototype`, no scalar slot, and are
  nonextensible.
  The constructor `Proxy` has call role `ThrowTypeError` and construct role `Native`.
  Its complete own-key order is `length`, `name`, `revocable` with respective values
  Number 2, String `Proxy`, and the distinct object `Proxy.revocable`.
  Neither the constructor nor its revocable method owns a `prototype` property.
  The method `Proxy.revocable` has native call, absent construct, length 2, and name
  `revocable`.
  Proxy.revocable and the ten new Reflect methods each have exactly the own keys
  `length` and `name`, in that order.
  Every listed own property is a nonwritable, nonenumerable, nonconfigurable data property.
  Lengths use the exact binary64 representation.
  The per-allocation revoker is a guest heap object outside the static manifest.

- **INTRINSIC-PROXY-REFLECT-1** The inherited Reflect namespace has these string
  keys in the indicated order followed by the inherited Symbol.toStringTag row
  with String value `Reflect`. This order is part of the deterministic manifest.
  Every string row refers to the distinct `Reflect.<key>` method with native call,
  absent construct and the given length. Each method's name is its unqualified key.
  The namespace keeps its ordinary prototype, absent call and construct, and locked
  property attributes. There is no separate String alias for the tag.

  | Key in descriptor order | Length | Origin |
  | --- | ---: | --- |
  | apply | 3 | inherited |
  | construct | 2 | inherited |
  | defineProperty | 3 | new |
  | deleteProperty | 2 | new |
  | get | 2 | new |
  | getOwnPropertyDescriptor | 2 | new |
  | getPrototypeOf | 1 | new |
  | has | 2 | new |
  | isExtensible | 1 | new |
  | ownKeys | 1 | inherited |
  | preventExtensions | 1 | new |
  | set | 3 | new |
  | setPrototypeOf | 2 | new |

- **INTRINSIC-PROXY-GLOBALS-1** Insert one static `Proxy` global recipe between
  `Promise` and `RangeError`, giving 33 recipes. Its value is the canonical Proxy
  constructor and its writable, enumerable and configurable flags are false.
  Lift the other recipes in their existing order with the same flags, preserving
  the dynamic global and constructor recipes and the static Reflect identity.
  Protect exactly the v28 protected UTF-16 names plus `Proxy`.

- **INTRINSIC-PROXY-QUERY-1** Resolve canonical UTF-8 names exactly and UTF-16
  descriptor names by complete code-unit sequence. Search only the requested owner's
  descriptors and use Symbol identity for Symbol queries.
  An embedded NUL, suffix, prefix, case change, BOM or lone surrogate does not alias
  a new name or key. Existing queries for unrelated IDs and keys retain their answers.
  Return immutable manifest data across calls. The v28 queries keep their frozen answers.

## Vectors

- Enumerate both versions independently and compare exact sorted names, the fifteen
  distinct additions, inverse operations for all other IDs, and symbol identity.
- Walk every predecessor object, comparing its prototype and complete descriptor
  graph to the lift. For Reflect compare the complete fourteen-row sequence against
  the independent method inventory and the canonical Symbol key.
  For Object compare the complete twenty-row sequence, its three new method edges,
  and exact preservation of the retained rows and constructor metadata.
  Check the three new Object method identities, flags, lengths, names, roles,
  missing own `prototype` properties and absence in v28.
- Inspect each new method's name, arity, flags, dispatch, prototype and own keys.
  Check Proxy against the throw-on-call and native-construction roles, its exact
  revocable edge, and missing prototype. Compare wrong-owner descriptor queries.
- Compare every initial global recipe and protected name against v28 plus the one
  insertion. Look up all new names and keys directly, including UTF-16 near misses.
- Under guest qualification, share Proxy and Reflect identities between authorized
  compartments, persist extracted native method references, and call each by its
  resolved identity after restart.

## Decisions

Use the shared intrinsic and raw heap boundary in
[native Proxy integration](../decisions/proxy-native-integration.md).
The manifest supplies metadata to the admitting successor tuple.
Guest exposure follows the [release qualification](../registries/proxy-guest-qualification.md).

## Open questions

None for the manifest metadata.
