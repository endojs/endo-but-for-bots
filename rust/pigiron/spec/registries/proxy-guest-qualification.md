---
id: proxy-guest-qualification
kind: registry
target: rust
depends: [proxy-guest-family, proxy-native-profile, test262, intrinsic-metadata-provider]
affects: [INTRINSIC-PROVIDER-STORAGE-1, PROXY-INTRINSICS-1, PROXY-DISPATCH-1, PROXY-TRAPS-1, PROXY-REFLECT-1, PROXY-CLASSIFY-1, PROXY-HARDEN-1, PROXY-DURABLE-1, PROXY-WORK-1]
---

# Proxy and Reflect qualification

These are release acceptance criteria. Require independent expected values,
completions and event traces derived from the pinned algorithms and PigIron
contracts. Observe the guest boundary through native Script admission and
delivery, including host tests of storage and metering. Run supported target
hosts with the same semantic vectors and compare portable observable results.
Record the selected compatibility tuple and resource schedule with the results.
Use the [candidate native profile](proxy-native-profile.md) for the tuple, manifest,
resource schedule and registration evidence.

## Qualified building blocks

The [slot transitions](../nodes/proxy-slots.md) passed eleven independent checks.
Of 43 targeted mutations, the checks killed 23, and the runner marked 20 invalid.
The [record codec](../nodes/proxy-record.md) passed ten checks, including strict frame
bounds, borrowed intrinsic names and preservation of the output buffer on failure.
The checks killed all 26 final record mutations.
The [v29 manifest qualification](../holes/evidence/intrinsic-manifest-v29-amended/report.md)
covers 249 canonical identities and 33 global recipes.
Eleven independent checks passed and killed all 109 mutations within the metadata contract.
One further mutation exposed unbounded retained storage under repeated lookup.
The integrated resource qualification below covers that behavior.
All three units have full graph locks.
Guest dispatch, metering and restart use the end-to-end vectors below.

## Warm intrinsic metadata lookups

Qualify [INTRINSIC-PROVIDER-STORAGE-1](../nodes/intrinsic-metadata-provider.md#requirements)
with the [workload history policy](../nodes/workload-measurement.md#requirements).
Record the candidate source, native build and initialization policy.
Exercise a fixed admitted lookup in successive warm windows and use distinct rejected
intrinsic names, symbol names, descriptor keys and protected names.
For a structural bound, account for every retained representation and verify reachable
warm paths, including any inherited lookups.
For an allocation measurement, isolate retained provider storage from temporary and
caller-owned allocations.

For the native profile 62 candidate, `ScriptProfile::manifest` selects
`RealmManifest::V29`.
The adapter converts admitted IDs, object shapes, descriptors and globals by value.
It borrows the provider object for own-key iteration and stores no lookup results.
The provider's single `LazyLock` owns tables for 249 IDs, 249 object records and 33
initial global recipes, with a fixed set of own descriptor slices built during
initialization.
Initialization lifts the finite predecessor inventories.
Warm object lookup indexes the initialized table.
Descriptor lookup scans the selected object's slice.
Intrinsic name search and UTF-16 key comparison borrow the inputs, and only names
from the initialized inventory leave the provider as metadata.
Scalar queries project an admitted ID through the predecessor representations to the
fixed scalar slots.
Well-known symbol admission uses a fixed list, and protected-name checks compare
the borrowed input through the finite predecessor chain.
These paths add zero permanently retained storage after initialization, regardless
of which names miss.

The diagnostic ran as a native Cargo test on arm64 Darwin with Rust 1.91.1 against
v29 source SHA-256
`898447018093daa2b2927197b469bcad0347445b344b99b67da9f80982c5c6ca`.
It warmed the full object inventory and initial globals before running two windows
of 1,024 Object lookups and distinct rejected names.
Run it with
`cargo test --offline --locked -p pigiron --test proxy62_manifest_retention -- --nocapture`
in the profile 62 candidate tree.
The same candidate passed five guest tests for own-key dispatch and its resource limits
with `cargo test --offline --locked -p pigiron --features conformance-cli --test proxy62_keys`.

| Provider | Distinct Object record addresses after 1,024 probes | After 2,048 probes |
| --- | ---: | ---: |
| Profile 62 candidate | 1 | 1 |
| Isolated P249S105 variant | 1,024 | 2,048 |

P249S105 replaces a table borrow with one leaked boxed record per `object` call.
The diagnostic observes that growth while both implementations return equal record contents.
The structural bound determines acceptance.
Address counts corroborate the source audit and do not constrain other bounded implementations.
This qualifies the candidate's integrated lookup bound.
Independent v29 conformance remains scoped to the unit's declared requirements.

## Guest semantics

| Vector | Required observations |
| --- | --- |
| Primordial surface | Compare ordered own keys, frozen descriptors, alias identity across compartments, names, lengths and roles for Proxy, Proxy.revocable, complete Reflect and the Object constructor with its new assign, isSealed and seal methods against an independently authored inventory. Test extracted native methods and the Proxy call without new. Verify a supplied newTarget with observable property lookup does not participate in allocating the Proxy. |
| Creation and revocation | Distinct allocations, ordinary result wrapper shape, revoker metadata and return value, repeated revoke, and object operands that are themselves revoked Proxies. Cover noncallable, call-only and constructive targets. Exercise all installed internal methods on a revoked Proxy and observe TypeError before trap lookup, with role bits unchanged. |
| Trap lookup | Inherited accessor returns a callable with a trace of its receiver and order. Repeat with a Proxy handler, a throwing lookup, null, undefined and a noncallable. Check actual trap arguments and handler as this. A selected trap that throws must prevent later target observations. |
| Prototype and extensibility traps | For get/setPrototypeOf, distinguish extensible from nonextensible targets, identical from different prototypes, and a primitive getPrototypeOf result. For isExtensible and preventExtensions, cover agreeing and disagreeing results, plus a false preventExtensions result before target queries. Use a Proxy target with a trace for the invariant queries. |
| GetOwnProperty and DefineOwnProperty | Use absence, a configurable property, a fixed accessor, and a nonconfigurable writable data property. Exercise adding to a nonextensible target, claiming an incompatible descriptor, hiding a required property, an invalid trap-result type, omitted fields and the writable-to-frozen edge. Use descriptor getters and a nested target Proxy to assert exact conversion/target-observation order and the winning throw. Inspect the field presence of the descriptor object received by defineProperty. |
| Get and Set | Verify fixed own data with NaN and both zero signs, and absent accessor getter and setter cases. Check a false Set against Reflect and strict assignment. Use accessor receivers distinct from target and Proxy, inherited traps and nested forwarding. Exercise a receiver Proxy that supplies its own descriptor and definition methods. |
| Has and Delete | Verify legal absence, failure to hide nonconfigurable or nonextensible own properties, and outcome translation in Reflect, `in` and strict `delete`. Check the branches where a trap result skips target reads. |
| OwnPropertyKeys | Use inherited and accessor array-like indices, mixed String and Symbol keys, invalid element types, duplicates by exact identity, noncanonical index order and a throwing later index. Verify list conversion, duplicate detection, nested-target queries and descriptor checks in order. Cover omitted nonconfigurable keys and omitted or extra keys on a nonextensible target. Observe the returned order in Reflect.ownKeys and through Object.keys, Object.assign and object spread. |
| Call and Construct | Test apply result and construct's required object result, argument array identity and shape, exact thisArgument and effective newTarget, forwarding through a target Proxy, bound forwarding and distinct constructor target. Vary omitted and explicit undefined newTarget. With reentrant list getters record Reflect's role validation and first abrupt completion before dispatch. |
| Reentrant mutation | Revoke during trap lookup and during trap execution. Check current dispatch completes with its captured handler/target when permitted, including missing-trap forwarding, and a fresh operation throws. Mutate or freeze the target inside the trap and verify the subsequent target observations and result. Include a nested target trap that revokes or throws during outer invariant checks. |
| Ordinary-prototype boundary | Install trap-bearing and revoked Proxies as ordinary prototypes without running GetPrototypeOf. Then exercise Get, Set, HasProperty, super receiver handling and prototype reflection. Compare rejected ordinary prototype cycles with metered recursive guest operations across an exotic edge. |
| Consumer integration | Trace traps for descriptor APIs, Object integrity APIs, rest/spread, Object.assign, for-in, instanceof, coercion, JSON, array methods and species. For Object.freeze/seal and Object.isFrozen/isSealed compare extensibility, keys, descriptor reads and definitions with the specified order, including a false or throwing trap that terminates the operation. For for-in assert the required observations under the permitted Proxy latitude. |
| Classification and authority | Compare callable classification before and after revocation. Check Array.isArray through nested live and revoked proxies and corresponding JSON, array species and Object.prototype.toString effects. Exercise GetFunctionRealm via native constructor fallback with a logical foreign-compartment Proxy newTarget. Distinguish authorized intercepting traps from trapless delegation into the target's checked call or construction path. Check retained receiver authority and defining lexical compartment. Exercise private-element, Map, Promise, typed-array and Compartment receiver checks with a wrapper whose target alone has the brand. |
| Native harden | A Proxy as the root or reachable via a prototype, data descriptor or accessor-function edge rejects before invoking any of its spies, including revoked and callable cases. Compare every original descriptor, prototype and extensibility flag before and after rejection, including siblings visited earlier. Compare these results with Object.freeze's observable traps. Harden a revoker before calling it and verify revocation. |

## Storage and resource witnesses

- Persist a live Proxy and its revoker, reopen and confirm shared identity through
  multiple roots, exact roles, intact target/handler authority, and subsequent
  revocation. Persist the revoked state, reopen and observe the same TypeError
  and stable roles. Repeat with a revoker-only root and with alternately rooted
  target or handler. Include codecs and transfer paths admitted by the profile.
- Observe logical inventory and storage projection before and after revocation.
  Target and handler reachable only through the cleared slots become collectible.
  Revoker-only reachability retains a live Proxy. A consumed revoker no longer
  retains it. Independent roots still retain their objects. Exercise unreachable
  records and lazy accesses with reads instrumented to detect a whole-heap scan.
- Exercise malformed paired slots, invalid identities or roles, invalid revoker
  links and compatibility tuples at their validated boundaries. Compare the
  durable snapshot across a successful delivery, a revocation followed by guest
  throw, and a failed unpublished checkpoint followed by retry from the same
  committed state. Compare operation results, logs, authority and logical fuel.
- Sweep the charged boundary for trapless forwarding chains, callable trap
  recursion, prototype reentry, OwnKeys duplicate work, list conversion,
  descriptor conversion and nested argument arrays. Verify deterministic stops,
  aggregate scratch exhaustion, capacity release after throw, and absence of later
  observations after a stop. Confirm a subsequent independent delivery can run.
- Validate predecessor tuples with independent admission, reopen and exact
  manifest observations. A successor's versioned records and intrinsic names
  require the registered compatibility tuple.

## Pinned Test262 originals

Inventory the pinned original corpus before changing the release selection.
Select the strict applicable originals in Proxy and Reflect directories and
inventory affected language, Object, Array, JSON and other built-in consumers.
Keep all original frontmatter and includes. Compare focused before/after reports
and the full corpus for changed dispositions.
Store case IDs, variants, reasons, outcomes, exact adapter replies, corpus and
selector revisions, and engine build identities.
Keep missing implementation distinct from scope exclusions and record harness
failures as such, without claiming body coverage.
Apply existing case-level applicability for non-strict variants, proper tail
calls, foreign intrinsic realms, runtime compilation and writes to locked
primordials. Proxy or Reflect feature tags alone do not justify a release
exclusion. Report any trace probes or altered-harness diagnostics independently
of original results.

## Native integration measurements

The development shard selected 546 strict variants from Test262 revision
`380d42b73e4b386bdd4364655ca130b03c3ba735`.
Using the original harness, all 546 stopped in setup before their test bodies ran.
The harness assigns to an inherited frozen `toString` on a prototype.
The separate diagnostic defines that method as an own property in the harness.

| Native build | Original harness setup errors | Diagnostic passes | Diagnostic failures | Diagnostic setup errors | Diagnostic unimplemented |
| --- | ---: | ---: | ---: | ---: | ---: |
| Profile 61 control | 546 | 42 | 439 | 65 | 0 |
| Profile 62 candidate, including Object and JSON consumers | 546 | 426 | 45 | 75 | 0 |

The profile 61 control executable SHA-256 was
`f2c14f578878f65a5883890537915a99e0ceb4976b6c3f32fedbb2936aef9a66`.
The profile 62 executable built from `e7ae946de` had SHA-256
`cb6d5b5ad9f7131fa29797ea6ca7a1efe37ff0b57e68a8d94ca491b7590ad812`.
The selector SHA-256 was
`85528f864bcbac9a8ae8f6807c3c2af202cd3ffff0987e5c36a0192882406b3b`.
Run the native Test262 adapter with `--script-profile 62 --shard proxy-reflect-development`.
Add `--diagnose-own-method` to reproduce the diagnostic.
Both measurement modes preserve the release selection and its exclusion ledger.

The full original run with the same executable and selector reported 3,315 passes,
33,903 harness errors, 922 unimplemented cases and 23 failures in the selected scope.
The inventory separately flagged 614 variants for applicability review.

Across all 103,719 original case variants, profile 61 and this profile 62 build produced
identical case rows, including exact adapter replies and exclusion reasons.
The [case ledger](proxy-profile62-test262.tsv) records source hashes, metadata and
replies for 1,365 variants across 698 source files.
It includes every Proxy-feature variant, every file under the Proxy and Reflect directories,
and every other file with “proxy” in its path.
The original dispositions in these rows were 753 excluded, 611 harness errors and one
flagged for applicability review.
The flagged Reflect.apply case calls `new Function()` when constructing its argument list.
The official columns apply to both builds.
The separate diagnostic columns cover the 546 exercised variants.
Of the control's 439 diagnostic failures, 384 passed on the candidate, 45 still failed
and ten stopped during harness setup.

## Native identity and tuple boundaries

Two native compartments shared the frozen Proxy, Reflect and Object identities.
The native surface checks exercised all thirteen internal methods after revocation and
observed a TypeError before any handler access for each.
The SQLite restart check stored all eighteen callable identities from the second compartment,
including the three inherited Reflect methods and the fifteen new identities.
A fresh process recovered and called each one with the same fuel as the warm control.

For both plain and consumer formats, profile 61 rejected each of the fifteen new native
names and the new Proxy and revoker header tags.
Profile 62 admitted every new name and preserved the inherited Reflect.apply wire identity.
Both profiles rejected foreign Code, a source grant under the other profile's digest, and
a grant pointing to the other profile's absent artifact.
A head and history relabeled together also failed Code validation.
Each refused SQLite import left the destination empty and a subsequent valid import succeeded.
The persisted format selects the manifest and fuel schedule together.
The transfer format has no independently mutable manifest or schedule field.

## Browser WASM storage and transfer

The browser consumer witness ran in headless Google Chrome 158.0.8127.37 with IndexedDB and a
`wasm32-wasip1` PigIron build.
It selected Script profile `62`, manifest `locked-realm-bootstrap-v29`, checkpoint format
`62+consumer-invoke-1`, and fuel schedule `pigiron-script-work-62+consumer-invoke-1`.
The fixture transfers a pending resolver and its captured callable Proxy and revoker in both
directions between native SQLite and IndexedDB.
It checks the active revoker's link in both pending images, then verifies that the Proxy and
revoker retain their identities with cleared slots in the retired image.

A second Chrome process resumes the pending delivery and stages both guest outputs, then an
injected IndexedDB transaction abort leaves the pending checkpoint unchanged at frontier `2`.
A third Chrome process exhausts fuel at `2,142` with the same unchanged checkpoint.
At exactly `2,143` fuel it completes and publishes tag `35` outputs `[42]` and `[43]` at ordinals
`0` and `1`, advancing the frontier to `3`.
These values check that the apply trap ran exactly once with the original target and handler,
revocation was idempotent, and the revoked Proxy still classified as callable and threw TypeError.
SQLite independently agrees on the retained output, frontier and fuel.
Reimporting the retired checkpoint preserves the output and prevents resolver replay.

Use the builds in the [browser fixture instructions](../../README.md#current-implementation-evidence) and run
`PIGIRON_VM_PROFILE=consumer-invoke-proxy62 node rust/pigiron/browser/test-vm.mjs`.
The native executable SHA-256 was
`3d03de7db3df954afa68201ee1b12aec66aed1b50cd189a2f8499ff015050b54`.
The browser WASM SHA-256 was
`4bac230bad2e1b978da6b326a1f328d5f6e6c745d518966a55ed6b4a8d6648a0`.

The base delivery fixture ran with `PIGIRON_VM_PROFILE=proxy62` in the same Chrome version.
Native memory and SQLite agreed with IndexedDB before and after transfer under format
`62` and fuel schedule `pigiron-script-work-62`.
An injected transaction abort after staging the outputs preserved the pending transfer image.
A 211-credit delivery left the same image intact.
With exactly 212 credits, invocation and revocation produced the ordered tag 7 payloads
`[8]` and `[42]` and advanced the frontier from 2 to 4.
After a new process reopened the settled checkpoint, the Proxy retained its identity and
callable role, its cleared slots remained observable, and verification produced `[43]`
at frontier 5 using 137 credits.
Exporting the settled IndexedDB checkpoint back to SQLite reproduced that verification.
Reopen and resume required zero source compilations.
The native executable SHA-256 was
`c10f244f6bd69d495edac74c70d659d8bc21b1aef095ab444064f9191ed64c33`.
The WASM SHA-256 was
`1bc49e72c609ce5c2315e3ae109dcbe7c3829b5a8815b8a03d81f1a8624bbbef`.

Both browser fixtures ran again with the two descriptor-definition debits during
revoker creation. The base seed's setup consumed 136 credits.
The pending-checkpoint resume still completed at 212 credits in the base fixture
and 2,143 in the consumer fixture. Neither resume creates a revoker.
The transaction-abort and one-credit-short cases preserved the committed image in both
fixtures, and the settled checkpoints reopened across SQLite and IndexedDB.
The corrected native executable SHA-256 was
`cd6e9173342d0000bd04a980beab8c80465ad155b659bae7f2e819c6b335dca4`.
The corrected browser WASM SHA-256 was
`545e0db04e0b38b6d0bc3c8936812f3cd712e4c6cf1ea156f37f88ced3e45e38`.

## Native fuel and point reads

The [native delivery tests](../../tests/proxy62_fuel_reads.rs) compare paid work with
the bytes and offsets read from the store as the budget crosses each boundary.
An ordinary property read used eight credits and two forwarding Proxies used fourteen.
A reentrant Get used 46, and rollback at 45 preserved the initial state for an exact retry.
The OwnKeys test stops at length and index reads, retained keys and duplicate comparisons.
A descriptor test used 64 credits and measured separate HasProperty and Get observations.
In a comparison of two 65-unit strings each operand required two credits.
A budget with only one left at that boundary preserved the unused credit.
Reflect.apply required 39 credits through a Proxy and 34 with an ordinary callable.
Both role checks observed only the object's role before any slot edges were required.

With the same cancellation and retry checks, the native delivery fixtures now cover
Has, Delete, Define, Set, both prototype methods and both extensibility methods.
The creation fixture takes 11 credits for `new Proxy(target, handler)` and 22 for
`Proxy.revocable(target, handler)`. The latter includes one debit before each
definition of the revoker's `length` and `name`.
The point traces distinguish each definition and verify that a failed attempt preserves
the allocation frontier. Calling the fixture's active revoker takes nine credits and
calling the consumed revoker takes eight.

The [invocation checks](../../tests/proxy62_invocation.rs) exercise bound and nested
Proxy calls, constructor validation order and fallback through a foreign compartment.
The [reentry checks](../../tests/proxy62_reentrant_semantics.rs) observe handler
mutation, revocation, abrupt completions and coercion from guest code.
The [prototype checks](../../tests/proxy62_prototype.rs) cover an installed Proxy
prototype after revocation, including ordinary own-property access and
`super` lookup.

The shared scratch witness nests Reflect.apply, a guest callback, Reflect.ownKeys,
its Proxy trap and another Reflect.apply. With 127 retained 65,535-unit strings,
four charged frames and three object references, 130,660 bytes remain.
An inner argument of 65,330 UTF-16 units exceeds that allowance by one byte.
The traced store sees the width probes and no payload copy for that argument.
With 65,329 units the argument fits, and the following undefined fills the remaining
byte. The delivery catches the guest sentinel and performs two more successful calls
at that same limit. Failed deliveries preserve the allocation frontier and staged
guest state. Replay at the exact fuel grant matches the clean delivery's reads and
staging.

## Cross-host observations of the thirteen live methods

The [shared guest Script](../../tests/support/proxy62/reflect-dispatch.js) calls every
live Proxy internal method through Reflect. Its handler is itself a Proxy and records
both method lookup and trap invocation. The independent expected order contains exactly
thirteen names. The guest checks target and handler identity, explicit receiver,
descriptor field presence, arguments Arrays, newTarget and the target's final state.

The native Rust surface suite ran this Script and checked its final boolean.
The native conformance adapter and Chrome 158 running the same Rust adapter compiled
to Wasm both reported normal completion. Changing the expected apply result from 27 to
28 made both report a runtime Error. Each request used an empty harness and explicit
Script profile 62. These are engine qualification fixtures outside the Test262 totals.

To reproduce an adapter request from the integration workspace root, run the following
command and pass the resulting JSON on standard input to each adapter.

```sh
node -e "const fs = require('node:fs'); const source = fs.readFileSync(process.argv[1], 'utf8'); console.log(JSON.stringify({scriptProfile: 62, harness: [], source}))" rust/pigiron/tests/support/proxy62/reflect-dispatch.js
```

The guest source SHA-256 was `9d4599704f818b34f58f370831a2b1d5a6c9d429bd82390b8867de1dac5fb2c2`.
The Wasm adapter SHA-256 was `71c8c98cd798a317087d2aa1811ed707ad52c8bdc60b7c70b2882c08093fad57`.

## Native Proxy and revoker reachability witness

The [native fixture](../../tests/proxy62_reachability.rs) projects a closed graph
from committed compartment-root, descriptor, prototype and object-header points.
A test-only decoder reads the fixture's exact byte shapes and traverses wrapper and
internal edges independently of the runtime Proxy decoder.
The target and handler edges keep their wire order.
The revoker can be the sole root for the live Proxy, target and handler.
After the revoker is consumed, its ordinary property and prototype still retain
their objects, and the former internal edges no longer contribute reachable identities.
Separate fixtures retain the target, handler or Proxy through its own global property.
The independently rooted revoked Proxy still throws TypeError after reopen.

The witness compares the projection from exact SQLite point reads with the projection
from the native typed-transfer logical inventory at the same committed head.
The transfer inventory also confirms that the detached headers remain present and that
revocation changes both slot records to their link-free encodings.
The fixture covers program and consumer delivery on physical layout 3.
It exercises only this fixture graph and verifies that the public logical inventory
still returns `UnsupportedFormat` for both Profile 62 tuples.
General inventory, bookmarks, projection and reclamation remain outside this registration.

In separate reopened runs, the fixture grows the count of physically retained object
headers from 16 to 1,038 by allocating unrelated objects.
The following measured widths and SQLite VM steps are identical at both sizes.
Each measurement includes the instrumented native open and committed head or group
admission work for that path.
The measured paths issue zero point-table full-scan steps and zero writes.
The bulk transfer inventory used as the oracle runs outside these measurements.

| Tuple | Path | Read records | Read bytes | SQLite VM steps |
| --- | --- | ---: | ---: | ---: |
| `62` | Live exact projection | 26 | 492 | 4,384 |
| `62` | Live guest property demand | 33 | 846 | 1,151 |
| `62` | Revoked exact projection | 22 | 457 | 3,796 |
| `62+consumer-invoke-1` | Live exact projection | 26 | 822 | 4,384 |
| `62+consumer-invoke-1` | Live guest property demand | 35 | 991 | 1,185 |
| `62+consumer-invoke-1` | Revoked exact projection | 22 | 691 | 3,796 |

Run the witness with
`cargo test --offline --locked -p pigiron --features native-sqlite,browser-cli,conformance-cli --test proxy62_reachability -- --nocapture`.
