---
id: intrinsic-manifest-v28
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-JSON
depends: [intrinsic-manifest-v27]
sources: [upstream:ecma262-json-parse, upstream:ecma262-json-stringify, upstream:hardenedjs]
---

# Locked intrinsic manifest v28

## Contract

The reserved profile 61 tuples select `locked-realm-bootstrap-v28`.
The leaf adds the ordinary JSON namespace and its two native methods to the
complete v27 graph.
The [guest JSON contract](json-guest-family.md) governs native execution,
metering and checkpoint admission.
The generated metadata supports exact lookup without a guest VM, storage
backend or host service.

### Rust package and targets

The package is `pigiron-intrinsic-manifest-v28` at `gen/intrinsic-manifest-v28`,
version `0.0.0`, Rust edition 2024, unpublished.
Its sole direct dependency is `pigiron-intrinsic-manifest-v27` at
`../intrinsic-manifest-v27`.
Build a safe library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets.
Disable the library's unit-test and doctest targets.
Register the separate integration test target `checks` at `check/checks.rs`.

### Public declarations

In the signatures below, `v27` refers to `pigiron_intrinsic_manifest_v27`.
Reexport `Dispatch`, `Key`, `ScalarSlot`, `SymbolId`, `symbol` and `symbols` from v27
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
pub const PROFILE: &str = "locked-realm-bootstrap-v28";

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v27(id: v27::Id) -> Self;
    pub fn as_v27(self) -> Option<v27::Id>;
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
Its `Id` exposes `from_v26` and `as_v26` in place of the v28 lift and projection.
String and symbol descriptor queries search only the given object's own descriptors.
All returned references are to immutable manifest data.

## Requirements

- **INTRINSIC-JSON-ID-1** Enumerate exactly 234 distinct canonical intrinsic
  names in UTF-8 byte order.
  The contiguous new names `JSON`, `JSON.parse` and `JSON.stringify`, in that order,
  follow all inherited names beginning with `Iterator` and precede `Map`.
  Each has its own identity and has no v27 antecedent.
  The inherited canonical-name Value encoding uses the bytes `07 11` followed by
  the exact UTF-8 name for all three references, including the ordinary namespace.
  The v28 Rust identity representation is independent of that encoding.

- **INTRINSIC-JSON-LIFT-1** Lift all 231 v27 IDs injectively.
  The `from_v27` and `as_v27` methods are inverse for every inherited ID.
  Preserve their canonical names, prototype links, call and construct dispatch,
  extensibility and scalar slots.
  Preserve the exact order, keys, attributes and values of every inherited own row.
  Translate all referenced IDs in prototype links, data Values and both accessor
  positions into the v28 graph while preserving all aliases and optional absences.
  No inherited object gains an own row.

- **INTRINSIC-JSON-SHAPE-1** Give `JSON` prototype `Object.prototype`, absent call,
  absent construct, no scalar slot and `extensible: false`.
  Its complete own descriptor sequence is as follows.

  | Key | Value |
  | --- | --- |
  | String `parse` | Object `JSON.parse` |
  | String `stringify` | Object `JSON.stringify` |
  | Symbol `toStringTag` | String `JSON` |

  The Symbol row uses the inherited canonical well-known identity returned by
  `symbol("toStringTag")`.
  All three rows are nonwritable, nonenumerable and nonconfigurable data properties.
  Each method has prototype `Function.prototype`, native call, absent construct,
  no scalar slot and `extensible: false`.
  Its only own keys are the Strings `length` and `name`, in that order.
  Both are nonwritable, nonenumerable and nonconfigurable data properties.

  | Canonical identity | `length` Number bits | `name` String |
  | --- | --- | --- |
  | `JSON.parse` | `0x4000_0000_0000_0000` | `parse` |
  | `JSON.stringify` | `0x4008_0000_0000_0000` | `stringify` |

- **INTRINSIC-JSON-GLOBALS-1** Expose exactly 32 global recipes.
  Insert the String name `JSON` immediately after `Iterator` and before `Map`.
  The recipe value is `GlobalValue::Static(Value::Object(id))`, with the ID of
  the exact canonical `JSON` namespace, and all three flags false.
  Preserve the complete order, names and flags of the 31 inherited recipes and
  lift their static references.
  Retain the dynamic compartment global and compartment constructor recipes.
  Extend the protected-name predicate only by the exact UTF-16 spelling `JSON`.
  Preserve the complete set of 13 well-known Symbol identities, lookup semantics
  and enumeration order.

- **INTRINSIC-JSON-QUERY-1** Compare intrinsic and Symbol names by exact UTF-8
  bytes and compare own String keys and protected names by exact UTF-16 units.
  Own queries return only descriptors of the requested owner.
  Return immutable manifest data.
  Prefix and suffix forms, case variants, NUL, BOM and unpaired surrogate
  modifications of the new names or keys do not alias the new registrations.
  The namespace's tag is discoverable via its Symbol key, with no String alias.
  The v27 intrinsic lookup and global recipes contain none of the three additions.

- **INTRINSIC-JSON-ROUTE-1** Both reserved profile 61 variants use the same
  initial global and intrinsic graph.
  Authorized compartment bootstrap exposes the same canonical namespace and
  method identities from the static recipe.
  Dispatch `JSON.parse` and `JSON.stringify` by the resolved callable's canonical
  identity, with the same route for direct property calls and borrowed references.
  A borrowed call ignores its receiver and requires no lookup of the `JSON` binding.
  The namespace has no callable route and none of the three identities has a
  construct route.
  The dependent guest contract owns the runtime application and qualification of
  these routes, including profile-specific reference admission.

## Vectors

| Probe | Expected |
| --- | --- |
| Enumerate v27 and v28 independently | 231 and 234 IDs, respectively, with exact byte sort and only the three named additions |
| Project every inherited ID and walk all prototype, data and accessor edges | Inverse lifts, identical ordered descriptors and scalar slots, identical dispatch and preserved aliases, no projection for the three additions |
| Compare complete descriptors for the namespace and methods against exact literals | Exact prototypes, dispatch, extensibility, absent scalar slots, key order, flags, lengths and names |
| Query all global recipes, protected names and Symbols | One static frozen JSON slot in the named position, inherited recipe and Symbol equality and only exact JSON protection added |
| Probe new canonical names, wrong owners, inherited keys and near misses | Exact lookups only, including Symbol-only tag lookup, and no new v27 names |
| Under the dependent guest contract, look up JSON in authorized compartments and invoke named or borrowed references | Same namespace and callable identities, existing guest TypeError for absent call or construct routes, and the same native dispatch after local shadowing of the global binding |
| Under the dependent guest contract, save and reopen all three references | Canonical names and identities survive in profile 61, and profile 60 rejects those references |

Use independent predecessor enumeration and explicit expected literals for new
IDs, rows, fixed descriptor flags, dispatch metadata and global order.
Qualify semantic mutations for enumeration, missing or colliding IDs, lift or
projection, ownership and order, descriptor and extensibility flags, prototype
and dispatch roles, name and length, Symbol identity, and global and protection
drift in the leaf checks.

## Decisions

[Reserve the profile and lock the JSON namespace graph](../decisions/json-guest-admission.md).
Use the frozen attribute policy of [manifest v27](intrinsic-manifest-v27.md).

## Open questions

None for the manifest metadata.
