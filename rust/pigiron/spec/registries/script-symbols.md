---
id: script-symbols
kind: registry
target: rust
depends: [script-array-methods, script-object-methods, script-reflection-keys, script-object-rest-spread, script-for-in, script-map-profile, script-map-iteration, intrinsic-manifest-v8, script-wire, heap-point-records, checkpoint-store, turn, fuel, test262]
affects: [LANG-PROFILE-1, LANG-OBJECTS-1, LANG-FUNCTIONS-1, INTRINSIC-LIBRARY-1, HEAP-IDENTITY-1, HEAP-RECORDS-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, MAP-KEY-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Durable guest Symbols

Use ES2025 [Symbol Objects][symbol], [Symbol Language Type][type],
[ToPropertyKey][key], [SetFunctionName][name], [SameValue][same] and
[CanBeHeldWeakly][weak]. Apply the existing [Realm policy](../decisions/realm-capabilities.md):
one shared registry per isolate, stable registered and fresh identities, and
shared frozen well-known intrinsics.

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Guest Symbols (19) | 1 | 1 | 524287 | 19 | `pigiron-script-work-19` | `locked-realm-bootstrap-v8` |

Require feature bits zero through eighteen. Inherit profile 18 grammar, opcodes,
intrinsic metadata and all earlier stored identity forms. Require exact profile
agreement for artifacts, grants, checkpoints and transfer. Select on a fresh
group at an administrative safe point. The Symbol constructor, its required
methods, accessor, prototype and ES2025 well-known properties are already present
in the locked graph. Profile 19 enables their runtime semantics and the dynamic
identities below. It needs no successor manifest or mutable canonical object
records. Existing frozen descriptors, dispatch identities and well-known key
encodings remain unchanged. Older profiles keep their original dispatch and
cannot open or accept the new record forms. There is no implicit checkpoint migration.

## Creation, lookup and conversion

Symbol ignores its receiver and additional arguments. Calling with omitted or
undefined description creates a fresh primitive with absent description.
Otherwise apply ToString once to the first argument, including normal object
coercion with the string hint. An obtained empty String is a present description.
ToString of a Symbol throws TypeError. Any conversion throw propagates without
allocating an identity. Every normal call creates a distinct fresh Symbol, including
two calls with equal descriptions, and it adds no registry entry.
`new Symbol(...)` throws TypeError after ordinary argument evaluation, without
attempting description conversion or allocating an identity. Preserve the
installed ThrowTypeError construct policy and Symbol's normal call brand.

Symbol.for ignores its receiver and extra arguments. Apply ToString once to the
first argument, defaulting to undefined, so omission registers the exact spelling
`"undefined"`. Convert before the registry access. Reentrant coercion can register
the eventual key and the later lookup observes that registration.
Look up the exact UTF-16 code units, including lone surrogates, empty strings,
case, embedded NULs and normalization differences. Return the same registered
primitive for the same key on every hit in an isolate. A miss creates one
registered Symbol whose description is that key. Complete forward registration,
reverse description and allocation together before returning.
A fresh Symbol with the same description and a well-known Symbol with the same
description both compare unequal to the registered Symbol.

Symbol.keyFor requires a Symbol primitive and performs no conversion or unboxing.
Return the associated spelling for a registered Symbol, including an empty key.
Return undefined for fresh or well-known primitives. Other inputs, including
Symbol wrappers, throw TypeError. Borrowing these static methods does not change
their behavior.

The Symbol.prototype description getter, valueOf, toString and Symbol.toPrimitive
use ThisSymbolValue. Accept a Symbol primitive or a genuine ordinary Symbol
wrapper with the internal SymbolData slot. A lookalike and Symbol.prototype
itself lack the slot and throw TypeError. Return undefined for an absent
description and the exact String for a present description. Well-known descriptions
continue to come from the fixed [standard table][well-known], with no registry or
mutable metadata access. Return the held
primitive from valueOf and Symbol.toPrimitive, ignoring the latter's argument.
ToString on the method path returns `"Symbol("` + description + `")"`,
using empty content for absent description. The inherited String size limit
applies to derived text after adding its prefix and suffix.

The language type is Symbol. typeof of the primitive is `"symbol"` and its
Boolean conversion is true. Preserve identity in SameValue, SameValueZero,
strict equality and the Symbol branches of loose equality. Compare handles by
identity and never by description. For loose equality of Symbol x and Object y, evaluate
IsLooselyEqual(x, ToPrimitive(y)). For Object x and Symbol y, evaluate
IsLooselyEqual(ToPrimitive(x), y). Both conversions omit the preferred type.
An overridden @@toPrimitive receives the literal hint "default" for this step
and for the operand conversions of binary addition. It receives "string" for
Symbol constructor description conversion, Symbol.for and ToPropertyKey, and
"number" when ToNumber requests an object conversion. Preserve the ordinary
fallback when @@toPrimitive is absent, including its default preference, and
the inherited error and callback order. Strict equality never coerces.
Arithmetic, numeric conversion, relational
numeric conversion and implicit ToString reject Symbols where required by ES2025.
Explicit `String(sym)` returns SymbolDescriptiveString for a primitive Symbol.
`new String(sym)`, `String(Object(sym))`, and the implicit ToString of a Symbol
use their ordinary conversion paths and throw TypeError in the standard
unmodified cases. ToPropertyKey preserves a Symbol primitive and respects
ordinary ToPrimitive for an Object, so an ordinary Symbol wrapper can yield
its primitive key through the existing Symbol.toPrimitive method.

Object called or constructed with a Symbol primitive produces a fresh ordinary
wrapper with SymbolData and default prototype Symbol.prototype. Every other
admitted operation that needs ToObject uses the same Symbol wrapper semantics.
A private equivalent may elide the wrapper only if its identity, properties and
prototype cannot be observed, with the same logical charges. Generic operations
that expose the Object must use one actual identity, including Array-like receivers.
A wrapper has no own property for its SymbolData, begins extensible, and obeys
ordinary own descriptors, prototype changes, freezing and harden. Borrowed Symbol
methods recognize its slot even if its prototype changes. Ordinary GetV on the
primitive uses the primitive receiver under ECMAScript rules.
Object.prototype.toString uses the existing tag lookup, with the default
inherited `"Symbol"` tag and its normal fallback when that tag is absent.
Other primitive wrappers retain their previous admission and remain release
dependencies where missing.

## Property keys, names and collections

Distinguish exactly three identity domains: well-known tokens, fresh dynamic
IDs and registered dynamic IDs. Fresh and registered dynamic IDs share a single
lineage-scoped nonzero allocation space. A descriptor key or Map key needs the
canonical identity bytes alone. Never fetch its description for equality,
hashing, key order, membership or an ordinary property lookup. Hash tables,
where used, must compare canonical identity bytes on collisions; seeded host
hashing is neither a persisted key nor a source of guest-observable order.
Do not derive identity from object address, home compartment, description,
registry insertion ordinal or lexical spelling.

Integrate dynamic Symbols anywhere an admitted property key can occur:
ordinary definitions and computed methods, Array named properties, Symbol-keyed
accessors, prototype get/set/has/delete, object spread and binding-rest exclusion,
Object.getOwnPropertyDescriptor and the own-key reflection methods.
Use existing property descriptors and a single own-property creation ordinal
space. Reflection orders symbols after all strings and preserves the combined
well-known and dynamic symbol creation order. Replacement keeps position,
delete and recreate assigns a new position, and identical descriptions do not
coalesce keys. Numeric-looking descriptions never become Array indices or change
Array length. String-only APIs and for-in omit all Symbol keys from their output.
For-in still counts the physical symbol slots against its inherited scan quota,
charges the prescribed inspected-slot work and checks their structural key tags,
fixed widths, reverse positions and creation ordinals. A symbol-only slot adds
no visited name, string width, yielded value or snapshot entry. Skip the dynamic
Symbol metadata and text reads for deliberately omitted keys. Apply this same
distinction in other string-only scans where their inherited quotas admit it.
For-in retains inherited shadowing and visited-name rules for strings.
Native harden visits the same Symbol-keyed descriptor edges as String-keyed edges.
It visits the accessor function edges without invoking a getter or setter and
transitively freezes objects reached through dynamic Symbol data descriptors.

SetFunctionName on a dynamic Symbol key uses the immutable description directly.
An absent description yields an empty name component; a present empty description
yields `"[]"`. Other present descriptions are bracketed using exact UTF-16.
Keep ordinary method, data-definition, accessor prefix and anonymous inference
rules from the object-method slice. Read only the selected Symbol text, and do
not perform a guest property Get on the primitive. Bound function naming then
follows its ordinary public name Get.
Apply the ordinary String limit and preserve separate function identity.

Map keys use the existing canonical Value encoding and SameValueZero.
Map set/get/has/delete and saved iteration preserve one entry for one identity,
even across a restart or across compartments, and preserve distinct equal-spelled
fresh Symbols and insertion order. Descriptions and registered spelling do not
become strings when a Symbol is used as a Map key. Set must use the same identity
when its library is admitted. Weak collections remain a separate implementation
dependency. Their eventual CanBeHeldWeakly decision admits nonregistered
Symbols, including well-known ones, and excludes registered Symbols. The registry
never erases a registered identity as part of weak collection activity.

## Canonical point records

All new fixed-width integer fields are unsigned big-endian. Reserve Value tag
`0c` followed by nonzero dynamic Symbol ID u64. Keep the existing well-known
Value tag `0b` and exact name bytes. The tag `0c` admits dynamic fresh and
registered Symbols. The fixed metadata classifies them.
A dynamic Symbol never has a guest object ID or a Native intrinsic identity.

| Space | Key | Record |
| --- | --- | --- |
| Allocation | ASCII `script-symbol` | Last allocated dynamic Symbol ID u64. Absence means zero. |
| Execution | ASCII `script-symbol-meta/` then dynamic ID u64 | Kind u8 then text code-unit count u32. Kind 0 is fresh absent, 1 fresh present, 2 registered. |
| Execution | ASCII `script-symbol-text/` then dynamic ID u64 | Exact UTF-16BE code units, no separate length prefix. |
| Execution | ASCII `script-symbol-registry/` then exact key UTF-16BE | Registered dynamic ID u64. |
| Heap | Existing object metadata key for a wrapper | Exact one-byte brand `11`. |
| Execution | ASCII `script-symbol-wrapper/` then wrapper object ID u64 | One canonical Symbol Value for SymbolData. |
| Heap | `17` then owner object ID u64 then dynamic Symbol ID u64 | The ordinary own property descriptor record for that dynamic key. |

Hexadecimal bytes above are in the owning record namespace. Dynamic descriptor
own-index suffixes are `17` followed by dynamic Symbol ID u64. Use the same dense
own-index slots and reverse position records and preserve its shared ordinal
space. Well-known descriptor key prefixes, including the species special case,
remain byte-for-byte unchanged. A dynamic Symbol with description `"species"`
uses the dynamic prefix, not the well-known special case.
SymbolData uses the canonical Value profile decoder and accepts only the two
symbol encodings. Its separate point stays bounded by the inherited maximum
well-known native name encoding size and keeps ordinary object brand probes
fixed-width. Stage the wrapper allocation and its immutable SymbolData together.
Require a wrapper slot for every branded wrapper and reserve the slot to that
brand. The wrapper has ordinary object kind for language property semantics.
Its internal brand distinguishes it from an object forged with the same
visible prototype. JS ordinary property semantics apply to brands 01 and 11.
Persisted roles requiring a bare ordinary object, including the designated
compartment Global, method HomeObject and private literal target, continue to
require the concrete one-byte brand 01 together with their inherited identity,
ownership and layout checks. Both native dependent use and explicit import
verify the same concrete brand. A genuine Symbol wrapper cannot supply those
roles even when extensible and otherwise visibly ordinary.
No slot or key uses a host pointer, JS name, UTF-8
normalization or hash digest.

An installed allocation counter is exactly eight bytes and nonzero. Counter
exhaustion stops for resources. Read the counter and check absence of both fixed
metadata and text for the candidate ID, including when the new description is
absent. A registration miss already checked absence of the forward spelling
point after completing all conversion callbacks. No other guest work intervenes
before staging. These point checks guard against overwriting selected existing
records. Increment the counter with metadata and any text and registry rows
as one staged operation. A guest throw during coercion occurs
before those changes. Metadata is exactly five bytes with a recognized kind
and a count no greater than the inherited 65,536 String code-unit limit.
Kind 0 requires zero count and no text point. Kinds 1 and 2 require exactly
twice the count in the corresponding text point, including a present empty
record for a zero-length description. Only kind 2 owns a forward registry entry.
A bare registry prefix is the valid empty key.
Registered metadata and text are immutable for the life of the registry and
provide the reverse lookup for keyFor. Allocation high-water state and registered
entries are retained by the durable lineage. No global registry-size cap or
linear scan is needed. Fresh IDs are never reused after successful allocation,
including by future reclamation. Preserve the inherited heap retention policy
for their metadata and live references.

For Symbol.for, read one forward point by encoded spelling. On hit validate
the fixed registered metadata and the exact reverse text against that spelling.
For registered keyFor, read the fixed metadata and text by ID and cross-check
one forward point. No other entries are visited. Fresh keyFor needs only
fixed metadata and well-known keyFor needs none. Description and function-name
creation read only the selected metadata and, when present, its text.
Each selected read is bounded before decoding. A cold runtime operation validates
the selected fixed record and the specific additional records it needs. It does
not scan for orphan records or unrelated identities, or read the allocation
watermark to use an existing ID. A fresh-absent description reads no text point.
A missing, oversized, noncanonical, wrongly tagged or mismatched selected point
is invalid persisted state. Explicit import enforces whole-image invariants.

## Publication, authority and transfer

Share the registry across compartments in the isolate. Reopening that isolate
preserves all committed mappings and exact identities. A guest Symbol can
cross compartments through existing authority-bearing calls, returns and
authorized data structures. It remains a primitive and cannot admit an artifact,
rebind an endowment, bypass capability checks or grant access to an object.
A registered key is intentionally a shared coordination name inside the isolate.
Symbol APIs expose no enumeration of the registry. Separate isolates do not
gain access to each other's registries or arbitrary private handles.
The engine must not use a per-compartment identity counter or namespace.

Stage changes in the current delivery and group. A caught JS throw after a
successful Symbol creation preserves completed effects under the language rules.
Fuel or deterministic resource interruption discards the active delivery's
allocations, registry insertions and effects while retaining earlier sealed
deliveries. Retry from that exact frontier reproduces the same ID assignments
and each source-order coercion. A backend or integrity failure uses the inherited
group-abort and recovery boundary. No host or fuel stop becomes a guest
exception. Provision frozen canonicals from the existing manifest, without
adding them to the mutable registry.

Logical export carries the committed allocation counter, metadata, text,
forward registry points, wrapper slots and all ordinary dynamic-key/Value
references in the same lineage. Import preserves exact IDs and checks unique
canonical forward/reverse pairing and widths, checks each metadata kind against
its allowed rows, and requires a canonical allocation counter at least as large
as every present or referenced dynamic ID whenever any such ID exists.
An otherwise valid positive counter may remain when no live dynamic IDs do.
A fresh-absent ID has neither text nor registration. Fresh-present has text
and no registration. Registered has text and exactly one matching forward entry.
Reject forbidden rows and orphans independently of reachability in the image.

Walk only registered record formats in the explicit import pass: ordinary Values
and symbol property suffixes, Map keys, wrappers, accessor and root records,
retained closure/callback and continuation slots and other admitted Value
positions, including saved computed names and binding-rest exclusions.
Validate dynamic-key descriptors and their dense slots and reverse positions both
ways, checking owner, key ID, ordinal and index. A descriptor must have its exact
dense slot and reverse point, and each such projected slot/reverse must lead to a
matching descriptor. Validate Map dynamic-key entries and their order Values in
both directions with the inherited Map index ownership and ordinals. Validate
role-bearing bare ordinary references with the same concrete brand as native.
No unrelated opaque bytes are treated as symbol records.
Reject orphan text, registry and wrapper records, missing wrapper slots,
dangling or malformed references, and any new namespace, Value tag, wrapper brand
or dynamic key in predecessor images,
even when an extension point occurs by itself. On normal cold reopen and call,
validate only needed points. Authority to import a coherent checkpoint follows
the existing trusted lineage contract, not a string comparison masquerading as
authentication.

## Native work ledger

Inherit instruction, native-call, ordinary property, conversion and guest callback
debits. Bound text and key widths before staging or allocating their representations.
Pay one before each logical registry, counter, metadata or text read or write.
For writes staged together, debit all point work before staging the group.
For a text read, check twice the validated metadata count and debit one credit
per started group of 128 bytes at that width before issuing a read with exactly that byte bound.
Check that the returned record is present and exactly that wide. For text
writes apply the same pre-debit at the checked width before encoding. Empty text pays no variable byte surcharge. A fixed metadata point pays
only its one point debit. Before forming a forward key or comparing its exact
spelling to reverse text, debit one per started group of 64 UTF-16 code units.
Returning a copied description or key pays the inherited String copy charge.
For toString or function names charge the inherited construction cost for the
complete resulting UTF-16 String, including delimiters or prefix, before
materialization. Callback or ToString work remains independently charged.

### Identity checks

Charge identity validation by its semantic operation, independent of where a Value
came from or whether a physical record is cached. There is no durable or
activation-wide validated-handle bit.

- An equality operation validates each distinct dynamic Symbol ID it encounters
  once, in left-to-right operand order when reaching an equality comparison.
  Two identical dynamic operands pay one fixed metadata probe, two distinct
  operands pay two, and one dynamic operand compared to another kind pays one.
  For loose equality, validate a Symbol obtained by coercion when it first
  participates in a comparison. Hold only that equality operation's own
  deduplication state through its abstract-operation steps.
- A Map operation that consumes a key validates the dynamic key once before the
  selected entry lookup. It does not repeat the probe when reusing that key in
  the related entry, order or reverse-index updates. An iteration validates a
  selected dynamic order key once per delivered key. A Map method's ordinary
  value payload is passive transport.
- One property-key operation validates its selected dynamic key once before its
  first descriptor, presence, Set, Delete or definition probe. Its internal
  prototype walk and same-key descriptor updates reuse this check. A separate
  Get or Define with that key starts another operation. Reflection validates one
  dynamic candidate per emitted Symbol result. An identity comparison between
  a candidate and one rest exclusion uses the equality alias rule. A candidate
  omitted by a string-only reader receives no Symbol validation probe.
- Explicit native Symbol operations and wrapper extraction/creation use their
  selected metadata read as the validation for that ID. Within the same
  operation an internal comparison, output copy or spelling lookup does not
  charge a second fixed metadata probe. The subsequent independent operation
  that consumes the returned Symbol validates it under its own rule.

Pure transport of a Value, such as Dup, stack movement, a binding cell read/write,
ordinary data-property value transport, ArgumentList forwarding, capture, or the
copying of an Await operand, does not open a validation scope or issue a fixed
Symbol metadata probe. Value decoders still check the canonical tag and nonzero
ID shape. Type-only tests and ToPropertyKey's preservation of a primitive key
are likewise transport for this purpose. A consumer that subsequently uses the
ID as a key or Symbol validates according to its own rule. A property Store
validates the key and does not independently validate the stored value's ID.

A guest call, including a callback during coercion, starts its own semantic
operations. A reentrant native Symbol, Map or other abstract-operation consumer
does not borrow the caller's operation-local deduplication. On return the
outer operation keeps its own earlier probes. Passing arguments or returning
a Value does not add a probe. Independent operations inside one instruction
retain their respective debits. Await saves only canonical Values and role
evidence. It carries no probe cache to the resumed operation. A cold cache may
perform a physical read and a warm cache may not, but both debit exactly one
for every scheduled fixed metadata probe. No charge depends on memoization,
allocation age, cache state, alias provenance or physical I/O.

A wrapper creation follows inherited boxing/allocation charges, validates a
dynamic Symbol once, and pays one additional credit before writing the
SymbolData point. Extraction checks the wrapper brand with the inherited
object metadata work and pays one before a bounded SymbolData read, then
validates the extracted dynamic ID once. A well-known Symbol never incurs
a dynamic validation. The slot read bound is 129 bytes, one tag and at most
128 bytes of a canonical well-known name. Dynamic slot bytes are exactly nine.
The extra one-credit read or write covers the complete bounded slot, with no
String width debit. Only a valid wrapper is charged for a slot read.

An ordinary registry hit reads its point, fixed metadata and reverse text.
A registered keyFor reads fixed metadata, text and one forward point.
Allocation reads the counter, candidate fixed slot and candidate text slot once
before writing the counter, fixed metadata, optional text and optional forward
entry, with the prior checked forward miss for registration. Each absence probe
costs one fixed credit and has no variable-width copy surcharge. To test text
absence, bound that point read to zero bytes and distinguish a present empty
record from absence. A nonempty result exceeds the bound and is corruption.
No per-registry-size work or charge occurs.

## Acceptance and staging

- Differential source cases cover absent and empty descriptions, equal-spelled
  fresh identity, registered hits after a reentrant ToString, invalid ToString
  inputs, truthiness, conversion and all extraction/boxing paths. Keep exact
  error phases and no-conversion ordering for Symbol construction and keyFor.
  Use an overridden hint-aware @@toPrimitive returning a Symbol. Compare it
  loosely against that Symbol in both operand orders, check strict equality
  without a callback, and exercise binary addition, numeric conversion,
  Symbol(), Symbol.for and ToPropertyKey. Assert the observed hints and errors.
- Test the full descriptor and Map identity cross-product using same-spelled
  fresh pairs, registered, well-known, String lookalikes, ordinary wrappers and
  objects. Observe stable mixed symbolic own-key order, Symbol function names,
  Array length, reflection, accessor calls, delete/recreate, for-in and Map
  insertion/update behavior. Delete a dynamic key so the dense tail relocates,
  then compare Object.getOwnPropertySymbols and object-spread key order with
  well-known and dynamic keys interleaved. Harden an object with a dynamic
  accessor and dynamic data property. Observe zero getter calls and a frozen
  accessor function and data child. Reopen cases where a fresh Symbol's sole retained
  edge is a property key, Map key, wrapper slot, captured cell, or saved Await
  operand. Suspend with an already-coerced dynamic computed key while its
  initializer awaits, and with an already-coerced rest exclusion across Await
  in a later default. Resume with the same key identities and exclusion result,
  with no replay of coercion. Reopen a registry entry with no guest-held alias and rediscover it by
  spelling. Exercise registry identity through authorized calls into a second
  compartment, and isolate independence when using separate lineages.
- For native qualification run a genuine profile 19 Script workload in SQLite:
  provision one isolate, then populate at least one million distinct registry
  spellings with guest Symbol.for in bounded deliveries, using an injective
  spelling scheme and a committed progress counter. Verify the completed
  population by its successful delivery counts and selected keys. Use ordinary
  native calls and store publication rather than injecting generated points.
  Reopen cold and compare an existing hit, a miss and keyFor against a small
  committed control with the same selected spelling widths. Trace exact logical
  read/write point counts and bytes. Registry cardinality must not add a scan,
  lookup, decode or debit. The host measurement may inspect the trace; guest
  code gains no registry enumeration. Run functional restart parity on native
  Memory and the existing browser adapter. No wall-clock threshold substitutes
  for the point trace.
- Compare native warm and reopened executions of `s === s` and `s === t` with
  distinct dynamic IDs for the latter. Excluding surrounding loads and inherited
  instruction costs, expect one and two five-byte metadata probes/debits,
  respectively. Evaluate `map.has(s) && map.get(s) === s` after putting s as both
  key and value: a successful has, get and same-ID equality cost three fixed
  validation probes total. The value return from get adds none. Repeat with t as
  the value to exercise the two-ID comparison and four total probes.
  Persist the same captured closure and Map across cold reopen; compare exact fuel,
  per-operation probes and one-short rollback before retry. Include repeated
  operations in a coercion callback to distinguish inner scopes from the caller.
- In a separate native cold fixture retain a million unrelated ordinary objects
  behind independent roots. Use the same selected receiver, descriptors, Map,
  symbol identities and grants in the small and amplified committed images.
  Perform a dynamic own property read and write, plus symbol-keyed Map get, has,
  update and deletion, through an ordinary delivery, publication and cold reopen
  or Await wake. Keep any legitimately selected relocation slot the same.
  Compare exact selected point counts, widths and charges. No unrelated graph
  read, decode or scan occurs, and no identity-only operation reads Symbol text.
- Substitute a genuine extensible Symbol wrapper for one designated bare ordinary
  reference at a time: compartment Global, method HomeObject and private literal
  target. Also mutate only the private literal target's object tag to 11 while
  leaving its ownership points and operand intact. Native dependent use and
  explicit import reject the wrong concrete kind. Native execution rejects it
  before entering or using the malformed role.
- Fail exact debits before allocation, before text staging and in a reentrant
  conversion after earlier staged output. Retry at the exact complete budget
  and compare ID assignment, output order and quiescent state. Compare
  uninterrupted and reopened execution on native, and transfer both directions
  for browser parity. Mutate selected forward, reverse, wrapper, descriptor
  suffix, Map key and continuation references and predecessor gates independently.
  Corrupt either direction of the descriptor slot/reverse pairing and of the
  Map entry/order pairing. Include saved computed-name and rest-exclusion keys.
  Insert orphan text, text on kind 0, a missing registered forward row, and an
  allocation watermark below a referenced ID. Reject these in whole-image import.
  Show that a cold selected operation leaves unrelated points unread. Predecessor
  negative images contain each new isolated namespace, brand, key or Value tag.
- Verify the [pinned Test262 revision][test262]. Run unmodified applicable strict
  Symbol builtin and primitive/wrapper cases, computed property and name cases,
  reflective keys, Array/Map cases and cross-Realm cases using only already
  admitted harness authority. Preserve the strict release denominator,
  including unsupported full wrapper families, weak collections and additional
  Object APIs. Preserve the existing per-case dispositions of
  test/staging/sm/Symbol/realms.js, toPrimitive.js and well-known.js unless their
  named independent prerequisites become supported. Record exact harness and body
  outcomes without rewriting tests.

Use two independently reviewable implementation increments under the same
profile gate: identity, registry and native primitive/boxing first, followed by
complete dynamic-key, function-name, reflection, Map and transfer integration.
Enable profile 19 for conformance only after both are wired. Primitive-only
support would honestly leave ordinary Symbol property and collection semantics
incomplete; it does not form a separately advertised release profile.
The existing owner decision already settles registry sharing and persistence.
The proposed engineering choices are the successor profile, exact point and
wire encodings, fixed metadata/text separation and workload ledger.

[symbol]: https://262.ecma-international.org/16.0/#sec-symbol-objects
[type]: https://262.ecma-international.org/16.0/#sec-ecmascript-language-types-symbol-type
[well-known]: https://262.ecma-international.org/16.0/#table-well-known-symbols
[key]: https://262.ecma-international.org/16.0/#sec-topropertykey
[name]: https://262.ecma-international.org/16.0/#sec-setfunctionname
[same]: https://262.ecma-international.org/16.0/#sec-samevalue
[weak]: https://262.ecma-international.org/16.0/#sec-canbeheldweakly
[test262]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735
