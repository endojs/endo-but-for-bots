---
id: intrinsic-manifest-v19
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-STRING
depends: [intrinsic-manifest-v18]
sources: [upstream:ecma262-string-slice, upstream:ecma262-string-from-char-code, upstream:ecma262-string-built-in-metadata, upstream:ecma262-integrity, upstream:hardenedjs]
---

# Locked intrinsic manifest v19

## Contract

The [String development tuple](../registries/script-string-slice-code-units.md) selects
`locked-realm-bootstrap-v19`. Profiles 43 and 44 select
[locked-realm-bootstrap-v18](intrinsic-manifest-v18.md).
All earlier profiles use their previously selected graphs and schedules.

v19 lifts all 209 v18 identities and adds exactly the two identities below.
These rows give the exact UTF-8 canonical spellings in their relative byte order.

| Canonical identity | Own name | Own length as Number bits | Prototype | Call | Construct |
| --- | --- | --- | --- | --- | --- |
| `String.fromCharCode` | `fromCharCode` | `0x3ff0_0000_0000_0000` | `Function.prototype` | Native | Absent |
| `String.prototype.slice` | `slice` | `0x4000_0000_0000_0000` | `Function.prototype` | Native | Absent |

Each is nonextensible, with no scalar slot and exactly two own keys, `length` then
`name`. Both are data properties, using `NumberBits` and `String` respectively,
with writable, enumerable and configurable all false. The locked attributes and
extensibility follow the inherited v18 integrity policy. The pinned ECMA-262
clauses provide the callable metadata and algorithm: fromCharCode specifies
length 1 explicitly, while slice has two required formal parameters.

Add a data property to `String` keyed `fromCharCode` and one to `String.prototype`
keyed `slice`, each with its corresponding object identity as the value and all
three attributes false. The complete own-key orders on the two owners are:

| Owner | Ordered own keys |
| --- | --- |
| `String` | `length`, `name`, `prototype`, `fromCharCode` |
| `String.prototype` | `length`, `constructor`, `slice`, `toString`, `valueOf`, Symbol.iterator |

The iterator key retains the existing symbol ID and its value
`String.prototype[@@iterator]`. Preserve every other v18 property in its old
position relative to the retained keys and preserve its descriptor kind, flags and
value. Preserve each retained object's prototype, call and construct roles,
extensibility and scalar slot, including absent slots. Lift all object-bearing
edges, including both optional accessor slots. Every prototype, descriptor and
global edge resolves in the selected graph, and prototype chains terminate at null.
Reserve identities before resolving links and publish only the complete locked graph.

Preserve the 30 v18 initial global recipes in identical order with identical attributes,
static primitives and late-bound recipe variants. Lift the identity in every static
object recipe. Preserve the exact v18 protected-name predicate over all UTF-16 inputs,
including existing protection for `String` and `RegExp`. Both compartment entry
paths keep the inherited protection-before-provisioning rule and per-recipe debits.
Reuse the same 13 well-known symbols, with identical order, names and identities.
There are zero new globals, protected names, symbols, accessors or scalar slots.

## Standalone Rust API

The native safe-Rust leaf is `pigiron-intrinsic-manifest-v19` with direct dependency
`pigiron-intrinsic-manifest-v18`. Re-export v18's identical `Dispatch`, `Key`,
`ScalarSlot`, `SymbolId`, `symbol` and `symbols`, including the existing symbol
traits and `SymbolId::name(self) -> &'static str`. The symbol functions have signatures
`symbol(&str) -> Option<SymbolId>` and `symbols() -> &'static [SymbolId]`.

```rust
pub const PROFILE: &str = "locked-realm-bootstrap-v19";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id(/* opaque */);

impl Id {
    pub fn name(self) -> &'static str;
    pub fn from_v18(id: v18::Id) -> Self;
    pub fn as_v18(self) -> Option<v18::Id>;
}

// Each of the following types implements Clone, Copy, Debug, Eq and PartialEq.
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
```

`Id::from_v18` is injective and preserves canonical spelling. `as_v18` is its
inverse on the lift and returns `None` for precisely the new IDs. Equality
identifies the canonical object within the revision and equal IDs hash alike.
Ordinals, discriminants, hash outputs and addresses carry no wire meaning.
`objects()` enumerates the exact duplicate-free byte-sorted merge. `intrinsic`
uses exact UTF-8 bytes. `own_string` compares exact UTF-16 units and
`own_symbol` compares the registry identity. Both lookups are own-only. They
return the same descriptor as the ordered own row by value and accept even
unmatched or ill-formed UTF-16 queries as ordinary misses. Apply no recasing,
normalization, trimming or interpretation of string keys as symbols. A
function's own name and its property edge supply no alternate canonical spelling.

## VM bridge and reference routing

Implement the v19 branch of the selected `RealmManifest` view. It uses the
inherited conversion traits for v19's revision-local metadata:
`From<v19::Id> for Id`, `From<v19::Value> for Value`,
`From<&v19::OwnProperty> for OwnProperty`,
`From<&'static v19::Object> for ObjectShape`, and `From<&v19::Global> for Global`.
Here each destination is the existing VM metadata type. Map each ID to the exact
admitted canonical name and all object-bearing edges through that mapping.
Preserve scalar bits, symbol identity, late-binding markers and optional accessor
slots. Implement the existing `OwnKeys` trait for `v19::Object`: `len` is the row
count and `key(i)` returns that row's key and enumerability in order. Ordinary
descriptor lookup uses the selected string or symbol query and does not invoke
accessors. Accessor calls continue through ordinary guest Get with the original
receiver. The existing VM metadata conversion macro can provide these bridges.

Resolve dispatch in the selected graph by exact canonical name and role.
The native call targets are the [two String algorithms](string-slice-code-units.md).
The absent construct role produces the ordinary nonconstructor TypeError.
Both functions inherit the existing inert Function constructor link via
`Function.prototype`. Install shared, certified intrinsic identities across
compartments in an isolate under the inherited lockdown scheme. Hardening treats
certified intrinsics as terminals. Neither function requires a guest allocation
record, a compartment-specific home, a capability, a host callback or dynamic eval.

Encode the two additions in the existing named native reference form `07 11`
followed by the exact nonempty canonical UTF-8 name, without a terminator or a
new compact selector. Use the usual enclosing record framing and authenticate and
select the tuple before reference admission, including on reopen and typed transfer.
Each addition is admissible in profile 45. Records bearing either addition under
profiles through 44 are rejected. All retained compact and named forms keep their
previous bytes, meanings and profile admission. The metadata crate supplies the
graph. The Script VM owns the codec, persistence, and call and construction behavior.

## Requirements

- **INTRINSIC-STRING-ID-1** Supply the exhaustive versioned identity catalogue, exact
  lookup, predecessor bridge, and canonical profiled reference admission above.
- **INTRINSIC-STRING-SHAPE-1** Supply the closed immutable graph, exact descriptors,
  lookup semantics, scalar slots, dispatch roles, global and protected-name recipes,
  symbols and native VM bridge above.

## Vectors

Build expected rows, names, query units and reference bytes independently of v19.
Use the v18 public API as the predecessor oracle.

- **SCM-01 (INTRINSIC-STRING-ID-1).** Check that the exact merge has 211 IDs, with
  the local span at zero-based positions 172 through 178 equal to
  `String`, `String.fromCharCode`, `String.prototype`, `String.prototype.slice`,
  `String.prototype.toString`, `String.prototype.valueOf`,
  `String.prototype[@@iterator]`. Check name/ID round trips, pairwise-distinct
  equality across the lift and equal hashes from each lookup/lift pair. Exactly
  the two additions lack a projection. Both are absent from v18. Miss
  `fromCharCode`, `slice`, `String.fromCharcode`, `String.prototype.Slice`,
  `String[.fromCharCode]`, and variants of either exact name with boundary spaces,
  leading U+FEFF or trailing U+0000.
- **SCM-02 (INTRINSIC-STRING-SHAPE-1).** Traverse every lifted row, comparing roles,
  slots, prototype, extensibility and ordered descriptors with the predecessor,
  including both optional accessor edges. On the two owners compare the two exact
  insertions and their frozen flags. Compare both functions to the fixed table,
  including their metadata, empty scalar slots and absent own `prototype` and
  `constructor`. Resolve every object-bearing edge, including global recipes.
  Compare all 30 recipes and 13 symbols with the predecessor. Compare the exact
  protected set to the predecessor, exercising `String`, `RegExp`, `eval`,
  `fromCharCode`, `slice`, and BOM, NUL, lone-surrogate and case variants.
- **SCM-03 (INTRINSIC-STRING-SHAPE-1).** Query `fromCharCode` with
  `[0066 0072 006f 006d 0043 0068 0061 0072 0043 006f 0064 0065]` and
  `slice` with `[0073 006c 0069 0063 0065]` (hex UTF-16). The owner hits, the
  other owner misses and each of a trailing zero, leading FEFF, leading D800
  and case change misses. Query Symbol.iterator on the prototype by symbol ID
  and check its preserved edge. All three string keys `iterator`, `@@iterator`,
  and `[Symbol.iterator]` miss. Function `call` is absent from own metadata and
  guest Get reaches the inherited Function.prototype.call.
- **SCM-04 (INTRINSIC-STRING-ID-1, INTRINSIC-STRING-SHAPE-1).** For both fixed
  records below, admit and round-trip using the profile 45 codec, and reject
  in profiles 43 and 44. Reject `07 11` alone, replacement of its first name
  byte with `ff`, appended `00`, a BOM prefix to the name and `07 12`.
  Check `07 01` still resolves the inherited compact Map reference and
  `07 11 52 65 67 45 78 70` resolves the existing RegExp identity in all
  three profiles. Exercise selected-view admission during SQLite reopen and
  typed checkpoint transfer, including mismatched tuple rejection.

  ```text
  07 11 53 74 72 69 6e 67 2e 66 72 6f 6d 43 68 61 72 43 6f 64 65
  07 11 53 74 72 69 6e 67 2e 70 72 6f 74 6f 74 79 70 65 2e 73 6c 69 63 65
  ```

- **SCM-05 (INTRINSIC-STRING-SHAPE-1).** Compare reflection and own-key order
  with SCM-02 through both compartment entry paths. Fetch the functions through
  ordinary Get and own data descriptor values and compare their identities across
  compartments, harden, and save/reopen. Both reject construction even with an
  alternate new target. Verify that `Function.prototype.constructor` still
  resolves to `InertFunction` and that String calls do not grant dynamic eval or
  access to ambient host authority.

## Decisions

[Successor admission and native work](../decisions/string-slice-code-units-admission.md).

## Qualification

Use isolated safe Rust Cargo checks from the canonical manifest, with an independent
full-graph observer and mutation evidence for incorrect admission, identity bridges,
descriptor order and attributes, and loss of inherited edges. A fresh standalone
lock establishes metadata qualification only. Profile 45 is a separate native
development implementation target. Its VM, replay and Test262 evidence and any
later release selection are governed by the
[String registry](../registries/script-string-slice-code-units.md).

## Open questions

None for the v19 graph or API.
