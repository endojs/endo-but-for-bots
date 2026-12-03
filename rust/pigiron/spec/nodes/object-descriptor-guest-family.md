---
id: object-descriptor-guest-family
kind: behaviour
target: rust
world: open
prefix: OBJDESC
depends: [object-descriptors, intrinsic-manifest-v27, bigint-guest-operators, fuel-balance]
sources: [upstream:ecma262-property-descriptor-conversion, upstream:ecma262-object-descriptor-definition, upstream:ecma262-object-descriptor-reflection, upstream:ecma262-ordinary-own-property-keys, upstream:test262-interpretation]
---

# Native bulk Object descriptor operations

## Contract

The profile 60 candidate completes the Object descriptor operations used to
inspect and recreate a guest shape without invoking its accessors.
Admit `Object.getOwnPropertyDescriptors` and `Object.defineProperties`, and the
descriptor-map argument of the existing `Object.create` callable.
Use the same descriptor record conversion and own definition mechanisms as the
singular operations.
Correct the order of the ordinary descriptor objects produced by the existing
`Object.getOwnPropertyDescriptor` on this tuple.
Keep the existing native harden path and its lazy treatment of byte view elements.
The [admission decision](../decisions/object-descriptor-family-admission.md) scopes
the successor and records predecessor behavior.

The algorithms cover currently admitted primitive and object families, including
ordinary objects, objects with null prototypes, intrinsic objects, Arguments,
arrays, String exotics, Uint8Array views, and boxed BigInt and Symbol values.
Coverage of Proxy, detachment or resize, further TypedArray kinds and unrelated
Array and Object methods requires its own admission.
This increment adds no new guest language syntax or storage record kind.

## Requirements

- **OBJDESC-REFERENCE-1** Call expressions retain their usual callee, receiver and
  argument evaluation order.
  The static routines use their specified arguments regardless of the `this` value.
  A singular descriptor lookup applies ToObject to the target before ToPropertyKey
  to the key. Coerce the key once with string hint, retaining a Symbol identity if
  the conversion returns one. A singular definition requires an actual Object
  target before converting the key and then converts the descriptor.
  A bulk definition requires an actual Object target before ToObject on the
  property map. `Object.create` first validates its requested prototype as Object
  or null, creates a new ordinary object with that exact prototype, and selects the
  bulk definition algorithm only when its second argument differs from undefined.
  Missing arguments supply undefined. Propagate the first abrupt completion.

- **OBJDESC-KEYS-1** Snapshot the source's own String and Symbol keys once in the
  exact `[[OwnPropertyKeys]]` order.
  For ordinary objects that means increasing array indices, then other Strings in
  creation order, then Symbols in creation order.
  Apply the existing exotic order and virtual key rules, including Array length,
  String indices followed by length, Arguments and integer-indexed byte views.
  Enumerate canonical manifest keys through the effective profile.
  Preserve non-enumerable, well-known and dynamic Symbol keys, String code units,
  and the identity of distinct Symbols with equal descriptions.
  An update does not reinsert a key. Deletion followed by creation has the usual
  new position. During bulk definition, changes from guest code do not extend
  the snapshot. Resolve the own descriptor afresh when visiting a snapshotted key.

- **OBJDESC-READ-1** The plural reader applies ToObject first, takes the own-key
  snapshot, and allocates a fresh ordinary result with `Object.prototype`.
  For each key in snapshot order, obtain its current own descriptor, skip a
  missing descriptor, and convert a present descriptor to a fresh ordinary
  object with `Object.prototype`.
  The singular reader returns undefined for a missing key.
  Neither read obtains a source accessor's value by calling its getter or setter.
  Preserve the exact data value or accessor callable identities.
  For a complete data descriptor insert `value`, `writable`, `enumerable`,
  `configurable` in that order.
  For a complete accessor descriptor insert `get`, `set`, `enumerable`,
  `configurable` in that order, with explicit undefined for a missing callable.
  All fields of the returned descriptor and all entries of the plural result are
  ordinary own data properties, writable, enumerable and configurable.
  Create them directly, including a literal key `__proto__`, without assignment,
  key coercion, prototype traversal or an inherited setter.
  The result has no other own entries.

- **OBJDESC-CONVERT-1** ToPropertyDescriptor requires an actual Object descriptor
  record and performs HasProperty followed by Get when present for each field in
  this order: `enumerable`, `configurable`, `value`, `writable`, `get`, `set`.
  Each access uses the current state, including inherited fields and getters,
  and the original record as Get's receiver.
  The three boolean attributes use ToBoolean. Preserve the exact value and
  callable identities. Distinguish an omitted field from a present undefined.
  Check callable-or-undefined independently after the get and set selections.
  After the field loop reject the presence of both data and accessor fields.
  An earlier exception or invalid callable prevents later field selection.
  Retain the converted descriptor as a record rather than the guest input object.

- **OBJDESC-DEFINE-1** Bulk definition is a two-phase operation.
  Take ToObject and the own-key snapshot of the property map before visiting its
  keys. At each visit check the key's current own presence and enumerability.
  Skip absent and non-enumerable keys without their Get.
  For an eligible key, Get the map value with that map as receiver, convert it now
  and append the exact key and captured descriptor record to a bounded list.
  Include eligible Symbol keys.
  Skip key identities absent from the snapshot and entries absent at their visit.
  If a getter deletes and recreates a snapshotted key before its visit, read its
  replacement at the original position whenever it is currently own and enumerable.
  Apply these rules when the map and target are the same object.
  No target definition by this operation begins until all selected conversions
  finish. Then apply DefinePropertyOrThrow in the recorded order using each
  target's actual own definition semantics at the time of application.
  Reuse the ordinary descriptor transition boundary, the inherited SameValue
  rules and the specific admitted indexed and exotic definition paths.
  Do not defer any descriptor field get to application or repeat conversion,
  reselect a map value, or call an inherited target setter as an alternative to
  own definition. A definition's own exotic conversions run in their usual order.
  Return the exact target on success.

- **OBJDESC-FAIL-1** A conversion error leaves the target without any definitions
  by the bulk operation. Guest side effects during conversion persist according
  to ordinary guest exception handling, including deliberate mutation of the
  target by a getter.
  A rejection during application throws TypeError and retains completed definitions
  when the guest catches it within a successful delivery. Later definitions do
  not run. Side effects from a throwing exotic definition follow that definition's
  own rules. Invalid targets and first abrupt completions must preserve exact
  exception ordering, including user-thrown values.
  Fuel and size traps instead use the inherited uncatchable delivery boundary,
  discarding partial target definitions, queued jobs and outbound effects of the
  failed delivery. No host-side descriptor list or partial result is persisted.
  Publication, interruption and replay use the existing delivery transaction.

- **OBJDESC-WORK-1** Charge all selected key snapshot, descriptor lookup, retained
  field and result work before fetching variable bodies, storing converted records,
  allocating result fields or applying definitions.
  Retain at most one bounded key snapshot, one descriptor patch per eligible key
  during application, and the newly requested output where applicable.
  Use the schedule below with no work dependent on the pointer identity or caching
  of a value. Reject over-cap requested materialization with the stipulated
  resource outcome even if the source itself is admitted.
  No phase scans the backing bytes of an unrelated view or any part of a byte view
  that is neither represented by a selected key nor requested by a guest callback.
  Native harden retains its metadata-only work and zero backing-page I/O on views.

- **OBJDESC-ABI-1** Authenticate the explicit successor profile, manifest, work
  schedule and exact tuple before running or transferring its artifact.
  Admit the two new intrinsics through the locked successor manifest, with
  unchanged canonical names and codecs for all existing values.
  New descriptor results use ordinary existing object, key, and descriptor
  encodings. The profile 59 callable surface, descriptor field order, unsupported
  `Object.create` descriptor branch, and exact prior work remain observable in
  old snapshots. Neither direction permits relabelling an authenticated artifact
  or substituting a manifest, work schedule or consumer tuple.

- **OBJDESC-QUAL-1** Qualify originals from the pinned Test262 descriptor and
  `Object.create` families with the unchanged harness, includes, flags and
  applicability. Record separate diagnostic outcomes for the selected own-method
  harness variant and exact guest probes. Preserve the frozen prototype-override
  decision. Lock native base and consumer fixtures covering descriptor values and
  retained intrinsic references before and after reopen, exact and one-short
  replay, and authentic interchange with exact tuple refusal.
  Compare observable key order, callback order, target state, result identity,
  publication, frontier, fuel and outbound effects.
  Check explicit descriptor enumeration of sparse and dense indexes separately
  from the inherited native harden workload.

## Work and resource schedule

Keep the existing call and argument charges. The new bulk reader and bulk
definition algorithm each pay one additional entry credit before ToObject and
snapshot selection. `Object.create` with properties pays the same bulk definition
entry credit after its inherited object/prototype acquisition; no extra charge
applies to its existing one-argument or explicit undefined route.

Use the bounded [shared own-key snapshot](../registries/script-reflection-keys.md)
for the all-keys selection.
Its ceilings are 65,537 stored slots, 65,537 returned keys, and 1,048,576
total retained UTF-16 key units, including virtual indexes and length.
Use the established `own-properties`, `own-key-result-count` and
`own-key-result-code-units` outcomes for these respective ceilings.
Across active bulk calls during reentrant guest getters, cap live snapshots and
captured keys at 131,074 keys and 2,097,152 UTF-16 units in total.
Keys transferred from the snapshot into a captured patch retain their existing
allocation in this accounting. Use the same result count and code-unit outcomes
for the respective live limits.
Check the applicable remaining counts before visiting known virtual runs and
check each admitted key width before retention.
The snapshot includes the existing shape and stored-key inspection work, one
per synthetic key, String key retention and canonical ordering.
For virtual String index values retain one code unit, including a lone surrogate,
and never fetch a whole string solely to produce one index descriptor.

For the plural reader, pay one credit for outer ordinary object allocation.
Debit one credit before each selected own descriptor lookup, including a miss.
Use the inherited variable-width exact point/value guards and tariffs, including
pre-copy String units and BigInt magnitude bytes. Use the inherited exact
integer-indexed read for a selected valid Uint8Array index.
Debit one for each descriptor allocation, one for each inserted descriptor field
and one for each outer property insertion, before the respective action.
Charge inherited payload retention and write work for the installed fields.
Do not force a getter to compute the value of an Accessor descriptor.
The corrected singular reader keeps its existing lookup, allocation and field
charges while changing the field insertion order.

For bulk definition, debit one for each map own descriptor selection before
checking current existence and enumerability.
Debit one for each selected map Get before its callback or value production.
Use the inherited native descriptor-field routine with one credit before each
field's HasProperty and its conditional metered Get.
Debit one for retaining each converted patch before pushing the record, including
the inherited variable-value retention tariffs for the fields that carry Values.
Move the snapshotted key into the record; repeated guest value occurrences
retain their logical work independently of physical sharing.
Debit one before attempting each definition and use its inherited descriptor
validation, indexed conversion, value encoding and write tariffs.
Except for the optional `Object.create` route, neither singular native definition
nor its existing guest fuel path changes.
The retained descriptor Value bound is 8,388,608 canonical encoded bytes per
bulk call and 16,777,216 bytes across all simultaneously active native bulk calls.
This includes calls reentered through guest getters, property-key conversion and
application of the collected descriptors.
For example, a typed-array element value or an Array length can invoke guest
conversion while the outer call still holds unapplied descriptors.
Account for every retained outer record until its storage is released.
For each selected data Value and accessor side, count its exact encoded width
using the existing Value codec, including the tag. Count only present fields
for captured patches; count both accessor sides, including undefined, for
returned complete descriptors. Fixed attributes and key bytes have their own
key-count and key-width bounds.
Repeated occurrences count in full. Prove width against both remaining limits
before copying a stored Value body or retaining one returned by a callback.
A callback may already have produced an individually admitted temporary Value
before the check. Error, success and nested return release their call's private
usage. Crossing either limit traps as `descriptor-retained-value-bytes`.
The cap follows the existing Reflect temporary list byte limits while bounding
the two simultaneously live descriptor uses independently of guest fuel.

Within an atomic debit an insufficient allowance consumes no work for that debit.
Document exact and one-short amounts for the selected fixtures, including a limit
case with no uncharged selection or partial result.

Explicit requests to return descriptors for an admitted view need one actual
descriptor per selected integer index and may access backing pages.
A view of 100 MiB cannot fit the result key ceiling, even if its backing is sparse.
Its request must fail the count fence before virtual key expansion, reading any
backing pages, or exposing a partial descriptor result.
The identical view can be hardened with the existing bounded metadata path.
An authenticated small view's descriptors must contain actual element values.
Its valid indices retain the inherited writable, enumerable and configurable
flags, all true, after hardening. An ordinary child property on the same
view exposes its hardened flags.

## Proposed exact tuple

| Field | Candidate |
| --- | --- |
| Script profile | 60 (`ObjectDescriptors60`) |
| Header following PIGIRON including NUL | `02 00 3c 00 01 00 00 00 00 00 00 00` |
| Code wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint and schedule | `60`, `pigiron-script-work-60` |
| Consumer checkpoint and schedule | `60+consumer-invoke-1`, `pigiron-script-work-60+consumer-invoke-1` |
| Manifest | `locked-realm-bootstrap-v27` |
| Physical and logical layouts | Inherit the admitted profile 59 layouts and continuation codecs |

Inventory, projection, transfer and browser acceptance are explicit contracts.
A layout or numeric profile relationship alone grants no new entry to any offline feature.

## Vectors

| Operation | Required observation |
| --- | --- |
| Inspect a data descriptor and accessor descriptor with Reflect.ownKeys | Exact field order, explicit absent accessor side as undefined, all returned own fields configurable, enumerable and writable |
| Inspect a String with a lone high surrogate, an array with a hole, Arguments, and a boxed BigInt | String code units and virtual length flags, no Array hole key, correct Arguments keys, and no synthetic BigInt data key |
| Inspect data, accessor, non-enumerable and Symbol keys, including two identical Symbol descriptions and `__proto__` | Ordered exact keys and callable identities; no source accessor invocation; ordinary result and no prototype mutation |
| Singular key receiver throws or returns a symbol | ToObject target first, one string-hint key conversion, exact thrown value or same Symbol lookup |
| A map getter deletes and recreates a later String or Symbol key, adds a previously absent key, or changes enumerability | Read the replacement at its snapshotted position if currently enumerable. Skip the new key identity. |
| Element value conversion reenters bulk definition while the outer call applies patches | Enforce combined live key and retained Value bounds and release the inner reservation on every exit. |
| Descriptor field inherited getter mutates the next field | Six field selections run in order and use original descriptor object as receiver; final target retains captured values |
| Invalid later descriptor after valid earlier conversion, caught in guest | No bulk definitions; prior guest getter effects remain |
| Later genuine definition rejection after valid earlier definition, caught in guest | Earlier definition remains, later definition does not run; target setters are not used |
| Properties map aliases target or contains both well-known and dynamic keys | All conversion completes before definition; original symbol identities and key order |
| `Object.create(proto, props)`, null and ordinary proto, undefined properties and invalid proto/map | Same two-phase algorithm with correct allocation and failure order; no inherited target setter |
| Bounded typed-array enumeration after harden, large view refusal and an untouched alias | Explicit narrow reads give real values; huge request has no backing I/O; native harden matches predecessor work and retains alias behavior |
| Base/consumer reopen and exchange of saved old and new callable names | Same canonical intrinsic names and fuel at exact tuple; profile 59 rejects successor names or authenticated Code before publication |

## Decisions

Use the [Object descriptor family admission](../decisions/object-descriptor-family-admission.md)
and [locked manifest v27](intrinsic-manifest-v27.md).
Reuse [the indexed descriptor rules](../registries/script-indexed-descriptors.md)
for existing indexed targets.

## Open questions

None.
