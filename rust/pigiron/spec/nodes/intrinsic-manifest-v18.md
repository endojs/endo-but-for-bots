---
id: intrinsic-manifest-v18
kind: behaviour
target: rust
world: closed
prefix: INTRINSIC-V18
depends: [intrinsic-manifest-v17]
sources:
  - upstream:ecma262-regexp-construction
  - upstream:ecma262-regexp-execution
  - upstream:ecma262-regexp-protocols
  - upstream:ecma262-integrity
  - upstream:hardenedjs
---

# Locked intrinsic manifest v18

## Contract

Script profile 43 selects `locked-realm-bootstrap-v18` as specified in the
[Script RegExp registry](../registries/script-regexp.md).
Lift v17 bijectively.
Preserve every prior object's prototype, dispatch roles, extensibility, scalar slot,
ordered own descriptors and values, including predecessor accessor edges and absent slots.
Lift all object-bearing edges through the same bridge.
Existing objects receive zero new keys or prototype edges.
In particular, the objects named `Object.prototype`, `Function.prototype`,
`String.prototype` and `Symbol` keep their lifted shapes, and the existing inert
function constructor link is preserved.
The inherited v17 lockdown contract and its profile routing still apply.

### Added objects and own descriptors

The exact canonical IDs are the 16 rows in the first column.
Their order here is their relative order in the complete byte-sorted enumeration.
They comprise one constructor, one ordinary prototype, three methods and eleven getters.
Each is nonextensible and has no scalar slot.
Each callable starts with own `length` and `name` data properties in that order,
with the Number and String in the table.
Only `RegExp` has further own properties.
All data descriptors have writable, enumerable and configurable false.
All accessors have enumerable and configurable false and an absent setter.
A dash denotes an absent slot or inapplicable function metadata.

| Canonical ID | Prototype ID | Call / construct | Length | Function name |
| --- | --- | --- | --- | --- |
| `RegExp` | `Function.prototype` | Native / Native | 2 | `RegExp` |
| `RegExp.get [@@species]` | `Function.prototype` | Native / — | 0 | `get [Symbol.species]` |
| `RegExp.prototype` | `Object.prototype` | Absent / absent | — | — |
| `RegExp.prototype.exec` | `Function.prototype` | Native / — | 1 | `exec` |
| `RegExp.prototype.get dotAll` | `Function.prototype` | Native / — | 0 | `get dotAll` |
| `RegExp.prototype.get flags` | `Function.prototype` | Native / — | 0 | `get flags` |
| `RegExp.prototype.get global` | `Function.prototype` | Native / — | 0 | `get global` |
| `RegExp.prototype.get hasIndices` | `Function.prototype` | Native / — | 0 | `get hasIndices` |
| `RegExp.prototype.get ignoreCase` | `Function.prototype` | Native / — | 0 | `get ignoreCase` |
| `RegExp.prototype.get multiline` | `Function.prototype` | Native / — | 0 | `get multiline` |
| `RegExp.prototype.get source` | `Function.prototype` | Native / — | 0 | `get source` |
| `RegExp.prototype.get sticky` | `Function.prototype` | Native / — | 0 | `get sticky` |
| `RegExp.prototype.get unicode` | `Function.prototype` | Native / — | 0 | `get unicode` |
| `RegExp.prototype.get unicodeSets` | `Function.prototype` | Native / — | 0 | `get unicodeSets` |
| `RegExp.prototype.test` | `Function.prototype` | Native / — | 1 | `test` |
| `RegExp.prototype.toString` | `Function.prototype` | Native / — | 0 | `toString` |

The last two own keys of `RegExp` are the string `prototype`, a data edge to
`RegExp.prototype`, and the existing well-known Symbol.species, an accessor with get
identity `RegExp.get [@@species]`.
This getter returns its exact receiver, including undefined and primitives.

`RegExp.prototype` is an ordinary object without an instance brand or instance slots.
Its complete ordered own keys and descriptor targets follow.
Every key in this table is a guest String.

| Own key | Descriptor | Target ID |
| --- | --- | --- |
| `constructor` | Data | `RegExp` |
| `exec` | Data | `RegExp.prototype.exec` |
| `dotAll` | Getter | `RegExp.prototype.get dotAll` |
| `flags` | Getter | `RegExp.prototype.get flags` |
| `global` | Getter | `RegExp.prototype.get global` |
| `hasIndices` | Getter | `RegExp.prototype.get hasIndices` |
| `ignoreCase` | Getter | `RegExp.prototype.get ignoreCase` |
| `multiline` | Getter | `RegExp.prototype.get multiline` |
| `source` | Getter | `RegExp.prototype.get source` |
| `sticky` | Getter | `RegExp.prototype.get sticky` |
| `test` | Data | `RegExp.prototype.test` |
| `toString` | Data | `RegExp.prototype.toString` |
| `unicode` | Getter | `RegExp.prototype.get unicode` |
| `unicodeSets` | Getter | `RegExp.prototype.get unicodeSets` |

The ten prototype getters and the constructor species getter use the same descriptor
representation as the inherited native accessors.
The canonical prototype inherits `valueOf` from `Object.prototype`.
Methods and getter functions inherit function behavior through `Function.prototype`,
including its constructor link to `InertFunction`.
The canonical RegExp prototype has no own `lastIndex`.
On that prototype the individual flag getters return undefined, the source getter returns
`(?:)`, and the generic flags getter returns the empty String.
Borrowed flag and source getters distinguish this exact prototype from its unbranded
descendants.
The Script registry owns native call and construction algorithms, including the brand
check, generic accessors and methods, and new-target prototype selection.

### Globals, symbols and graph closure

Append one recipe after the final v17 recipe, `lockdown`.
The exact name is `RegExp` and its value is `GlobalValue::Static(Value::Object(id))`
with the canonical `RegExp` ID.
Its writable, enumerable and configurable flags are false.
Preserve the entire earlier recipe prefix, including relative order and late-bound
compartment recipes.
The protected set is exactly the v17 set plus the UTF-16 units
`[0x0052, 0x0065, 0x0067, 0x0045, 0x0078, 0x0070]`.
Both host and guest compartment provisioning use the selected set before staging,
and initial-global installation uses the selected recipe order.
The inherited per-recipe provisioning charge includes the appended entry in profile 43.

Reuse the complete v17 symbol registry, order and well-known symbol identities.
In particular, Symbol.match remains available for ordinary IsRegExp lookup and a
user-defined Symbol.match property can affect that lookup.
The native prototype has no own Symbol.match, Symbol.matchAll, Symbol.replace,
Symbol.search, Symbol.split or Symbol.toStringTag.
Instance Object.prototype.toString branding uses the RegExp instance brand and the
inherited Symbol.toStringTag override rule, with no new tag descriptor.
The deferred String methods `match`, `matchAll`, `replace`, `replaceAll`, `search`
and `split`, the RegExp String Iterator, `RegExp.escape` and Annex B `compile` add
neither descriptors nor canonical names in this slice.

Reserve the full identity set before resolving links, including both directions of the
constructor/prototype descriptor cycle.
Publish the locked graph only once complete.
Prototype links terminate at null, and every prototype, descriptor value and getter or
setter identity refers to a member of the selected graph.
Native harden can treat certified intrinsic objects as terminals, including this cycle.
Descriptor inspection and harden do not call the getters.
All compartments of one isolate share these intrinsic objects without guest allocation,
per-compartment homes or stored intrinsic property records.
Fresh branded instances remain outside the certificate.
Harden follows their ordinary descriptor graph and freezes their ordinary `lastIndex`
without replacing the instance or its brand.

### Rust API and routing

Use the [v17 interface](intrinsic-manifest-v17.md#contract) with the shared
`Dispatch`, `Key`, `SymbolId` and `ScalarSlot` types and the existing layout of
revision-local identity-bearing types.
Set `PROFILE` to `locked-realm-bootstrap-v18`.
Expose `Id::from_v17(v17::Id) -> Id` and `Id::as_v17(self) -> Option<v17::Id>`.
Every predecessor ID round-trips and precisely the 16 added IDs have no v17 projection.
`objects()` is the lexicographic byte-sorted merge of the 16 spellings and the full v17
enumeration, with no duplicates.
Numeric positions, discriminants and addresses have no wire meaning.

Compare canonical names as exact UTF-8 bytes in `intrinsic(&str)`.
The ASCII spellings displayed in the ID table specify the corresponding exact UTF-16
units as well, one unit per displayed character including each space, dot and bracket.
`own_string(Id, &[u16])` compares exact UTF-16 keys, including malformed or unmatched
queries, and `own_symbol(Id, SymbolId)` uses identity in the existing registry.
Both are own-only metadata queries.
Do not trim, normalize, recase or interpret a string as symbol syntax.
For example `RegExp.get [Symbol.species]`, `RegExp[@@species]`,
`RegExp.prototype.flags`, `%RegExp%` and `%RegExp.prototype%` are misses.
A property edge or runtime function name does not define a second canonical spelling.

Use `Property::Accessor { get: Some(id), set: None }`.
The shared Rust metadata and the VM bridge already carry optional getter/setter object
IDs, while the own-key trait only carries keys and enumerability.
Keep accessor resolution in the descriptor path and invoke a getter only in an
ordinary guest Get with the original receiver.
A missing setter is an absent slot, exposed as undefined by descriptor reflection.
For the global delta extend the v18 recipe iteration and protect-name predicate together.
Inheriting v17's unmodified protection function would omit the new binding.

Creation, dispatch, reflection, reference validation, reopen and typed transfer use the
manifest selected by the enclosing executable or checkpoint tuple.
Native call and construct route by the exact canonical identity and role in that view.
Give all 16 additions the existing `07 11` canonical native-reference form followed by
the complete UTF-8 ID bytes, with zero new compact selectors.
Profiles through 42 keep their original manifests and reject the new references.
Earlier references retain their existing canonical names, encodings and interpretation
under their selected views.
The standalone metadata leaf supplies the graph only.
The profile needs its separate VM integration and qualification before advertising v18.

## Requirements

- **INTRINSIC-V18-ID-1** — Merge and project the complete identity tables with exact
  name admission, profile isolation and stable native-reference bytes.
- **INTRINSIC-V18-SHAPE-1** — Supply all ordered descriptors, exact string and symbol
  queries, native roles, scalar slots and shared graph edges specified above.
- **INTRINSIC-V18-GLOBALS-1** — Ship the exact global recipe and protection delta,
  preserve the predecessor prefix and reuse the symbol registry.
- **INTRINSIC-V18-REALM-1** — Every prototype, global and accessor edge resolves within
  the selected manifest. Repeated lookups of a shared alias return the same ID, including
  the RegExp constructor/prototype cycle and the reflected methods and getters.

## Vectors

Author expected additions, descriptor sequences, Unicode queries and reference bytes
independently of the generated leaf.
Read the predecessor table through its own API and compare each field after lifting,
including accessor IDs, symbol descriptors, recorded recipe order and scalar slot values.

- **INTRINSIC-V18-ID-1.**
  Compare the complete sorted enumeration to an independent merge.
  Round-trip every lifted ID and find exactly 16 projection misses.
  For each addition reject suffix NUL, prefix BOM, case variants and extra boundary spaces.
  Reject runtime function names or property paths in place of getter IDs.
  Compare the exact constructor and species getter encodings below.
  Admit all 16 references in 43 and reject them through 42.
  Reject malformed UTF-8, extra bytes and unassigned selectors in 43.
  Check inherited compact and named references under their original encoding rules.

  ```text
  07 11 52 65 67 45 78 70
  07 11 52 65 67 45 78 70 2e 67 65 74 20 5b 40 40 73 70 65 63 69 65 73 5d
  ```

- **INTRINSIC-V18-SHAPE-1.**
  Compare full own descriptors and order, including eleven accessor edges, absent setters,
  exact Number and String values, and native call and construct roles.
  Traverse both directions of the constructor/prototype cycle.
  Verify inherited `valueOf` is absent from metadata own lookup and reachable by guest Get.
  Accept exact `unicodeSets` and miss `UnicodeSets`, `unicodeSets\u0000` and queries
  prefixed by U+FEFF or a lone surrogate.
  Distinguish Symbol.species from string keys `species`, `@@species` and `Symbol.species`
  and from a fresh symbol with the same description.
  Verify the absence of deferred protocol methods, escape and iterator aliases.
- **INTRINSIC-V18-GLOBALS-1.**
  Compare the full predecessor recipe prefix followed by the frozen `RegExp` data recipe.
  Verify the exact protected set, including historical names.
  Miss `regexp`, `RegExp\u0000`, `RegExp\ud800` and BOM-prefixed `RegExp`.
  Exercise exact protected endowment rejection at both native entry paths and accept
  a valid unrelated name.
- **INTRINSIC-V18-REALM-1.**
  Traverse the constructor/prototype cycle in both directions.
  Resolve each method and getter by descriptor and canonical ID and compare identities.
  Verify every object-valued recipe, prototype and descriptor edge names an enumerated ID.

### Guest integration vectors

  The [guest profile](regexp-profile.md) owns live checks for REPROFILE-REALM-1 and
  REPROFILE-WIRE-1, including hardening, authority and native reference decoding.
  Compare own-key order on the constructor, prototype, all callables and both compartment
  globals.
  Verify frozen descriptors and alias identity across compartments and restart, including
  a saved reflected getter and a saved method.
  Call the reflected species getter on a primitive and an object to check receiver identity.
  Construction through every method or getter throws TypeError.
  Check the unbranded canonical prototype exceptions against a distinct unbranded descendant.
  Check branded literal and constructor prototype edges and strict write rejection on
  `lastIndex` after harden.
  Verify descriptor inspection and harden leave accessor hooks uncalled.
  Replay profile 42 cases under their original manifest and schedule.

## Decisions

[RegExp manifest compatibility](../decisions/regexp-manifest-v18.md).

## Open questions

None for the manifest.
The Script roadmap tracks the independent guest result-projection decision and the
profile's integration and release obligations.
