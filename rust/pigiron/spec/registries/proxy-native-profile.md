---
id: proxy-native-profile
kind: registry
target: rust
depends: [proxy-guest-family, proxy-record, intrinsic-manifest-v29, script-reflect-call, script-wire-evolution, store, consumer-message-delivery, meter, intrinsic-metadata-provider]
affects: [INTRINSIC-PROVIDER-STORAGE-1, PROXY-INTRINSICS-1, PROXY-DISPATCH-1, PROXY-TRAPS-1, PROXY-REFLECT-1, PROXY-CLASSIFY-1, PROXY-HARDEN-1, PROXY-DURABLE-1, PROXY-WORK-1]
---

# Candidate native Proxy and Reflect profile

## Exact compatibility reservation

| Field | Base delivery | Consumer delivery |
| --- | --- | --- |
| Script profile and goal | `62` (`Proxy62`), Script `1` | Same |
| Wire header after `PIGIRON\0` | `02 00 3e 00 01 00 00 00 00 00 00 00` | Same |
| Checkpoint format | `62` | `62+consumer-invoke-1` |
| Fuel schedule | `pigiron-script-work-62` | `pigiron-script-work-62+consumer-invoke-1` |
| Realm manifest | `locked-realm-bootstrap-v29` | Same |
| Point and physical layouts | Profile 61 layouts, with the header tag extension below | Same, including SQLite layout 3 |

These are proposed release identifiers.
Registration requires executable conformance to the complete
[guest contract](../nodes/proxy-guest-family.md) and its independent qualification.
Treat enabling the profile, enrolling a consumer, and selecting a compiler profile as separate
operations under the existing provisioning and admission rules.
Check exact format, manifest, fuel schedule and artifact profile before decoding successor
artifacts or interpreting profile-sensitive values.
Follow profile 61's empty-lineage initialization rules.
There is no implicit checkpoint promotion or relabeling of existing artifacts.

Inherit the profile 61 grammar, reserved wire fields, instruction encoding, function flags,
code sites, and continuation forms.
The only artifact wire change is the profile field in the wire-2 header.
The Script source digest remains SHA-256 over the existing domain separator
`pigiron-source-v1\0`, header bytes at offsets 2 through 5 inclusive (`3e 00 01 00`),
the UTF-16 unit count as a little-endian u32, and the source units as UTF-16LE.
Source grants and bytecode verification bind that digest under the existing profile checks.
The compiler passes Proxy and Reflect names through existing binding, property and call
instructions. A persisted function follows its existing checked code path, even when entered
through a Proxy or a native Reflect method.
Primitive operations evaluated by a compiler or optimizer must preserve the same
guest observation and debit order as the interpreter.
The successor carries the existing consumer invocation codec with its format and schedule
selected independently of the artifact wire number.

Register the profile and wire route in `compiler.rs` and `program_wire.rs`, and the exact
format, schedule and manifest associations in `store.rs` and `realm_manifest.rs`.
Thread the selected profile through compartment provisioning and consumer enrollment,
including the profile-dependent RegExp front end.
For each admitted storage target, register initial format selection, persisted-head reopen,
and commit validation on its normal store paths.
For supported typed transfers, add exact format routing and all affected validators in the
SQLite transfer and interchange paths, including enclosed grants and Code.
Earlier profiles continue to select their own manifests, work rules, format checks and
record limits, even in the same binary.

## Manifest v29

The [closed v29 manifest contract](../nodes/intrinsic-manifest-v29.md) defines the metadata
interface and independent verification.
Lift all 234 v28 canonical IDs injectively, preserving canonical encodings, scalar slots,
symbols, aliases, prototypes, and descriptors.
Extend the own descriptor sequences of the inherited Object constructor and Reflect namespace
in the specified order.
Add exactly the fifteen IDs below, with `objects()` ordered by exact UTF-8 name bytes.
Use the v28 revision-local query interface with lift and projection to v28.
The fifteen new IDs have no v28 projection.
Their ordinary Value spelling is `07 11` followed by the exact UTF-8 name.
Resolve and validate them through the manifest selected by the tuple.
Before registration, qualify the selected provider and engine adapter against
[INTRINSIC-PROVIDER-STORAGE-1](../nodes/intrinsic-metadata-provider.md#requirements) using the
[warm lookup evidence](proxy-guest-qualification.md#warm-intrinsic-metadata-lookups).
The generated v29 unit supplies the declared metadata interface and semantic checks.
Registration also requires evidence of bounded retained metadata on the integrated call paths.

The Proxy constructor has prototype Function.prototype, call route `ThrowTypeError`,
native construct route, and ordered String own keys `length`, `name`, `revocable`,
with values Number 2, String `Proxy`, and the canonical `Proxy.revocable` respectively.
There is no Proxy.prototype ID or property.
Insert one static recipe for `Proxy` immediately before `RangeError` in the 32 inherited
global recipes, with all three descriptor flags false.
Extend the protected-name predicate by the exact UTF-16 spelling `Proxy`.
Reflect keeps its identity, Object.prototype, and absence of call and construct routes.
Its String own rows have the order of the Reflect entries in the following table.
Append the inherited well-known Symbol.toStringTag row with String value `Reflect`.
Each method has prototype Function.prototype, native call, absent construction, and exactly
the String own keys `length` and `name` in that order.
The name is the method suffix and the length is the Number in the table.
All own rows described here are nonwritable, nonenumerable and nonconfigurable.
The constructor, namespace and methods are nonextensible and have no scalar slots.
The three new Object rows refer to their canonical methods with the same frozen attributes.
On Object, insert `assign` immediately after `prototype`, `isSealed` immediately after
`isFrozen`, and `seal` immediately after `preventExtensions`.
The complete twenty-row order is specified in the v29 manifest contract.

| Canonical ID | Length | Identity |
| --- | ---: | --- |
| `Object.assign` | 2 | New method |
| `Object.isSealed` | 1 | New method |
| `Object.seal` | 1 | New method |
| `Proxy` | 2 | New constructor |
| `Proxy.revocable` | 2 | New method |
| `Reflect.apply` | 3 | Inherited |
| `Reflect.construct` | 2 | Inherited |
| `Reflect.defineProperty` | 3 | New method |
| `Reflect.deleteProperty` | 2 | New method |
| `Reflect.get` | 2 | New method |
| `Reflect.getOwnPropertyDescriptor` | 2 | New method |
| `Reflect.getPrototypeOf` | 1 | New method |
| `Reflect.has` | 2 | New method |
| `Reflect.isExtensible` | 1 | New method |
| `Reflect.ownKeys` | 1 | Inherited |
| `Reflect.preventExtensions` | 1 | New method |
| `Reflect.set` | 3 | New method |
| `Reflect.setPrototypeOf` | 2 | New method |

Resolve native methods by callable identity regardless of receiver, property name or binding.
A revoker is a heap identity with its own call route and ordinary wrapper reflection.
Give its wrapper Function.prototype, own keys `length` then `name`, values Number 0 and the
empty String, and configurable, nonenumerable and nonwritable descriptors.
It starts extensible, and native hardening of the wrapper leaves the internal call route intact.
The `Proxy.revocable` result has Object.prototype, is extensible, and its two own
data properties are writable, enumerable and configurable.

## Runtime and durable integration

Use the [decided header layout](../decisions/proxy-record-layout.md) and the
[locked record codec](../nodes/proxy-record.md).
Write Heap object header key `01` followed by the eight-byte big-endian object ID.
The complete payload is tag `23` or `24` and the corresponding codec fields.
Profile 62 admits a 265-byte upper bound when selecting an arbitrary header family.
Other families still require their own exact shapes and bounds after tag selection.
Use 265 for known Proxy headers and 10 for known revokers.
Keep prior header readers and limits frozen.
Proxy wrappers have no ordinary prototype, extensibility or public own descriptor companions.
Revokers use existing ordinary wrapper companions independently of revocation.
Private element and brand operations keep their existing actual-receiver rules.

In one bounded point admission, check exact encoding and key identity, and validate immediate
references using existing typed role and home checks.
A referenced Proxy supplies its role from its own bounded header, including after revocation.
Reading a role does not recursively validate the referenced Proxy's outgoing edges.
Check a live Proxy's encoded roles against the actual target roles.
Creation allocates one revoker for each revocable Proxy.
Admission of an active revoker checks that its explicit link names an admitted live Proxy.
Resolve the association by the typed reference within the current transaction.
Consumed revokers and revoked Proxies retain no internal links.
Use the existing ByteOut authorization boundary for its identity and tag, and use the exact
manifest to validate intrinsic references, including canonical spellings of compact Value IDs.
Perform these checks without invoking guest operations.

At creation, stage the allocation frontier, new headers and ordinary wrapper properties
through the active delivery. Stage both replacement headers of a first revocation together.
Keep existing guest abrupt-completion handling, including earlier mutations and jobs when a
guest exception is caught or published as an ordinary delivery outcome.
A metering stop, logical resource stop, storage error or other unpublished engine failure
discards the failed delivery and its staged writes, jobs and outputs under the
[turn contract](../nodes/turn.md).
Retry from the pre-delivery state with a fresh budget. After loss of the group, replay from
the committed frontier. Preserve the existing indeterminate-publication reconciliation.
Keep Proxy operation state local to synchronous execution, including nested callbacks.
No checkpoint or supported continuation contains a partially observed trap or Reflect list.

Validate transfer exports and imports against the exact tuple using the same header decoder,
roles, namespace constraints and reference checks.
While validating an assembled transfer image, require each live Proxy to be named by at
most one active revoker. A Proxy can outlive collection of its revoker.
This reverse check belongs to complete image validation.
Point admission and cold wake use bounded forward reads.
Retain the bytes and identities across reconstruction.
Graph readers that claim this tuple must distinguish public wrapper edges and internal
authority edges, with live target then handler, and active revoker then Proxy.
Apply the same rule to transferred continuations, roots and other records that can contain
successor references. Admission of executable checkpoints or typed transfer does not register
an inventory, bookmark, projection or reclamation reader.
Extend those exact gates only with matching coverage evidence.

## Candidate fuel and live limits

Carry forward the profile 61 debits except where a guest operation enters the new exotic path
or a newly installed native method.
Use the old Reflect.apply and Reflect.construct debit sequence, counts and list limits on the
successor as well, with their reads and invocation routed through the successor dispatcher.
A replaced raw operation still pays its inherited debit at its original semantic point.
Take the following additional debits from the active delivery balance.
A debit occurs once at the listed boundary, whether access uses a slow path or cached metadata.
A failed debit leaves its own amount undeducted and prevents the work it guards.
Selecting the guest internal method may first inspect the one-byte object tag through a
bounded point probe. This selects the implementation without copying the header body,
testing revocation, decoding roles or following links. After selecting a Proxy, pay its
entry debit before any of those operations. Each further method dispatch repeats this rule.

| Boundary | Additional credits |
| --- | --- |
| Enter a Proxy internal method or an IsArray/GetFunctionRealm Proxy step | One before reading the slot payload or testing revocation. An IsCallable/IsConstructor role query on a Proxy pays one before reading the role and neither dispatches nor tests revocation. |
| Trap selection | One before GetMethod. Inherit the charges of Get, role classification and any getter. |
| Invocation or forwarding | One before dispatching the selected trap or forwarding the missing trap. Nested Proxy entry pays its own debit. |
| Target invariant observation | One before each target internal method required by the pinned algorithm. The dispatched operation incurs its own inherited and exotic charges. |
| New Reflect method | Inherit native call entry, then debit one before each object or prototype argument check, and inherit conversion and internal-method charges. |
| New Proxy or revocable result | One before each target or handler object check, one before each new object allocation, and one before each ordinary own property definition, plus inherited storage and value costs. A revoker call pays its native entry and one before reading the link. An active link pays one before checking and clearing its Proxy pair. |
| Descriptor conversion for a new Reflect method or Proxy trap | One before each prescribed HasProperty, Get or data property creation on descriptor fields, plus the selected operations' inherited and exotic charges. An absent field incurs its HasProperty, with no Get. A descriptor object allocation pays one. |
| Apply or construct argument array for a selected trap | One before allocation and one before each indexed own definition, plus inherited storage and value costs. There are no array allocations on the missing-trap path. |
| OwnKeys trap list | One before checking the array-like object and beginning length acquisition, one before each decimal index Get, and one before retaining each successfully validated key. Inherit Get and conversion work, including direct String-data reads as for Reflect call lists. |
| OwnKeys membership | One before each insertion or lookup, followed by one per canonical key byte before processing that byte. Strings use UTF-16BE units and Symbols use their existing canonical identity encoding. Distinguish String and Symbol key spaces, with the index root in each space accounting as one index. |
| Invariant SameValue | One before comparison, plus one per started 64 code units of each String operand and one per started 64 canonical magnitude bytes of each BigInt operand. Other Value categories have only the scalar charge. |

OwnKeys first collects the full ordered trap list and then inserts its entries into a
membership index in list order, stopping at the first duplicate.
After target IsExtensible and OwnPropertyKeys, do the prescribed descriptor reads in
target order and group keys by their descriptor status.
For the subsequent invariant checks, visit required nonconfigurable keys first, then other
target keys if the target is nonextensible.
Mark a found entry consumed at lookup, and use the remaining-entry count for the extra-key
test, without a second pass through trap keys.
Use a deterministic bounded membership implementation, such as a trie per key space.
The logical account reserves 32 bytes per distinct occupied key-byte prefix in each index,
plus 32 bytes for each index and 32 per entry, independent of the actual data structure.
Each stored key also counts two bytes per UTF-16 unit or its canonical Symbol identity width.
Cap each OwnKeys list at 65,537 entries and 1,048,576 UTF-16 key units.
Check length after ToLength and before narrowing it, allocating from it or reading index zero.
Check retained key width after each successful Get and element-type check.
Use the same key retention bounds for target-key lists held by the algorithm.
Use the original target-key list as the owner of key data while grouping descriptor results,
retaining one group tag per key in its list entry.
Separate maintained lists count simultaneously, including when they contain the same key.

Each active Proxy method or Proxy traversal step takes one slot from the existing 64-slot
call depth budget for its lifetime, including while entered recursively through user code.
An iterative implementation reserves the same logical slots when it simulates recursive
forwarding or traversal. Role-only header reads do not take an extra slot.
A Proxy depth slot and each native Reflect activation reserves 128 logical bytes while active.
Maintain a delivery-local shared scratch limit of 16,777,216 bytes for Proxy/Reflect native
frames, captures, argument and key lists, and membership indexes, including reentrant
activations. Keep existing sublimits, including Reflect argument list entry and byte limits.
Count each separately retained capture or temporary Value at canonical encoded Value width,
whether copied or held by reference. Count only once when moving a Value or list to a
subsequent phase, and include both when previous and new owners retain it.
A Value already held in an invocation's inherited argument or operand buffer enters this
account when the algorithm separately retains it for a later step.
Reserve the associated live width before retention and copying. A bounded width obtained
through a stored data read must be checked before materializing a new owned copy.
Root all retained Values until last use, including captured references after reentrant
revocation. Release slots, roots and bytes on normal results, guest throws and engine stops.

Use the inherited depth stop when the shared call depth binds, the inherited Reflect list
stops for its specific sublimits, and report `proxy-scratch-bytes`, `proxy-own-keys-entries`
or `proxy-own-keys-units` for the new limits.
At a retention boundary check applicable list entry and unit limits before the aggregate
byte limit, then debit and retain.
Use the existing uncatchable engine-stop rules for quota failures and fuel exhaustion.
These constants and tariffs are proposed policy values for qualification.
Publication must freeze the full schedule, including any adjustment found necessary in
cross-target resource testing, before executable admission under these identifiers.

## Release registration evidence

- Publish an independent manifest inventory for all 249 names and 33 global recipes, with
  predecessor lift checks, exact ordered own rows, near-miss rejection and byte-for-byte
  encodings for representative compact, inherited named and new named identities.
- For each intended execution target and base or consumer tuple, exercise ordinary
  provision, source and artifact admission, delivery, checkpoint reopen, retained
  invocation and supported transfer entry points. Capture exact Heads and artifact
  headers, predecessor behavior, and failures from substituting each independently supplied
  tuple component or injecting either new header tag or a new manifest name into profile 61.
  When the format selects the manifest and fuel schedule together, observe the selected
  names and deterministic fuel through the guest, and test a head and history relabeled
  with the other profile's format against their original Code and source grants.
  Record unsupported host/tuple combinations explicitly in the registration.
- Independently derive expected guest traces and fuel deltas for each dispatch family,
  including exact and one-short debit at each new boundary, resource-limit order,
  trapless nesting, quiescence, publication failure and replay.
  Report record reads and validation scope independently of fuel, and audit every
  new edge and record tag in transfer and each admitted offline reader.
- Record the engine and corpus revisions and apply the
  [guest qualification registry](proxy-guest-qualification.md).
  Require the full guest surface and the exact selected schedule as one release gate.
  A manifest or leaf codec lock alone supplies no executable admission.
