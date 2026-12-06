# PigIron spec graph

See the [roadmap](ROADMAP.md) for current progress, verified milestones, open gaps and
the proposed order of work.

PigIron is a proposed Rust engine for deterministic, metered Hardened JavaScript.
A program should be able to create a closure, give it to another compartment, reach quiescence,
and call that same closure after a process restart.
The captured state, the closure's authority and the fuel cost must survive the restart.
SQLite should read only the records needed for the call.
The [million-object cold Map lookup](spec/nodes/vat-wake.md) measures that promise from
store open through durable publication and any work the lookup triggered.
The [performance workloads](spec/nodes/workload-measurement.md) compare the cost of the same
operation as input size, retained state, and delivery history vary.
The [GC storage contract](spec/nodes/gc-store-queries.md) defines indexed queries for
roots, edges, weak references and cleanup registrations across storage backends.
The [native measurements](spec/registries/gc-query-qualification.md) compare SQLite
seeks with scan-based controls over a million unrelated entries.
Native Script profile 50 supports fixed ArrayBuffer and Uint8Array allocations through
100 MiB. Use `ScriptProfile::LargeByteViews50` when compiling and
`create_large_byte_views_compartment` when provisioning. The
[SQLite hardening workload](spec/registries/native-uint8array-hardening.md) covers
sparse 100 MiB views and views with all 25,600 backing pages present, including a
fresh-process restart.
Hardening fixes the view's ordinary properties and recursively hardens their values.
Its indexed bytes remain writable through the view and its aliases.
On native profiles 67 and 68, hardening a fully populated 100 MiB view used 22 fuel credits
and touched zero backing pages, including after reopening the SQLite store.
The eight-byte control used the same fuel and storage operations.
For a native Rust handoff, enable `native-sqlite` and `checkpoint-transfer`.
Pass the image from `SqliteStore::export_transfer` directly to
`SqliteStore::import_transfer` on a fresh destination.
The [native qualification](spec/registries/script-large-byte-views.md) verifies the
contents of every backing page after import under both profile 50 tuples.
The [browser checkpoint fixture](spec/registries/script-large-byte-views.md)
also resumes a sparse 100 MiB view in Chrome and transfers it both ways between
IndexedDB and native SQLite.
The [dense browser fixture](spec/registries/native-uint8array-hardening.md#cold-browser-fixture)
commits all 100 MiB to IndexedDB before closing Chrome.
In a fresh Chrome process, hardening used 22 credits and touched zero backing pages.
Native profile 51 adds [`Uint8Array#set`](spec/registries/script-typed-array-set.md),
including full-span copies, overlapping views and array-like sources with live getters.
Profile 52 adds [named async function expressions](spec/registries/script-async.md).
Compile with `ScriptProfile::NamedAsyncFunctions52` and provision with
`create_named_async_functions_compartment` to use a function's private name for recursion
before or after an `await`, including across a checkpoint restart.
Profile 53 adds [`Array.prototype.reduce` and `reduceRight`](spec/registries/script-array-reduction.md).
Compile with `ScriptProfile::ArrayReduction53` and provision with
`create_array_reduction_compartment`.
Each method checks for the next property as it runs, so callbacks observe changes to
later entries and inherited properties in the specified direction.
Profile 54 adds [Unicode property escapes](spec/registries/script-regexp-unicode-properties.md)
to RegExp literals and constructors in Unicode mode.
Compile with `ScriptProfile::RegExpProperties54` and provision with
`create_regexp_properties_compartment`.
For example, `/\p{Script=Deseret}/u` matches a Deseret letter encoded as a UTF-16 surrogate pair.
Profile 55 adds the [native String.fromCodePoint method](spec/nodes/string-from-code-point.md).
Compile with `ScriptProfile::StringFromCodePoint55` and provision with
`create_string_from_code_point_compartment`.
In that profile, `/\p{Script=Deseret}/u.test(String.fromCodePoint(0x10400))` evaluates to true.
Profile 56 adds [Array and Uint8Array string conversion](spec/nodes/array-prototype-to-string.md).
Compile with `ScriptProfile::ArrayPrototypeToString56` and provision with
`create_array_prototype_to_string_compartment`.
For example, `String([1, 2])` yields `"1,2"`, as does calling the shared
`toString` method on a Uint8Array containing those two bytes.

Profile 57 adds the [BigInt function and boxed values](spec/nodes/bigint-guest-objects.md).
Compile with `ScriptProfile::BigIntObjects57` and provision with
`create_bigint_objects_compartment`.
For example, `BigInt.asUintN(8, Object(-1n))` yields `255n`.
A stored wrapper keeps its identity, properties and integer value across restart.

Profile 58 adds [exact BigInt comparison](spec/nodes/bigint-guest-comparison.md).
Compile with `ScriptProfile::BigIntComparisons58` and provision with
`create_bigint_comparisons_compartment`.
For example, `9007199254740993n > 9007199254740992` is true, and
`9007199254740993n == "9007199254740993"` is also true.

Profile 59 adds [BigInt bitwise operations, shifts and powers](spec/nodes/bigint-guest-operators.md).
Compile with `ScriptProfile::BigIntOperators59` and provision with
`create_bigint_operators_compartment`.
For example, `(-3n >> 1n) ** 3n` yields `-8n`.

Profile 60 adds [bulk property descriptors](spec/nodes/object-descriptor-guest-family.md).
Compile with `ScriptProfile::ObjectDescriptors60` and provision with
`create_object_descriptors_compartment`.
Use `Object.create(proto, Object.getOwnPropertyDescriptors(source))` to copy own
properties, including accessors and Symbol keys, onto a new object with prototype `proto`.
The [native hardening fixture](spec/registries/native-uint8array-hardening.md#native-release-profile-60)
compares hardening a 100 MiB byte view with requesting its indexed descriptors,
on sparse and fully populated backing stores.

Profile 61 adds [JSON.parse and JSON.stringify](spec/nodes/json-guest-family.md).
Compile with `ScriptProfile::Json61` and provision with `create_json_compartment`.
For example, `JSON.parse('{"n":7}', (key, value) => key === 'n' ? value + 1 : value)`
returns an object whose `n` property is 8.
Parsing, revivers, replacers and serialization use the active delivery budget.
The [checkpoint fixture](tests/support/json61/README.md) saves the methods and resumes
an asynchronous function that calls them after reopening the store.

Native development profile 67 adds persistent WeakMap and WeakSet point operations.
Compile with `ScriptProfile::WeakCollections67`, initialize the SQLite store with
`SqliteStore::open_weak_collections`, and provision with `create_weak_collections_compartment`.
After publication, `SqliteStore::open` recognizes the existing store layout.
The [native restart tests](tests/weak_collections.rs) compare uninterrupted execution
with resuming a saved Promise resolver, generator or async generator through a WeakMap
in a fresh process.
Weak entry reclamation and checkpoint exchange for this development profile are still
under qualification.
Native development profile 68 adds the FinalizationRegistry constructor, `register` and
`unregister`. Use `ScriptProfile::FinalizationRegistry68`,
`SqliteStore::open_finalization_cells` and `create_finalization_cells_compartment`.
Registration cells and their token index survive publication and reopening.
The [native Script tests](tests/finalization_registry.rs) exercise rollback and replay.
For an explicit audit, both native stores provide `verify_finalization_registration_image`
on a committed head. It checks the full registration partition and referenced identities.
Ordinary wake, registration and unregistration use selected records.
The [GC query measurements](spec/registries/gc-query-qualification.md) report the
storage cost of a selected lookup among one million unrelated registrations.
The [release contract](spec/nodes/finalization-registry.md) separates two replayable inputs.
Logical GC runs to completion and records eligibility without invoking guest code.
The consumer may publish and reopen before making a separate call to run finalizers.
The consumer owns the external queue and decides when to submit either input.
To exercise [native logical GC and cleanup](spec/nodes/finalization-native69-cleanup.md),
enable `native-finalization` and start with an empty `MemoryStore`.
For SQLite also enable `native-sqlite` and use `SqliteStore::open_finalization_registry`.
Call `vm::create_finalization_registry_compartment`, compile and install for
`ScriptProfile::FinalizationRegistry69`, then use `vm::run_delivery` for ordinary scripts.
On the same writer, call `vm::run_collection` with `CollectionInput` and a fuel budget.
Call `vm::run_cleanup_delivery` separately with a positive `callback_limit` and its own budget.
Both calls return `DeliveryProgress`.
If fuel runs out, earlier successful inputs stay staged and the failed input can be replayed.
Commit a quiescent group with `FINALIZATION_CLEANUP_FORMAT` at the consumer's chosen boundary.
A fresh writer recovers pending finalizers without running them.
The feature leaves default execution and historical stores unchanged.
Format 69 has no browser, checkpoint transfer or consumer invocation entry point.
The [Test262 results](spec/registries/finalization-registry-qualification.md)
separate the original harness from the own-method diagnostic.
With `gc-queries` enabled, the native `vm::CollectionInput` and
`vm::CleanupDeliveryInput` codecs handle the two separate payloads.
The consumer supplies the enclosing message type and controls its log.

The [project charter](spec/decisions/project-charter.md) records the owner's requirements.
The graph defines the release requirements. The Rust crate currently realizes the first slices.
The declaration blocks describe interfaces. Rust is the implementation language.

## Read the graph

Each arrow points from a prerequisite to the behavior that uses it.
The SQLite adapter and the heap both depend on the logical store contract.

```mermaid
graph LR
  language[Strict JavaScript] --> aot[AOT artifacts]
  language --> realm[Lockdown and compartments]
  aot --> realm
  language --> meter[Metering]
  store[Checkpoint store] --> sqlite[SQLite]
  store --> heap[Persistent heap]
  aot --> heap
  realm --> heap
  aot --> turn[Persistent turn and replay]
  realm --> turn
  meter --> turn
  heap --> turn
  heap --> map[Persistent Map]
  meter --> map
  map --> wake[Cold vat wake]
  sqlite --> wake
  aot --> browser[Browser WebAssembly]
  realm --> browser
  heap --> browser
  store --> browser
  turn --> browser
  language --> conformance[Test262 conformance]
  browser --> conformance
  turn --> wake
  wake --> perf[Workload measurements]
```

| Behavior | Question the node answers |
| --- | --- |
| [Strict language](spec/nodes/language.md) | What must an accepted script mean, including early errors, strict calls and closure capture? |
| [Ahead-of-time compilation](spec/nodes/aot.md) | How can a runtime without a compiler validate, authorize and invoke a portable program? |
| [Lockdown and compartments](spec/nodes/realm.md) | Which identities are shared, which authorities are local, and what does hardening traverse? |
| [Metering](spec/nodes/meter.md) | When is fuel charged, which work scales with guest input, and what happens on exhaustion? |
| [Backing store](spec/nodes/store.md) | What may a reader or writer observe across a commit, conflict or lost reply? |
| [Persistent heap](spec/nodes/heap.md) | How do aliases, cycles, closures and frozen intrinsic references survive a lazy restart? |
| [SQLite adapter](spec/nodes/sqlite.md) | What do indexed reads, transactions, durability settings and failure outcomes guarantee? |
| [Persistent native Map](spec/nodes/persistent-map.md) | How are identity keys and mutable entries retained and individually looked up? |
| [Cold vat wake](spec/nodes/vat-wake.md) | How much data may one Map lookup read in a fresh process with a million stored objects? |
| [Workload measurements](spec/nodes/workload-measurement.md) | Where does time or space go between host submission and a durable result, and which costs grow over a vat's lifetime? |
| [Turn and replay](spec/nodes/turn.md) | What publishes together, and what can a caller safely retry? |

## Release scope and consumer control

The [charter](spec/decisions/project-charter.md) includes native and browser WebAssembly
execution, closures, Arrays, Uint8Array, ArrayBuffer, Promises, async/await, and native Map
point operations. Modules, runtime compilation of new source and machine-code AOT are deferred.
Broad strict ES2025 syntax and standard libraries are the release target.
The [Test262 contract](spec/nodes/test262.md) requires the relevant official tests to pass.
The [first language profile](spec/decisions/aot-artifact.md) specifies its grammar and built-ins.
The [browser contract](spec/nodes/browser.md) requires actual execution and cross-target restart.

One Realm supplies shared frozen intrinsics. Each compartment has a distinct global object,
global lexical environment and evaluator authority. A function keeps its home compartment
when passed across a boundary. See [lockdown and compartments](spec/nodes/realm.md).

A crank handles one inbound message and drains all runnable jobs.
A pending Promise can wait for a later message while the machine is quiescent.
For example, a handler stages an outbound request and awaits its answer. Once jobs drain, the
consumer may publish the checkpoint and dispatch the request. A later inbound answer resumes
the same await, even if the VM restarted in between.
The trusted consumer chooses when to publish and may group quiescent deliveries.
Adapters may write private deltas during execution.
Publication installs the consumed input frontier, heap and ordered syscall batch atomically.
If fuel runs out, discard that delivery and allow retry with a larger budget.
The consumer controls output retention and dispatch.
See [delivery](spec/nodes/turn.md), [retention](spec/decisions/output-retention.md) and
[reconciliation](spec/holes/publication-uncertainty.md).

Fuel counts deterministic units of guest work per delivery. The counter accepts unsigned
64-bit budgets and detects overflow. Separate quotas bound logical resources such as call depth.
Cache hits, SQLite pages and real elapsed time cannot change a guest's fuel outcome.
The [fuel decision](spec/decisions/fuel-model.md) defines the rules.
The [cold-read budget](spec/decisions/cold-read-budget.md) gives the derivation and calibration
procedure for the provisional 48- and 84-page fixture limits.
The owner permits a [reviewed in-process native SQLite binding](spec/decisions/dependency-safety.md).

## Implementation and independent checks

Use the [native integration workflow](targets/native/README.md) for the consuming crate.
Its inventory covers engine source outside generated libraries and exposes the
profile 47 SQLite pilot's exact requirement, implementation and test mappings.
Use its `impact` command alongside the upstream graph command.
The [protocol](spec/registries/native-integration-protocol.md) distinguishes
reproducing a historical observation from independently accepting a behavior.

The [Script wire format](spec/registries/script-wire.md) defines the portable encoding for
the [compiler instructions](spec/registries/script-instructions.md).
The [execution registry](spec/registries/script-execution.md) defines the corresponding
guest operations and work debits.
The [registry gap](spec/holes/wire-registries.md) lists contracts still needed for release.
Each generated unit has a blind implementer and an independent check writer.
Use the [Rust verification record](spec/holes/rust-checks.md) before accepting a lock.
Run the native Rust suite, native Test262 adapter and fresh-process SQLite checks first.
Use the browser build to qualify Wasm execution, IndexedDB and cross-target checkpoint transfer.

## Current implementation evidence

Native development profile 66 adds `isFinite`, `isNaN`, `parseFloat` and `parseInt`.
The two parsers are also available on `Number` with the same function identities.
Compile with `ScriptProfile::NumericGlobals66` and provision with
`create_numeric_globals_compartment`.
The [qualification results](spec/registries/numeric-globals-qualification.md) include native
guest behavior, checkpoint rollback and the 160 selected numeric Test262 cases.

Native development profile 65 supports `Array.prototype.includes`, `indexOf`
and `lastIndexOf`, alongside the scoped regular expression modifiers from profile 64.
Compile with `ScriptProfile::ArraySearch65` and provision with `create_array_search_compartment`.
The [Array search qualification](spec/registries/array-search-qualification.md) records
the original Test262 results and the separate runs with a lockdown-compatible harness.

Native development profile 63 adds `Object.entries` and `Object.values`.
Compile with `ScriptProfile::ObjectEnumeration63` and provision a new base lineage
with `create_object_enumeration_compartment`.
Its [qualification record](spec/registries/object-enumeration-qualification.md)
covers guest behavior, fuel, targeted store reads, fresh-process SQLite restart and
the original Test262 harness outcomes. This opt-in tuple has native base-store support.
Consumer delivery and browser enrollment remain open.

Run the focused native guest and restart tests from the repository root.

```sh
cargo test --locked --offline -p pigiron --features native-sqlite,conformance-cli \
  --test object_enumeration63 --test object_enumeration63_reopen \
  --test object_enumeration63_points --test object_enumeration63_resources
```

Start with the native Rust VM and exercise durable behavior against SQLite.
Use browser runs to check the Wasm host boundary, IndexedDB and native-to-browser transfers.

Run the crate's independent checks with `cargo test --locked -p pigiron --all-features`.
The [compiler](src/compiler.rs) emits strict Script artifacts for a growing subset.
The [wire verifier](src/program_wire.rs) checks instruction boundaries, control-flow joins,
stack and lexical scope depths before execution.
The [guest execution tests](tests/script_execution.rs) exercise persistent global bindings,
closure calls after reopening, compartment-specific source grants and fuel rollback.
The literal artifact has separate exact and one-credit-short fuel vectors.

Native profiles 46 and 47 add persistent BigInt primitives and metered arithmetic.
Their qualification records distinguish the official Test262 outcomes from
diagnostic runs that reach bodies blocked by the original harness.
See the [primitive results](spec/registries/bigint-primitive-test262.md)
and [arithmetic and restart results](spec/registries/bigint-arithmetic-test262.md).

On profile 47, a bound `Map.get` read one entry and one value body after a fresh SQLite
restart at both 1,024 and 1,000,000 object keys.
Each lookup used 134 logical reads and 68 fuel units, with 36 and 41 scoped SQLite
page acquisitions respectively.
The [fixture measurements](tests/support/README.md#cold-bound-map-lookup-in-native-profile-47)
cover publication and last close.

The [store interface](src/store.rs) has in-memory and native SQLite adapters.
The SQLite checks reopen a database after process loss immediately before and after
publication.
The [cold guest Map tests](tests/vat_wake.rs) open real SQLite stores holding up to one
million distinct mapped objects in fresh processes.
Guest scripts look up numeric or object identity keys and stage an observable syscall.
The checks count adapter reads, bytes, and SQLite statement work through publication.
They detect enumeration and unrelated value reads.
The [SQLite page probe](tests/support/README.md) counts page acquisitions and attributes
comparisons with Map keys throughout the cold delivery, including publication.
On newly created stores, numeric hits used 10–11 acquisitions at 1,024 entries and 20–21
at one million, within the respective provisional ceilings of 48 and 84.
With one million object identity keys, format 7 used 59 acquisitions for a hit and
53 for a miss. The hit read the selected object. Neither case read unrelated object
bodies, order records or index masks.
Historical databases reopen in their original shared-table layout. On that layout,
format 7 used 273 acquisitions for the same hit and 170 for the miss.
The repeated-lookup negative control took eight million acquisitions.
A separate native I/O trace followed a midpoint hit and its adjacent miss from SQLite open
through publication and last close. Each fresh database held distinct mapped objects.
The trace identified collection-table pages by their precomputed page inventory.

| Numeric Map entries | Collection database reads (hit / miss) | WAL frames copied at close (hit / miss) | Combined WAL read and database write bytes at close (hit / miss) |
| ---: | ---: | ---: | ---: |
| 1,024 | 2 / 2 | 11 / 7 | 90,112 / 57,344 |
| 1,000,000 | 4 / 4 | 12 / 8 | 98,304 / 65,536 |

These four clean opens replayed zero WAL frames. All frames copied at close belonged to
pages outside the collection tree. A separate forced-recovery control recorded the same
collection page during both WAL recovery and checkpoint. The trace counts SQLite Unix
file operations, including the work after publishing the guest output.
Physical device reads, WAL-index maintenance and repeated processing of retained pages
remain partially attributed.
Reproduce the trace from the repository root:

```sh
PIGIRON_SQLITE_PAGE_EVENTS=1 python3 rust/pigiron/tests/support/sqlite-page-probe.py --include-ignored cold_guest_map_io
```

The [cold guest Set tests](tests/set_wake.rs) use the native split collection table and
durable ordinary objects as members.
Each unbound `has` or `size` delivery starts from a fresh copy of the same published
fixture, in a new process, and publishes its own output.
A warm control runs the same delivery on the writer connection and rolls back its
savepoint before measuring and publishing the second execution.
The locality checks include SQLite open, delivery, publication and last close.
The probe recorded the following scoped work on macOS.

| Live Set members | Retired members | Scoped pager acquisitions (hit / miss / size) | Scoped byte charge (hit / miss / size) |
| ---: | ---: | ---: | ---: |
| 1,024 | 0 | 37 / 37 / 29 | 154,173 / 154,067 / 120,793 |
| 1,000,000 | 0 | 45 / 45 / 35 | 188,102 / 187,996 / 146,120 |
| 1,024, with an aged cursor | 0 | 37 / 37 / 29 | 154,139 / 154,033 / 120,759 |
| 1,024, with an aged cursor | 1,000,000 | 45 / 45 / 35 | 188,052 / 188,069 / 146,152 |

A hit or miss attempts one membership record. Size reads wrapper metadata and issues
no membership search.
All three avoid order and mask records, element bodies, and collection writes.
The sparse successor test increases both an interior deleted gap and a deleted suffix
to one million ordinals.
The next step uses 16 mask reads in the short case and 20 in the long case, plus one
order read each. Both next-to-done steps use 16 mask reads and zero order reads.
Hit, miss, size, next, and next-to-done use 40, 39, 62, 68, and 53 fuel respectively
in the matching cold and warm runs.
Scoped pager charges include cache-served acquisitions and annotated B-tree inspection.
The VFS figures cover SQLite's file requests, including WAL checkpointing. The operating
system can serve them from cache.

```sh
CARGO_PROFILE_TEST_DEBUG=1 CARGO_INCREMENTAL=0 python3 rust/pigiron/tests/support/sqlite-page-probe.py --set
```

Review the [SQLite dependency and WAL conditions](spec/registries/sqlite-dependency-review.md)
before embedding this adapter.

The [Test262 runner and results](conformance/README.md) cover the full provisional selection
on native and a development shard on Chrome using the Rust VM compiled to WebAssembly.
The [Promise delivery tests](tests/promise_execution.rs) compare a pending Promise on
SQLite against uninterrupted execution, including a failed delivery retried with exact fuel.
They check the identity of retained resolvers, reaction order, output payloads and queue cursor.
The [native consumer reply tests](tests/consumer_sqlite.rs) wake a fresh SQLite process,
pass a typed reply to a retained resolver and resume the child's suspended await.
Fulfillment uses 1,028 fuel, rejection uses 1,040 and a previously claimed resolver uses 9.
A 1,014-fuel attempt rolls back after its first staged output.
The retry at 1,028 produces the same published records as uninterrupted execution.
At 1,024 and 1,000,000 unrelated Map entries the selected reply read 154 records
(13,668 bytes), staged 51 records (9,450 bytes) and used 4,675 SQLite VM steps
with zero full-scan steps. These adapter counters cover invocation in the cold process.
The separate cold Map lookup trace above measures collection page reads.
The [consumer delivery registry](spec/registries/consumer-message-delivery.md)
defines the opt-in checkpoint format, authority and publication rules.

The [async execution tests](tests/async_execution.rs) suspend a guest function with a live
receiver, captured cells, a partially evaluated expression and overlapping byte views.
They reopen SQLite, resume from the saved instruction and compare fuel and guest effects.
The [browser VM fixture](browser/test-vm.mjs) resumes a pending await in a fresh Chrome
process backed by IndexedDB and transfers the checkpoint to and from the native memory store.
A delayed IndexedDB read preserves the guest job order and consumed fuel.
Its consumer ingress fixture transfers live resolver pins from native SQLite to IndexedDB
and back, compares the typed reply, fuel and frontier, and verifies pin retirement after
handoff.
Browser validation uses the fixture's existing 64 MiB limit per serialized JSON frame.
This transport limit applies to the serialized image sent to the Wasm validator.
The [browser storage fixture](browser/test-indexed-store.mjs) exercises publication failure,
acknowledgement loss, point reads and output retention.
Both fixtures run from the repository root with the following commands.

```sh
cargo build --locked -p pigiron --features browser-cli,native-sqlite --bin pigiron-browser
cargo build --locked -p pigiron --features browser-cli --bin pigiron-browser --target wasm32-wasip1
node rust/pigiron/browser/test-indexed-store.mjs
node rust/pigiron/browser/test-vm.mjs
```

The opt-in RegExp43 fixture uses the same guest as the native retained-resolver transfer test.
It checks both transfer directions for format `43+consumer-invoke-1` and compares the
guest's RegExp identity, `lastIndex` coercion and capture indices through the retained reply.

```sh
PIGIRON_VM_PROFILE=consumer-invoke-regexp43 node rust/pigiron/browser/test-vm.mjs
```

The browser tests use Chrome with JavaScript Promise Integration for WebAssembly.
Set `PIGIRON_CHROME` to select the browser executable.
The [protected execution tests](tests/protected_execution.rs) retain pending returns, throws,
breaks and continues while a finally clause awaits, then compare reopened and uninterrupted
execution. The browser fixture also exercises pending returns and throws in both transfer directions.
Its profile 5 fixture reopens strict Script checkpoints containing a constructor with captured
bindings and an instance whose original prototype survives reassignment.
It also retains a guest-created compartment and its exact CRLF source grant.
An arrow created by the admitted Script keeps the child's global receiver when called from
the parent. A separate async arrow retains its enclosing receiver and arguments across
`await`. Both transfer directions preserve output order and the precise fuel boundary.
The profile 6 fixture transfers a partially settled `Promise.all`, a live Array iterator,
and a `for...of` body suspended at `await`. A later input mutates the Array, replaces the
custom iterator's `next` method and settles the remaining Promise.
The Array iterator reads the changed value, the aggregate preserves input order, and the
suspended loop calls the original `next` without invoking its getter again.
On this fixture, a 458-credit delivery rolled back and the 459-credit retry succeeded
on native and Chrome.
The [format 7 fixture](browser/map-fixture.rs) reopens active and exhausted Map iterators,
a captured native method, and a suspended Map loop awaiting `Promise.all`.
The next delivery clears the Map, reinserts the same object key, and resolves the Promise.
Fresh Chrome processes and both transfer directions preserved key identity, cursor order,
and the outbound batch. With 445 credits the delivery rolled back. With 446 it quiesced.
The [format 8 fixture](browser/pattern-fixture.rs) suspends destructuring while a default
waits on a Promise, with both open and exhausted iterators and selected binding references.
The test tracks which bindings are initialized, which iterator method runs, and which
outbound calls survive rollback. Native and Chrome spent exactly 4,954 credits to set up
the fixture and 2,424 to settle it. Each one-credit-short attempt rolled back.
Both transfer directions resumed from the original bytecode without recompiling.
The [native checkpoint tests](tests/binding_pattern_restart.rs) also reject malformed
private iterator, key and reference records.
The [format 9 fixture](browser/string-iterator-fixture.rs) suspends a guest loop at a
surrogate pair spanning two persisted UTF-16 chunks. Both native-to-Chrome and
Chrome-to-native transfers preserved the cached method, exhausted iterator aliases,
the exact UTF-16 output, and the original bytecode. Settlement used 348 credits on
each target, and 347 rolled back. A [heap test](src/heap/string_iterator.rs) traces
each yield through a maximum-length 65,536-unit string, checking the exact key and byte
bound for every read, including repeated exhaustion.
The [format 10 fixture](browser/promise-methods-fixture.rs) retains Promise
`finally` wrappers, their captured callbacks, and the settlement functions from
custom Promise constructors across a suspended async frame.
Native and Chrome restored the same ordered outputs in both transfer directions.
Setup, settlement and verification used 2,212, 929 and 760 credits respectively.
Setup and settlement each rolled back one credit short and replayed at the exact
budget. Restore and verification compiled no guest source.
The [official Test262 results](conformance/README.md) report the separate
strict-script compatibility measurements and the outstanding harness failure.
The [format 11 fixture](browser/for-in-fixture.rs) suspends three independent
`for…in` loops over one object, including two inside `for…of`.
Native and Chrome preserved their key order through descriptor and prototype changes.
Both transfer directions settled in 882 credits, and the 881-credit attempts rolled back.
The [scaling tests](tests/for_in_cost.rs) reopen SQLite before every fulfillment.
An interior wake took 166 credits and 259 point reads with either 16 or 32 keys.
Across the entire run, doubling the key count increased point reads from 4,328 to
8,536 and fuel from 2,794 to 5,530, including initial snapshot creation and final cleanup.
Changing one packed property value from 3 to 65,537 bytes left the wake trace identical.
The loop read one byte for that property's enumerable flag. An early break also had the
same trace with 1,000 and 1,000,000 reachable indexed values across 1,000 typed arrays.

The [profile 12 native tests](tests/reflection_keys.rs) cover
`Object.getOwnPropertyNames` and `Object.getOwnPropertySymbols`.
On cold SQLite, a sparse object with a three-byte descriptor and the same object
with a 65,537-byte descriptor both used 26 credits, made 60 reads and returned
574 payload bytes. Separate native processes seeded, settled and verified a
checkpoint containing captured reflection methods and an async frame.
Settlement rolled back at 118 credits and matched the control at 119, publishing
one output. The verification process observed the result arrays and their mutations.

The [profile 13 native tests](tests/bound_functions.rs) exercise persistent
`Function.prototype.bind`.
A bound call retains the target's home compartment, its receiver and its arguments.
A constructor uses the target's current prototype after restart.
Across three SQLite processes, settlement rolled back at 192 credits and the replay
at 193 matched the uninterrupted run.
A bound native call with no captured arguments costs three more credits than its direct
call.
Construction adds two.
A fresh native process called a saved `Map.prototype.get.bind(map)` on a SQLite
checkpoint with 1,024 entries and on one with 1,000,000.
Each entry held a distinct object with an independently recorded marker.
Both wakes returned the expected marker, read 104 records totaling 7,153 bytes,
used 68 guest credits, and performed zero SQLite full-scan steps.
The counts cover opening the store through publishing and reading the outbound batch.
The [cross-store fixture](browser/bound-functions-fixture.rs) saves a bound Promise callback
and aliased bytes, then resumes in either direction between native and IndexedDB.
On each target, settlement rolled back at 208 credits and published the same five ordered
outputs at 209.

The [native heap history measurements](spec/registries/native-workload-history.md) compare
live frames and retained records before and after settling pending Promises.
They also measure the store work of publishing each input separately and in groups.

The [profile 36 native wake](tests/vat_wake.rs) repeats the saved bound Map lookup
with 1,024 and 1,000,000 distinct ordinary-object keys and a distinct value object
per key.
Fresh processes used the stored reference to each fixture's midpoint key and
released the value's independently recorded marker only after commit.

| Entries | Logical point reads / key and payload bytes | SQLite returned records / payload bytes | Guest credits | Returned object ID (hex) | Marker bytes (hex) |
| --- | --- | --- | --- | --- | --- |
| 1,024 | 134 / 7,143 | 116 / 7,356 | 68 | `0000000000000405` | `29ac0789` |
| 1,000,000 | 134 / 7,143 | 116 / 7,356 | 68 | `00000000000f4245` | `526f9e7b` |

Both wakes read exactly one Map entry point and no order, mask, cursor or unrelated
object-body points, with zero collection writes.
Both profile 36 wakes took 3,838 SQLite VM steps and zero full-scan steps.
Logical point counts cover discovery and execution. SQLite record counts cover open
through release of the committed outbound batch.
The separate SQLite page probe measures pager-level work described by the
[vat-wake contract](spec/nodes/vat-wake.md).
Advance this fixture to the next release tuple without adding another million-entry
fixture. Keep the profile 13 measurements as the historical control.

The [iterable spread profile](spec/registries/script-spread.md) supports spreading
a synchronous iterable into a call, a construction, or an Array literal.
A suspended expression keeps its callee, receiver and partially assembled argument list.
The [native scaling tests](tests/spread_cost.rs) compare a wake with 16 saved entries
to one with 32. Neither intermediate wake read an earlier entry.
Completion read and deleted each saved entry once.
The [cross-store fixture](browser/spread-fixture.rs) resumes nested spread with sparse
Array holes and a receiver whose method changed while the guest was suspended.
Native and Chrome observed the original function and the updated aliased data.
Settlement rolled back at 382 credits and published the same ordered outputs at 383.

The [object rest and spread profile](spec/registries/script-object-rest-spread.md)
copies keys in ECMAScript order and checks each property's current enumerability before
reading it. A getter can change which later properties get copied.
Native [cost tests](tests/object_rest_spread_cost.rs) measured the same 25 guest credits,
42 point reads and 445 bytes when a skipped sparse Array property held either a 5-byte
or a 65,539-byte descriptor.
A [SQLite restart test](tests/object_literal_restart.rs) suspended the guest midway through
an object literal and verified that it resumed with the same partially built object.
The [browser fixture](browser/object-rest-spread-fixture.rs) also transferred this state
between native and IndexedDB. Settlement rolled back at 270 credits and published the
same four outputs at 271 in both directions.

The [object methods profile](spec/registries/script-object-methods.md) supports computed
keys, concise methods, accessors, and lexical `super`.
A [native SQLite test](tests/method_quiescence.rs) wakes five pending async methods
after the guest changes their home object's prototype.
It checks which references retain the old base, the receiver observed by each method,
FIFO outputs, and exact-budget retry on both fulfillment and rejection.
A [native point-read test](src/heap/method_home.rs) found that calling a method adds one
eight-byte home read and one guest credit to an otherwise equivalent ordinary call.
The [cross-store fixture](browser/object-methods-fixture.rs) reproduced the same outputs
in both directions between native MemoryStore and browser IndexedDB.
It rolled settlement back at 357 credits and published at 358.

The [exact Math profile](spec/registries/script-math.md) provides eight frozen constants
and thirteen deterministic methods, including directly rounded `f16round` and `sqrt`.
The built-ins are shared engine intrinsics. A saved guest alias retains its identity
across reopen without storing a copy of the intrinsic object.
The [native SQLite test](tests/math_checkpoint.rs) restored a captured closure and bound
Math method and checked ordered output, signed zeros, and the exact budget for replay.
Adding 1,600 unrelated guest objects left the delivery at 964 record reads, 41,763 bytes,
and 883 guest credits. An 882-credit delivery staged three outputs and rolled back all three.
The [cross-store fixture](browser/exact-math-fixture.rs) verified the same numeric results
and coercion order when moving an image between native MemoryStore and browser IndexedDB.

The [Array methods profile](spec/registries/script-array-methods.md) adds
`Array.isArray`, `forEach`, `push` and `pop`.
The [native cold-wake test](tests/array_methods_cold.rs) compared one unrelated
reachable object with one million and found identical record reads and fuel.

| Operation on wake | Records read | Bytes read | Guest credits |
| --- | ---: | ---: | ---: |
| `Array.isArray` | 50 | 5,567 | 22 |
| `push` | 69 | 6,041 | 38 |
| `pop` | 63 | 5,872 | 34 |

The fixture checks the exact point keys and records zero SQLite full-scan steps.
For sparse `forEach`, a missing index cost two credits and required no value read.
The [cross-store fixture](browser/array-methods-fixture.rs) saved a bound `forEach`
and observed later mutations within the captured length.
After a caught guest error, completed writes and deletions survived restart.
At 548 credits the complete delivery rolled back. At 549 credits both targets
published the same ordered outputs.

The [guest Symbols profile](spec/registries/script-symbols.md) preserves fresh and registered
Symbol identities across checkpoints, including identities held only as property or Map keys.
The [native SQLite test](tests/symbol_cold.rs) registered one million distinct names through
1,000 guest deliveries and retained one additional registered Symbol as the lookup target.
It compared that checkpoint with a control containing 1,001 names and the same number of
completed inputs, since SQLite stores the input count in decimal.
Each measured operation opened a fresh store handle, ran the guest and committed its output.

| Cold Symbol operation | Records read | Bytes read | Records written | Bytes written | Guest credits |
| --- | ---: | ---: | ---: | ---: | ---: |
| Registered hit and identity check | 32 | 5,214 | 3 | 38 | 27 |
| Register a missing name | 28 | 5,151 | 7 | 175 | 34 |
| Recover the name with `Symbol.keyFor` | 31 | 5,193 | 3 | 46 | 26 |

Both registry sizes had the same costs and zero SQLite full-scan steps.
In a separate test, growing an unrelated reachable graph from one object to one million
left the exact selected keys and byte widths unchanged.
Reading and updating a Symbol-keyed property took 45 record reads and 35 credits.
Looking up, updating and deleting a Symbol-keyed Map entry took 104 reads and 94 credits.
Neither operation read the Symbol description.
A captured closure performing `map.has(s) && map.get(s) === s` read three fixed-width
identity records when the value was `s`, and four when it was a distinct Symbol.
After reopening, replay at the exact budget published the same two outputs.
The [checkpoint fixture](browser/guest-symbols-fixture.rs) also suspended two async functions
with Symbol keys, then resumed them after transfer between native Rust and browser IndexedDB.

The [coalescing profile](spec/registries/script-coalescing.md) compiles the strict
`left ?? right` expression. The branch examines the left Value's tag in place.
Keeping a non-nullish left operand costs one guest credit. Taking the right operand
costs two credits in addition to evaluating the operands.
The [native tests](tests/coalescing_restart.rs) measure the same branch cost for
a maximum-length String, an object and a dynamic Symbol.
A fresh SQLite open resumed four pending awaits and published the same effects
as uninterrupted execution. The [cross-target fixture](browser/coalescing-fixture.rs)
also transferred that state between native Rust and IndexedDB, exhausting at 707
credits and finishing at 708 on both targets.

The [Number exponentiation profile](spec/registries/script-exponentiation.md) supports
`**`, `**=` and the frozen `Math.pow` intrinsic.
The [native execution tests](tests/exponentiation_runtime.rs) exercise all three entry points,
including property coercion, getters, setters and exact fuel replay.
The [numeric qualification](spec/holes/evidence/number-power/qualification.md) records
1.3 million native reference comparisons, plus a shared 80,219-input native and browser corpus.
The [source audit](spec/holes/number-power-source-audit.md) lists the arithmetic and work
differences that the public result-bit checks still miss.

The [checkpoint fixture](browser/exponentiation-fixture.rs) leaves six async functions suspended.
Before settling them, a later delivery replaces a receiver binding, changes how a property
key converts, changes a method's home prototype and introduces a shadowing global lexical binding.
The Rust VM recovered the original reference components on a fresh SQLite open.
The delivery exhausted at 492 credits, then finished with 493 credits and the same published
outputs as the uninterrupted run.
The IndexedDB transfer test repeats those observations and checks that the resumed operation
reads none of 128 unrelated guest property records.

The [Number bitwise profile](spec/registries/script-bitwise.md) adds unary complement,
bitwise AND, OR and XOR, the three shifts, and their compound assignments.
The [native runtime tests](tests/bitwise_runtime.rs) compare results at binary64 and integer
boundaries and exhaust a delivery at each budget below the exact cost of a compound write.
The [checkpoint fixture](browser/bitwise-fixture.rs) resumes six suspended frames with
the original member reference, Super base, and retained operand values.
Settlement exhausted at 761 credits and finished with 762 in MemoryStore, reopened SQLite
and browser IndexedDB. The [native Test262 results](conformance/README.md) retain the
dispositions of all selected variants and report the unchanged harness failures.

The [boxed scalar profile](spec/registries/script-boxed-scalars.md) adds the frozen
Number and Boolean constructors, ordinary wrappers, four Number predicates and
Number formatting in radices 2 through 36.
The [native guest tests](tests/boxed_scalars.rs) check observable conversion order,
receiver brands, ordinary overrides, preserved signed zero and exact fuel replay.
The [SQLite continuation fixture](tests/consumer_sqlite.rs) carries a null-prototype
Number wrapper, its bound method, a hardened Boolean and a Map key across an await.
An external reply after a fresh process starts produces the same fuel, output identities
and stored records as the run that keeps its SQLite store open.
The [native qualification](conformance/README.md) records the unchanged official
results and separately reports all 116 previously blocked bitwise test bodies.

The [AggregateError profile](spec/registries/script-aggregate-error.md) retains the ordered
errors array, its element identities and its cause across a checkpoint.
The [synchronous generator profile](spec/registries/script-generators.md) also preserves
a suspended generator's instruction position, lexical state and pending completion.
The [native generator tests](tests/generators.rs) exercise resumption through a yielding
`finally` block, delegated iteration and rollback on budget exhaustion.
The [transfer tests](tests/generator_transfer.rs) reopen a suspended generator, compare
its next output and work debits, and reject a mismatched consumer lineage.
The [generator Test262 ledger](spec/registries/generator-test262.md) gives separate
counts for official results and diagnostic runs of unchanged upstream test bodies.

The [Promise combinator profile](spec/registries/script-promise-combinators.md) adds
`Promise.any` and `Promise.allSettled`.
The [native SQLite fixture](tests/promise_combinators_sqlite.rs) retains callbacks and
pending results across process restarts and retries each resumed delivery after rollback.
The [cold callback test](tests/promise_combinators_cost.rs) compares 1,024 and 8,192
inputs for a result that still has outstanding inputs.
The first `allSettled` callback read 34 records and used 13 credits at each size.
Calling its opposing callback for the same input read 27 records, used nine credits
and wrote no records. Every measured delivery had zero SQLite full-scan steps.
Finishing an aggregate separately materializes its result in input order.

The [template literal profile](spec/registries/script-template-literals.md) compiles
tagged and untagged templates, including substitutions that suspend at `await` or `yield`.
Compartments sharing a Realm and the same admitted artifact see the same frozen template
object when they execute the same site after restart.
The [native SQLite fixture](tests/template_literals_sqlite.rs) measured 100 credits for
a one-segment site's first call and 91 for a repeat call, even with unrelated sites cached.
The repeat call read one eight-byte site record and one Array metadata record for the cache.
The [qualification registry](spec/registries/template-literals-test262.md) identifies the
89 strict Test262 cases and the upstream Promise harness that depend on these operations.

The [fixed Uint8Array iterator profile](spec/registries/script-uint8array-iteration.md)
preserves iterator position and observes writes through overlapping views after restart.
In the [native SQLite test](tests/uint8array_iteration_sqlite.rs), a keys step read
zero buffer pages and a values or entries step read one at both 4,098 and 65,536 bytes.
The [native qualification record](spec/registries/uint8array-iteration-test262.md)
includes the official full-suite comparison and the separate borrowed-Array controls.

Release qualification still requires the full compartment
and lockdown surface, broader standard libraries and Test262 coverage, and storage cost
evidence for every supported adapter.

## Native heap maintenance

For [native profile 69](tests/native_finalization.rs), the consumer calls
`run_collection` to completion and can later call `run_cleanup_delivery` to run finalizers.
Neither call sweeps unreachable heap records.
The [roadmap](ROADMAP.md) tracks physical reclamation separately from logical GC
and the read-only diagnostics below.

With `gc-queries` enabled, a quiescent profile-68 memory or SQLite group exposes
`finalization_inventory()` over its committed base and sealed edits.
Use `FinalizationInventorySource::next_point` with the preceding cursor and an explicit
read allowance.
A short grant leaves that cursor in place.
Dropping the view to edit the group requires a fresh walk.
This is an explicit maintenance operation and never part of ordinary vat wake.

For repeated exact reads, call `directory()` on that view and supply a
[`directory_budget`](src/store/finalization_inventory/directory.rs) to each step.
Each `advance` returns the next logical point and records a locator.
After exhaustion, `lookup` can reject an oversized body using its recorded width,
or reread the addressed point from that same writer.
The memory backend indexes keys in memory and SQLite uses a private temporary database.
Neither directory retains the point bodies.
The directory describes stored addresses only and confers no cleanup authority.

For a read-only trace, call `projection()` on the borrowed inventory.
Pass a logical work allowance to each `advance` until it returns
`ProjectionProgress::Complete`.
The [native projection](src/store/finalization_inventory/trace/projection.rs) checks
the source relationships, runs the ephemeron marker and cross-checks the weak target index.
A short grant defers a step. A failed check invalidates the trace.
After completion, `witness` reports whether the projection found a path to a typed node.
An unproven path gives no authority to clear that node.
Use `weak_reference_counts` to compare witnessed paths to owners and targets separately
for WeakMap keys, WeakSet members, registration targets and unregister tokens.
The [paired index tests](tests/finalization_weak_paths.rs) cover all four roles on one
identity, including a primitive WeakMap value and a target used as its own token.

Call `measure_collection(budget)` on a native inventory to measure a hypothetical
first GC with the profile-69 fuel schedule.
The [measurement driver](src/store/finalization_inventory/trace/projection/measurement.rs)
uses a fresh private projection for each attempt.
It charges logical payload widths before copying, counts the same Code probes on
cache hits and misses, and meters marking, discovery and proposed row changes.
A refused charge leaves the remaining credits intact.
The result reports fuel only and leaves the writer and input frontier unchanged.
The [paired tests](src/store/finalization_inventory/trace/projection/measurement/tests.rs)
compare the sequence of charges across memory, staged SQLite and reopened SQLite.

The [private writer tests](src/vm/finalizer_job/tests/collection.rs) use the same
metered pass to stage a complete collection on disposable memory and SQLite writers.
The first collection costs exactly the measured amount, including checks for an
empty eligibility history.
Running out of fuel preserves earlier staged outputs and both input positions.
A second GC can precede the separate cleanup call without running guest callbacks.
A later GC sees the consumption of those registrations.
These format 68 rehearsals cannot publish a profile 69 checkpoint.

After the trace completes, `verify_collection_edits()` checks a hypothetical first
collection and discards every proposed change.
This unmetered host diagnostic runs synchronously and returns false for an incomplete trace.
It cannot publish, run callbacks or affect the consumer's message queue.
The [paired edit tests](src/sqlite/finalization_trace_tests/collection.rs) compare
the exact proposed changes across memory and SQLite before and after reopening.
The [later collection tests](src/sqlite/finalization_trace_tests/later.rs) use a
private candidate heap and reopen the SQLite eligibility history between collections.
They check that held values retain their referents, token loss preserves clearing order
and retirement removes the registration from both indexes.
The [SQLite history tests](src/sqlite/eligibility_history/tests.rs) also exercise
rollback and retry within an outer transaction.
These tables remain separate from existing format-68 checkpoints.
The [layout 6 tests](src/sqlite/cleanup_layout_tests.rs) exercise private SQLite
provisioning, point routing, logical inventory and rollback of the two eligibility
indexes together with their history.
Reopening checks the table definitions, owner index, empty delta and clock bounds
without walking all pending entries.
The [memory history tests](src/store/finalization_eligibility/history/tests.rs)
check that group rollback restores the prior clock and locators using only changed
registrations.
The [successor guest tests](src/vm/finalizer_job/tests/successor.rs) install
actual profile 69 artifacts on private writers and run ordinary scripts,
GC and separate finalizer calls.
They compare logical points, fuel and ordered outputs across memory and layout 6.
They also exercise a failed ordinary input that unregisters both synchronously
and from a Promise reaction, followed by exact replay.
The writer selects the Code profile for all joins, including suspended functions,
generators, class plans, closures and templates.
The [publication checks](src/heap/weak_publication/eligibility.rs) compare the previous
and staged registration frames with both sets of changed eligibility rows.
The native trials run the same point checks used at publication after collection,
failed delivery, replay and callback execution.
A mismatched owner, missing index or extra pair of locators fails on both stores.
The trials also check each changed registration against independent writer history.
Deleting an entire pending registration with all its companions still fails.
The SQLite query uses the unique ordinal index.

The [native input tests](src/vm/finalizer_job/tests/successor/entry.rs) call
Script, GC and cleanup with the writer's own eligibility history.
They verify that a refused call on profile 68 leaves ordinary publication available.
For profile 69, an inconsistent GC clock invalidates the writer.
A short fuel budget leaves earlier inputs available for publication or replay.
SQLite probes the length of the selected registry record before loading the callback.
The [held-value tests](src/vm/finalizer_job/tests/held_fuel.rs) also check the
separate framing and payload charges before consuming a registration.

The [restart trials](src/vm/finalizer_job/tests/successor/restart.rs) use a
test-only commit entry point for native profile 69.
They compare a continuously running group with memory and SQLite groups that publish
and reopen between inputs.
The trials check every logical point, exact fuel accounting, opaque consumer markers,
the input frontier and retained output batches.
They cover limited cleanup, token loss, suspended guest code, loss of the last registry
reference and abort of a group that unregisters and consumes pending cells.
The [process tests](src/vm/finalizer_job/tests/successor/process.rs) exit a SQLite
writer before commit and after commit without acknowledging the result to its parent.
Reconciliation distinguishes replay from recovery of the already committed batch.
The [memory tests](src/store/memory/cleanup_publication_tests.rs) exercise settlement
in both directions with the eligibility history and its undo record.
The [public API tests](tests/native_finalization.rs) exercise ordinary publication,
reopen, exact fuel replay, unsupported roots and historical format rejection on both stores.
With `native-finalization` the process tests use the public writer and ordinary commit.
The [post-mark cursor](src/store/finalization_inventory/trace/projection/collection/steps.rs)
checks record and byte limits before each discovery, prior eligibility and ordered edit step.
The [paired tests](src/store/finalization_inventory/trace/projection/collection/steps_tests.rs)
compare fuel and edits across grants, including 64 registrations sharing a target,
a retained target with a dead token and a second collection before publication.
The consumer still sees a single collection call that runs to completion or rolls back.

Run the native restart and recovery tests from the repository root.

```sh
cargo test --offline --locked -p pigiron --features native-sqlite,native-finalization \
  --test native_finalization
cargo test --offline --locked -p pigiron --features native-sqlite,native-finalization \
  --lib finalizer_job::tests::successor
```

The [paired native diagnostics](src/sqlite/finalization_trace_tests.rs) exercise closures,
weak cycles, registry holdings, Promise captures, suspended functions and generators,
adapted iterators, queued async-generator returns, RegExp properties, Proxies, tagged
templates, sparse 100 MiB buffers, rollback and reopen.
They also cover completed derived classes, suspensions during heritage evaluation or
member installation and private methods retained after a class definition throws.
For captured function-body and block declarations the trace checks the exact binding
names and mutability against the creation path in verified Code.
Run them with `cargo test -p pigiron --features native-sqlite,gc-queries --lib finalization_trace_tests`.
The [separate callback tests](src/vm/finalizer_job/tests.rs) run guest functions
in disposable memory and SQLite writers.
They compare unregister during callbacks and FIFO reactions, a guest throw,
out-of-fuel rollback and exact replay.
The [SQLite tests](src/vm/finalizer_job/tests/unregister/sqlite.rs) also exit
a process before publication and replay from the unchanged active registration image.
Run these with `cargo test -p pigiron --features native-sqlite,gc-queries --lib finalizer_job`.
The profile 68 diagnostic walks the logical inventory and retains relationship summaries in memory.
It does not establish completeness for arbitrary heaps, meter all scratch operations,
or authorize clearing and delivery.
The [reachability contract](spec/nodes/finalization-native-reachability.md) defines
the remaining production checks.

`SqliteStore::read_committed_point` reads one logical key from an exact committed head
under a caller-supplied logical operation and byte budget.
It follows the same packed Set routing and checkpoint proof checks as a foreground read.
For selected checkpoint formats, `sqlite::projection::verify_point` can also
check individual references from roots, own properties and suspended async frame slots.
It reports outstanding checks, including slot membership and guest Symbol provenance.
The [native contract](spec/registries/native-reclamation-checks.md) specifies charges
and the distinction between reaching the budget and finding no record.

`SqliteStore::inventory_read_point` inspects an exact point in a committed plain format 16
checkpoint under caller-supplied operation and byte limits.
It distinguishes an absent key from an empty value and defers a payload that exceeds the
remaining byte allowance.
The [inventory contract](spec/registries/native-reclamation-checks.md) describes the
supported SQLite layouts and separate query-work counters.

On a profile 61 consumer checkpoint, `SqliteStore::logical_inventory_next` walks
all logical records under per-call operation and byte limits.
The [native reclamation registry](spec/registries/native-reclamation-profile-61.md)
describes how to resume that walk from a bookmark and which reachability and
publication checks still precede collection.

The [SQLite mark workspace](spec/registries/native-strong-mark-workspace.md) resumes strong
marking from a private scratch file.
The embedding supplies the root and edge projection for one immutable snapshot.
A transition commits its cursor, discovered mark, and pending work together.
The [native restart test](tests/strong_mark_sqlite.rs) follows guest-created object links,
interrupts a scratch transaction, and resumes in a fresh process.
This API establishes positive reachability within the supplied projection.
Production collection still requires a complete verified projection and safe publication
of removals under the [reclamation contract](spec/nodes/heap-reclamation.md).

## Cold browser wake

After building the same native and Wasm browser binaries, run
`node rust/pigiron/browser/test-cold-wake.mjs` from the repository root.
The runner seeds 1,024 and 1,000,000 unreachable ordinary object records using strict
IndexedDB transactions of at most 2,048 heap records plus their size entries.
Each fresh headless Chrome process opens the same persisted profile, resumes the pending await,
and publishes the delta.
The trace starts before opening IndexedDB and runs through output retrieval and a drain of
the adapter's request promises and transactions.

Chrome 158.0.8127.37 issued the same ordered 402 Wasm store requests and 1,378 IndexedDB
object-store calls at both sizes.
The publication contained 113 point puts and 17 deletes.
The request and response frames carried 120,990 and 39,222 bytes respectively, and the
adapter copied 29,548 payload bytes into its publication capture.
Neither wake touched or returned an unrelated heap key or value.
Both runs matched the native output batches, 31 credits for the earlier delivery, 377 for
settlement, and frontier 4.
The trace covers application-visible IndexedDB operations, record envelopes and Wasm frames.
Browser engine page visits and OS or power-loss durability require separate measurement.

Separate Chrome processes ran the controls on the committed stores.
Range enumeration fetched all 1,024 or 1,000,000 records in 1 or 489 bounded requests.
A monolithic record returned the same payload volume in one request, and an exact-key
loop returned it in 1,024 or 1,000,000 requests respectively.
Each control examined every unrelated record and tripped the wake guard.

## Reproduce the async-generator native witnesses

Run the profile 41 pilot from the repository root with Python 3.11+, Node.js,
the pinned Rust toolchain, the installed graph tools below, and the pinned
[Test262 corpus](spec/sources.json).
Populate Cargo's offline cache first with `cargo fetch --locked` if needed.
Choose a new output directory outside the checkout.

```sh
python3 rust/pigiron/targets/native/qualify.py --corpus "$corpus" --out "$report_dir"
```

The [recipe](targets/native/async-generators.json) maps each graph requirement
to existing native checks and names its outstanding coverage.
It builds the native host target with the SQLite and CLI features, runs each
listed Cargo witness by exact name, and checks the actual generated v17 leaf
with the pinned graph tool.
The `pigiron-browser` binary contributes native SQLite checkpoint tests.
Those tests run directly as a native executable.

The two official Test262 shards are checked against exact verdict digests
derived from the [reviewed profile 41 observations](spec/registries/async-generators-test262.md).
The report retains original harness errors and unimplemented cases alongside
parse-negative passes.
`recorded` means the expected official observations reproduced.
The bounded pilot exits zero when its witnesses and observations complete.
Each requirement still reports partial coverage, and the report carries no
release approval or generated lock for async-generators.

The output contains the input inventories and hashes, exact commands, Cargo
features and executable hashes, leaf status and check result, native witness
outcomes, and separate Test262 reports.
It fingerprints the in-use PigIron sources and graph files, Cargo manifest
and lock, and recipe, so unrelated working-tree changes are permitted.
Use the same command in a frozen candidate checkout to reproduce its evidence.
Keep the output directory's reports and logs for review.

## Inspect the graph

The graph uses the modular workflow at the revision in [sources.json](spec/sources.json).
From the repository root, install that revision once into the ignored tooling directory on
a fresh checkout. The TypeScript target reads the existing contract declarations.
It resolves TypeScript from the repository's installed dependencies.

```sh
git clone --no-checkout https://github.com/kumavis/ocapn-spec-graph.git rust/pigiron/.specgraph
git -C rust/pigiron/.specgraph checkout --detach d7a1a7842c3399a7fb6becdf87901823d17ba258
git -C rust/pigiron/.specgraph rev-parse HEAD > rust/pigiron/.specgraph/workflow/VERSION
```

The checksum-verified workflow and TypeScript target bundles for the same revision also work.
Inspect status, requirement impact and open holes with the following commands.

```sh
tool=rust/pigiron/.specgraph/workflow/tools/specgraph.ts
node "$tool" --root rust/pigiron status
node "$tool" --root rust/pigiron impact HEAP-INTRINSICS-1
node "$tool" --root rust/pigiron holes --all
node "$tool" --root rust/pigiron check
```

The [Rust target](targets/rust/README.md) builds generated leaf crates under `gen/<unit>/`
and reconciles their cited tests with Cargo's compiled inventory.
The existing TypeScript contract views describe the remaining release requirements.
Use the generic role brief and the Rust addendum during each role's work.
Run the implementation build with `check <unit> --no-tests`.
During a change, use the workflow's drift, red-first, selective-lock and dependant-recheck
gates as applicable.
See the [migration guide](https://kumavis.github.io/ocapn-spec-graph/workflow/UPGRADING.md).

```sh
node "$tool" --root rust/pigiron trace BALANCE-DEBIT-1
node "$tool" --root rust/pigiron check fuel-balance
node "$tool" --root rust/pigiron mutate fuel-balance
```
