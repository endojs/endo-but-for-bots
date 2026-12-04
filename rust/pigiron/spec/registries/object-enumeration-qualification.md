---
id: object-enumeration-qualification
kind: registry
target: rust
depends: [object-enumeration-guest-family, intrinsic-manifest-v30, proxy-native-profile, proxy-guest-qualification, script-reflection-keys, script-wire-evolution, intrinsic-metadata-provider, meter, store, sqlite, turn, test262]
affects: [OBJENUM-INTRINSIC-1, OBJENUM-WORK-1, OBJENUM-DURABLE-1, OBJENUM-QUAL-1, OBJENUM-PROFILE-1]
---

# Object entries and values qualification

## Native development reservation

The [guest contract](../nodes/object-enumeration-guest-family.md) inherits shapes,
dispatch and store validation from the Proxy-capable predecessor.
Reserve the following single base tuple for explicit opt-in native development.

| Field | Native development base delivery |
| --- | --- |
| Script profile and goal | `63` (`ObjectEnumeration63`), Script `1` |
| Wire header after `PIGIRON\0` | `02 00 3f 00 01 00 00 00 00 00 00 00` |
| Checkpoint format | `63` |
| Fuel schedule | `pigiron-script-work-63` |
| Realm manifest | `locked-realm-bootstrap-v30` |
| Point and physical layouts | Profile 62 layouts, including SQLite layout 3 |

Inherit Proxy62 grammar, verifier, instructions, function flags, code sites and
continuations. Only the profile number changes in the fixed wire header.
Compute the source digest as SHA-256 of `pigiron-source-v1\0`, bytes 2 through 5
of the header after the magic (`3f 00 01 00`), the UTF-16 unit count as a
little-endian u32, and the source units as UTF-16LE.
Use the inherited grant and bytecode verification with that exact profile and digest.

Development covers warm base delivery through native memory and SQLite stores
and cold base delivery from the same SQLite lineage in a fresh native process.
Use explicit candidate provisioning on an empty lineage and exact head validation
on reopen and commit. Compiler selection alone grants no checkpoint admission.
Keep existing default selection, earlier format and schedule mappings, manifests,
artifact encodings and Value validation. Reject cross-profile artifacts and exact
tuple mismatches. Format 62 and its consumer tuple keep v29 and reject the two new
canonical names. No existing lineage is promoted or relabeled.

The reservation requires the standalone
[v30 manifest](../nodes/intrinsic-manifest-v30.md) as the runtime's metadata
dependency. Route its exact inventory, descriptors and global recipes through the
native provider. Audit retained provider and adapter storage after initialization
and measure or derive the bound under repeated warm hits and distinct misses.
Cover inherited and new names, String and Symbol descriptor queries, globals,
scalar slots and protected-name checks. Separate caller-owned results from
permanently retained metadata and do not intern guest query spellings.
The standalone metadata checks do not establish this integrated bound.

This is a development assignment. Native execution and persistence require
implementation and qualification. Release and default routing, consumer enrollment
and its format and schedule, browser admission, and typed transfer of the
candidate remain separate admission work. Keep those candidate routes unavailable
until admitted.

The work policy below defines the meaning of `pigiron-script-work-63` for
development. A change to an observable debit, phase order, cap or retention
boundary requires a new schedule identity and a separately assigned tuple for
persistence. Previously written candidate checkpoints keep their exact meaning or
are refused under the changed route. The
[enumeration admission decision](../decisions/object-enumeration-admission.md)
records the working policy for review before release.

## Key, value and result work

Use the [inherited Proxy OwnKeys schedule and limits](proxy-native-profile.md#candidate-fuel-and-live-limits)
for obtaining the full ordered list, including its ordinary forwarding path, and
retain it through traversal in the shared delivery-local scratch account.
The 65,537-entry and 1,048,576 UTF-16 key-unit limits apply to the full list,
including Symbols and nonenumerable keys. Retain the full order without deriving
it from enumerable companion points. Check physical stored-slot bounds before
traversal and validate forward and reverse key metadata and ordinals.
Apply the inherited policy for virtual-key collisions. Reject ordinary and String collisions,
and filter stored canonical numeric keys on integer-indexed views after physical validation.
For String and byte
views, key selection uses shape and backing bounds without examining the backing
payload. Array length and sparse holes do not drive a numeric range scan.
On the non-Proxy heap route, first charge the virtual-key count excluding Array
length. Then check the full-list count and bounded physical scan. Charge the
recorded physical count and any Array length as one subtotal before reading the
packed slots. Validate each slot and check scratch and key-width limits before
copying it, then synthesize virtual keys under the inherited limits.
On the non-Proxy manifest route, charge one per canonical key examined.
These are the inherited Proxy full-list target phases, including after missing-trap
forwarding. The public Reflect.ownKeys ordinary fast path and Object.keys
enumerable snapshot have separate accounting.

After the inherited native entry debit, use these phases in order. Inherited
operations keep their charges, including native boxing, Proxy traps and invariants,
guest calls, and payload work of an actual Get.

| Phase | Supplemental debits and permitted work |
| --- | --- |
| ToObject | Apply the predecessor Object.assign receiver-boxing charges to the first argument, even when physical boxing is elided. Omitted and nullish input fails before key capture. |
| Capture keys | Inherit the Proxy-capable full OwnKeys route's debits, including those for an ordinary target. Retain the complete snapshot before the first traversal descriptor observation. |
| Observe a String descriptor | One credit before each current-state own descriptor observation. For an ordinary or non-Proxy exotic target, only the presence and enumerability information is required. A Symbol incurs no traversal descriptor or Get debit. |
| Get an eligible value | One credit before each Get, plus the inherited Get and payload costs. A skipped String incurs no Get debit. Keep the exact return value. |
| Construct an entry Array | In the entries path, after the eligible Get and before appending, one credit for allocation and one before each indexed definition in order, plus inherited element storage costs. Check the capacity for the index-0 copy, pay its definition debit, then pay ceil(key UTF-16 units / 64) before the copy or write. |
| Collect a value | After quota checks, one credit before appending one value or entry Array reference to the result list. |
| Construct the outer Array | After the last visit, one credit before allocating the Array and one before each indexed definition in list order, plus inherited element storage costs. |

The inherited boxing route charges zero supplemental wrapper credits for an
existing object or nullish rejection. A Boolean or Number wrapper pays one.
A String checks its code-unit cap, pays one credit and then one per started
64 code units as a separate debit. A Symbol pays one, validates its identity on
the dynamic route, and pays a second. A BigInt pays one, then the BigIntData point
key width plus twice the canonical encoded Value width.
Use the same wrapper allocation, storage validation, quota and allocator outcome
as this route, including if host-only intermediate work is optimized away.

The one-credit descriptor and Get debits follow the predecessor Proxy tariff for
one requested internal observation, including a descriptor query that returns
absent. The one-credit list append follows the predecessor charge to retain one
validated OwnKeys element. Pair and outer Array creation use the predecessor
Reflect tariff of one per allocation and one per indexed definition.
Only the extra copy of an entries key into its pair has the String width
surcharge, using the predecessor reflection rate of one per started 64 UTF-16
units. These are operation-based working defaults, independent of elapsed time.
Measure native point activity and parity before freezing the tariff.

One output element corresponds to at most one full-list key. Consequently both
outer Arrays fit the snapshot's entry cap, and each entry Array has exactly two
elements. In addition to the retained snapshot, share the predecessor's
16,777,216-byte Proxy/Reflect scratch account across the entire enumeration and any
reentrant activations. Account for 128 bytes per enumeration activation, 32 bytes
per result-list entry, and the canonical encoded widths of separately retained
Values and temporaries. The base and list-slot allowances follow the predecessor
Reflect activation and OwnKeys entry accounting respectively.
Each pair or outer Array reference occupies nine canonical Value bytes, one tag
byte and eight ObjectId bytes. Completed pair elements belong to guest storage
and use ordinary guest allocation and storage quotas.
Before building a pair, check the result slot and its reference allowance, then
move that reference into the reserved slot at append.
Check scratch capacity for the outer Array reference before its allocation.

Keep the boxed target and every separately retained input, output reference, and
temporary rooted through its last use. If boxing is elided, preserve the source
value's ownership through the final input read. Release the descriptor and its
scratch after deciding enumerability, before a Get can enter guest code.
On the entries path release the Get value and its scratch after defining index 1,
before appending the pair reference. On the values path move the Get value to
the result list without duplicating its retained width. Release the key snapshot
and target after traversal and before the outer allocation. Release collected
Values as the outer Array takes ownership through each indexed write.
Check scratch capacity before retaining or copying payload bytes. Size checks for
large stored data use bounded metadata or guarded reads before materializing a
temporary. A skipped ordinary data property incurs no value-width debit and no
payload copy. A Proxy's descriptor may involve a large invariant value or reentrant
trap, so inherit the checked temporary handling and lifetime rules for that route.
Bound in-flight depth with the predecessor call budget, one call slot for an
enumeration activation including when it reenters guest code. An inherited
native entry slot counts toward this requirement. Failed debits do not buy
any phase work. Successful debits remain charged on a later guest throw. Release
all scratch and temporary roots on every exit.

For an already constructed ordinary object with one enumerable short String key
and a scalar value, the new supplemental method phases cost 5 credits for values
(descriptor, Get, list append, outer allocation, outer insertion) and 9 for entries
(the same phases plus pair allocation, two insertions and one short-key copy
credit). For key widths of 0, 64 and 65 UTF-16 units respectively, expect entries
supplements of 8, 9 and 10 credits. Values uses 5 at all three widths.
Measure native entry, key capture, Get and underlying element storage
charges separately. An empty collected list has one supplemental outer allocation.
A thrown Get starts no pair allocation or append for that visit and starts no
outer Array allocation. Independently fund each new phase exactly and one short.
Exercise reentrancy with live outer keys and collected values, including a failure
due to aggregate width before a guarded value materialization.

## Inherited obligations

For OBJENUM-INTRINSIC-1 and OBJENUM-DURABLE-1, derive built-in shape from the
[pinned ECMAScript metadata rules](../upstream/ecma262-object-built-in-metadata.md)
and frozen attributes, lift and name encoding from the
[v29 manifest and its admission policies](../nodes/intrinsic-manifest-v29.md).
The successor insertion positions extend the constructor's existing method order.
Apply the exact checkpoint and wire rules above and the inherited validation
procedure in the [predecessor profile](proxy-native-profile.md).

For OBJENUM-QUAL-1, apply the
[pinned Test262 harness convention](../upstream/test262-interpretation.md) and
the [Proxy qualification policy](proxy-guest-qualification.md) to the scoped
case inventory below.

## Native and durability evidence

- Measure work and point reads separately. Cover large hidden ordinary values,
  cold sparse Arrays with huge lengths, boxed Strings, byte subviews with unrelated
  backing pages, and wide retained keys. Exercise scan, key-unit and shared scratch
  edges, malformed index companions, and source mutations made by a legitimate
  getter. Compare snapshot and visit traces for ordinary, nested trapless, and
  custom-trapped targets.
- Compare the complete effective manifest inventory to [v29](../nodes/intrinsic-manifest-v29.md).
  Expect two additions and the two ordered Object descriptor rows, and verify
  native names, arity, call and construct roles, exact matching and untouched
  predecessor encodings. Check the predecessor manifests and ordinary execution
  with the new names missing. Check the named intrinsic Value encoding, bytes
  `07 11` followed by the exact UTF-8 canonical name. A saved callable keeps its identity
  across time and authorized compartments, including as a value returned by either
  method.
- From normal native provision, admit Script and an artifact for the exact tuple,
  persist extracted method references and ordinary nested results, and invoke the
  retained reference after reopening. Exercise base and consumer paths when
  admitted. Validate the exact identities in checkpoint and typed transfer routes
  and reject their injection into the predecessor. Check ordinary successful
  publication, caught guest throw, fuel and quota abort, store failure and retry.
  No active native enumeration state is part of a committed checkpoint. Verify
  observable parity and the same debit order for each additional execution target
  before its admission.

### Native development evidence

The native candidate at `b646fe0a5` provisions the base tuple on MemoryStore and
SQLite layout 3. The [guest checks](../../tests/object_enumeration63.rs) exercise
snapshot ordering after deletion, recreation and enumerability changes, explicit
Proxy trap order and receiver, abrupt completion, array holes, isolated UTF-16
surrogates, byte subviews and actual undefined result elements.
The [fresh-process SQLite fixture](../../tests/object_enumeration63_reopen.rs)
persists the two extracted intrinsics, aliased nested results, a Symbol and a BigInt.
It compares warm and cold completions and every observed debit boundary.
A one-credit-short attempt leaves both the prior checkpoint and output batch intact.
The predecessor rejects a candidate artifact and retains its v29 Object surface.

The [SQLite point-read fixture](../../tests/object_enumeration63_points.rs) sees
the enumerability metadata of a skipped String and no access to its payload point.
A direct Get reads that same payload as a positive control. Increasing an Array's
length from 4 to `2^32 - 1` while retaining index 3 and the named property `z` preserved the read
trace. A byte subview crossing a page boundary read those two backing pages and
observed writes through a second view. The fixture checks warm and reopened stores.
After reopening SQLite, the fixture attempted both methods on a sparse 100 MiB byte view.
After charging for the virtual keys, the engine reported the own-key limit before
any payload-page read or result allocation. Retrying with one credit less exhausted
fuel before that debit. Both attempts rolled back. A subsequent subview read
observed the unchanged marker and touched only the last backing page.
A [reentrant guest workload](../../tests/object_enumeration63_resources.rs) measured
identical fuel for hidden Strings of 1 and 8,192 units.

The native adapter selects the closed v30 provider. Its once-initialized storage
contains 251 IDs, 251 records and their immutable descriptors, and 33 global recipes.
The lifted v29 structures have their own fixed inventories. Warm UTF-8 lookup
searches the sorted ID list. String and Symbol descriptor queries search the
specified owner's slice. The VM adapter returns scalar records, borrows the
descriptor sequence and iterates global recipes on demand. These lookup paths do
not retain the caller's names or allocate new permanent rows. The [integrated
test](../../src/realm_manifest/object_enumeration_tests.rs) queries all 251 IDs,
exercises hits and 4,096 distinct misses, and compares the new intrinsic Value
encodings with the predecessor's rejection.

## Original pinned Test262 cases

At Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735`, inventory every
original variant under the [entries directory][entries] and [values directory][values].
The directories contain 21 and 20 files respectively, each with a strict Script
variant. Keep the excluded variants in the inventory using the existing selector
and unchanged harness files.

| Cases in both directories unless indicated | Evidence |
| --- | --- |
| `exception-not-object-coercible.js`, `primitive-*.js`, `inherited-properties-omitted.js`, `symbols-omitted.js` | ToObject, virtual UTF-16 String indices, and filtering before Get. |
| `getter-adding-key.js`, `getter-making-future-key-nonenumerable.js`, `getter-removing-future-key.js`, `exception-during-enumeration.js` | Fixed snapshot, fresh descriptor observation and immediate abrupt completion. |
| `return-order.js`, `order-after-define-property.js`, and entries-only `order-after-define-property-with-function.js` | Own-key and result order. Record the original `compareArray.js` helper outcome. |
| `observable-operations.js` | Original Proxy and nested handler Proxy, using `proxyTrapsHelper.js`. Check one ownKeys trap then a descriptor/Get pair for each eligible String with the original Proxy as the Get receiver. |
| `function-length.js`, `function-name.js`, `function-property-descriptor.js`, `not-a-constructor.js` | Original helper and metadata checks. Record the exact lockdown differences for name and length configurability and the constructor row's writability and configurability. |
| `tamper-with-global-object.js`, `tamper-with-object-keys.js` | Original independence probes assume successful writes to the Object global or its keys property. Retain lockdown and use directed checks for array creation and internal dispatch independence. |

Run the original cases against the exact predecessor and admitting successor.
Record phase, status, harness, engine and corpus identities, and preserve observed
failures. Apply the existing per-case lockdown applicability policy to the exact
assertions that depend on primordial mutability. Preserve independent harness and
unsupported-route attribution. Empty-harness directed probes and diagnostics with
alternative harnesses supply separate evidence and contribute zero official passes.

[entries]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735/test/built-ins/Object/entries
[values]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735/test/built-ins/Object/values

### Development shard observations

Run the native test runner with `--script-profile 63 --shard object-enumeration-development`.
The pinned inventory contains 41 strict and 41 sloppy variants. Two strict
`tamper-with-global-object.js` cases remain under runtime-compilation review.
Both profiles 62 and 63 attempted the other 39 strict originals. Each recorded a
harness error before the body ran. The original-harness comparison contributed
zero passes for these methods.

The separate `--diagnose-own-method` run at 63 recorded 31 passes, six harness
errors and two failures. The six metadata cases stopped during the property
helper. The two failures assign to frozen Object.keys. This diagnostic does not
count toward the original-harness results.
