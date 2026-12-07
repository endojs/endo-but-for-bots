# Persistent IronHorse

This branch implements the [December 6 handoff][plan] starting at upstream `llm` revision
`372e6adc087e4ca66700caa6380001a5b6cffc73`.
The comparison, test drivers and original requirements are preserved on `bots/codex/pigiron`
at `43958514e62f8bb16cd5cbc5ce27d8340d445b54`.
At that upstream revision, IronHorse already supported native heap checkpoints, lazy resume
and incremental SQLite WAL commits for dirty slot pages and chunk extents.
See the [upstream store implementation][upstream-store] and [native lifecycle tests][upstream-lifecycle].
This branch extends those capabilities with grouped delivery publication, selective access
to entries inside persisted Maps and Arrays, and measured restart and collection behavior.
Use the [specification](spec/nodes/native-uint8array-harden.md) for the pilot contract.

[upstream-store]: https://github.com/endojs/endo-but-for-bots/blob/372e6adc087e4ca66700caa6380001a5b6cffc73/rust/endo/ironhorse-store-sqlite/src/lib.rs
[upstream-lifecycle]: https://github.com/endojs/endo-but-for-bots/blob/372e6adc087e4ca66700caa6380001a5b6cffc73/rust/endo/ironhorse-store-sqlite/tests/engine_lifecycle.rs
[plan]: https://github.com/endojs/endo-but-for-bots/blob/43958514e62f8bb16cd5cbc5ce27d8340d445b54/rust/engine-trials/ROADMAP.md

## Sparse Array checkpoint branch

This branch holds the M4 native Array trial separately from the core M3 delivery work.
SQLite stores the new layout under the existing `IH-M4AP-3/` signature.
The native fixture compared a selected ordinary Array edit with full canonical export
at 1,024 and 40,256 Map entries.
Both edits wrote one item and zero full Array frames.
Two subsequent repairs avoid visiting 2 or 64 unrelated Arguments objects and let
guest object spread followed by an Array edit publish and reopen.
The full snapshot audit still checks all retained Array values.
The incremental audit checks locally changed values and preserves the refusal for a
retained execution-only callable.

The trial still loads metadata proportional to the number of reference target pages at
wake, and mutation can load the entire selected Array.
The million-entry direct-fill Map has a small Array inventory.
It provides a separate control from the 40,256-entry Array-filled test.
See the [scale measurements and remaining work](targets/native/evidence/m4/array-owner-proof.md).

## Progress

| Step | State | Exit condition |
| --- | --- | --- |
| M0 | The [locked native language sweep](targets/native/evidence/strict-u1-language/README.md) covered 38,181 strict paths with 33,455 passes, 305 failures, 4,362 skips and 59 missing strict results. The separate [unlocked baseline](targets/native/evidence/README.md#native-whole-tree-test262-ratchet) covers 51,976 files. Of 302 strict weak built-in subjects, the mapped combined route admitted 85 and passed 63. The rooted route admitted 24 and passed 18. [Execution and exception ledger](targets/native/evidence/strict-weak-mapped-execution/README.md). A [disposable compiler-free grammar trial](targets/native/evidence/strict-weak-mapped-boolean-type/README.md) admitted 108 further subjects and passed 53. | Qualify the broad strict profile, its supported test host and idle-machine performance limits. |
| M1 | Operational for the pilot | [Trace](targets/native/evidence/impact-integrity.json) connects owned paths, requirements and tests. The gate rejects stale, empty and misidentified runs. Independent qualification is open. |
| M2 | [Experimental U1 pilot passes](targets/native/evidence/native-hardening.md) | Both 100 MiB shapes publish and reopen. M3 adds consumer rollback. The [allocation study](targets/native/evidence/hardening-allocations/README.md) found a 24,287-byte temporary peak for the fixed ordinary graph in both resident and freshly restored execution through 100 MiB. Independent qualification and release-profile accounting remain open. |
| M3 | The native delivery gate verified 163 checks at `444842aab`, including [public child recovery and ordered output](targets/native/evidence/m7/authorized-consumer.md) and [registered weak keys after rollback and restart](targets/native/evidence/strict-weak-builtins/README.md#registered-symbol-completion-and-paired-sqlite-history). | The tested consumer preserves a staged prefix, publishes heap and outbox together, and detects a deliberately split commit. Independent qualification of one meter and physical bounds for restore, relink and interruption remain open. |
| M4 | The native Map gate verified 204 checks at `444842aab`. Each [million-entry cold lookup](targets/native/evidence/m5/indexed-closure.md#sparse-publication-result) fetched one selected Map row, zero unrelated filler bodies and zero full canonical slot pages through close. The [pager study](targets/native/evidence/m5/indexed-closure-pager/README.md) measured eight cache misses during the lookup and 83 from open through close on the first wake. | Remove the [full Array section](targets/native/evidence/m4/array-owner-proof.md) from cold attachment and full successor reconstruction from small edits. Qualify the remaining key types, wake budgets and device I/O. |
| M5 | [Both awaits](targets/native/evidence/m5/combined-restart.md) survive restart, and [grouped crash and fuel tests](targets/native/evidence/m5/grouped-restart.md) pass. Fresh processes [invoke a retained child closure](targets/native/evidence/m5/indexed-closure.md) from one selected row at 1,024 and one million distinct values. | Resolve unnecessary cold heap and code reads. Qualify tracing after dropping the Map edge, the independent fuel schedule, additional Promise and Proxy cases, and the integrated recovery and compatibility matrix. |
| M6 | MemoryStore and SQLite agree on [million-entry live collection](targets/native/evidence/m6/large-collection/README.md), [slot reuse after four million slots die](targets/native/evidence/m6/allocator-publication/README.md), and separate finalization. Certified SQLite histories read only touched allocator segments on small subsequent edits. | The [collection memory study](targets/native/evidence/m6/full-collection-scratch/README.md) measured 24,791,880 bytes of overlapping mark allocations at one million entries. The [public maintenance allocation study](targets/native/evidence/m6/public-maintenance-allocations/README.md) measured 140,770,148 to 159,311,073 peak newly allocated Rust bytes for SQLite collection in two million-entry histories. Reduce the sparse property-cache cost on notification, account for SQLite-native memory, measure device work, and qualify additional record types. |
| M7 | The [public Endo adapter](targets/native/evidence/m7/authorized-consumer-scale.md) preserves an object-keyed lookup through fulfillment and rejection at 1,024 and one million live values. The [writer-exit test](targets/native/evidence/m7/populated-writer.md) recovers either complete commit outcome at both sizes, including the rejected await. [Physical pruning](targets/native/evidence/m7/authorized-consumer-pruning.md) preserves fulfillment, rejection and a terminal explicit throw at both sizes. | The [native pager measurement](targets/native/evidence/m7/public-adapter-pager/README.md) recorded nine guest misses and 89 or 91 misses through close in the million-entry histories. Measure device I/O. Select and qualify a release profile before the browser-worker restart. |

The graph starts with a single behavior and its restart dependency.
Keep the existing compiler, interpreter, collector and store implementations wherever they
meet reviewed requirements.
Add a contract, vectors, an ownership mapping and failed or missing evidence before changing
another behavior.
Version incompatible changes and retain the corresponding legacy behavior.
Escalate a forced migration or a change that requires replacing an engine subsystem.

The [pinned selections](targets/native/evidence/branch-selectors.md#pinned-selections)
record the current build flags, delivery catalogs and store modes in one place.
The same inventory traces them to their introducing commits and lists the code and fixtures
to update together when promoting a default.
The release target is one qualified profile for new persistent vats.
Before retiring a trial, identify the histories that need to reopen and the executable or
migration that can read them.

## Next change

The native language evidence includes [300 computed-key files](targets/native/evidence/strict-computed-keys/README.md),
[302 weak built-in files](targets/native/evidence/strict-weak-builtins/README.md), and
[individual verdicts for 317 historical differences](targets/native/evidence/strict-historical-gaps/README.md).
The [mapped compilation study](targets/native/evidence/strict-weak-mapped-sites/README.md)
found that 87 of the 217 combined refusals first encountered a literal `false`.
Another 28 first encountered `typeof`.
The [disposable combined grammar](targets/native/evidence/strict-weak-mapped-boolean-type/README.md)
admitted 108 additional subjects and passed 53 of them.
Its [retained closure](targets/native/evidence/strict-weak-mapped-boolean-type/durable/README.md)
also preserved its effects and receipts across SQLite restart and an exact-fuel retry.
The [catalog V2 rule](spec/registries/native-registered-weak-constructor.md#qualification)
preserves a catchable TypeError for registered weak keys. V1 retains its prior behavior.
The [broader weak-symbol vectors](spec/registries/native-registered-weak-constructor.md#unregistered-symbols-in-the-broader-strict-profile)
cover guest identity, reachability, rollback and explicit finalizer notification for local symbols.

On the [Array-filled fixture](targets/native/evidence/m4/array-construction-scale.md),
the 40,256-entry cold attachment transfers 1,026,664 canonical Array bytes.
Publication reads zero predecessor Array bytes but still encodes the full successor.
The next 64-entry batch exceeded the bootstrap limit.
The [native M4AP trial](targets/native/evidence/m4/array-owner-proof.md#native-m4ap-checkpoint-seam)
publishes keyed Array membership and capacity charge with the heap and recovers guest edits.
The [lazy owner lookup](targets/native/evidence/m4/array-owner-proof.md#physical-owner-registration-removed)
read 3,387 slot records and zero Array owner headers at both sizes.
Attachment still reads the full Array section and computes its aggregate in memory.
[Batching exact Array owner reads](targets/native/evidence/m4/array-owner-restore.md)
reduced 1,300 slot queries to 1,047 for 257 unrelated owners, with the same 26,000
slot-body bytes. The [storage prototype](targets/native/evidence/m4/array-owner-proof.md) investigates how to skip untouched owners.

The native consumer demonstrates the handoff's M3 transaction outcome on the tested profile.
It publishes only on request after quiescence, preserves A when B runs out of
fuel, and recovers the input frontier and ordered output together after a crash.
The [split publication control](targets/native/evidence/m3/README.md#split-publication-crash-control)
shows that the reader detects a missing outbox even when the guest heap and cursor
already reflect both inputs.

The [prototype-depth probe](targets/native/evidence/m3/iterator-depth/README.md) found
that looking up an iterator's inherited `next` method visited 514 owners and read 1,546
slots with 512 extra prototypes. The conversion used the same 8,070,680 raw fuel as the
shallow case and made no meter check during the lookup.
The [D2 catalog](targets/native/evidence/m3/README.md#ordinary-iterator-method-lookup)
now charges before each ordinary owner and named slot read at both constructor lookup sites.
Intrinsic installation during iterator readiness still runs without a work charge.
In the [native installer probe](targets/native/evidence/m3/iterator-pending-install/README.md),
a delivery introducing 128 fresh names advanced the installation floor by 128 with zero
fuel or interruption checks inside the installer.
On a restored duplicate-name table the [revised installer](targets/native/evidence/m3/installer-work/README.md)
removed all 65,539 copied name bytes in the long-name fixture.
Both versions examined 822 roster entries on a locked delivery with ordinary pending names.
The [boot and resume probe](targets/native/evidence/m3/installer-semantics/eager/README.md)
found the relevant vocabulary already installed on both sides of a real checkpoint.
On the [qualified standalone path](targets/native/evidence/m3/ready-qualification/README.md),
the two iterator-using conversions removed 822 roster visits and 140 global-name queries
from each nonempty delivery. Cold attachment and private replay each derive the proof once
with 1,024 name queries and 70 binding-history probes.
A standalone attachment with an emitter also carried an empty evaluator table.
The [evaluator restore trial](targets/native/evidence/m3/evaluator-restore/README.md)
eliminated one temporary shared-machine construction per such restore.
Nonempty evaluator tables still reconstruct and validate their recipes.
The remaining work includes pricing and interrupting the ordered fallback, and bounding
restore work when a single delivery follows a cold attachment.
The [computed-key baseline](targets/native/evidence/m3/computed-key-install/README.md)
also found 822 surface visits and 140 global visits during an ordinary computed property
read after one new JSON name. A static read at the same point made zero such visits.
On an unlocked machine, skipping the installer changed the emitted byte from 31 to 7.
At `56b88a88c` the [paired computed-key trial](targets/native/evidence/m3/computed-key-install/paired.md)
removed all 962 of those visits during execution and private replay on a prepared locked
machine. The unlocked guest and accepted historical layouts still ran the necessary installer.
A [native release loop](targets/native/evidence/m3/computed-key-install/native.md) that
introduced a fresh JSON name before each of 256 reads fell from 8.34 ms to 0.45 ms
on the measured machine. Guest fuel and dispatch count agreed.
See the [readiness requirements](spec/registries/native-iterator-ready-surface.md).

### M3 measurements

The [S1 trial](spec/registries/native-sort-s1.md) prices the
[previously uncharged growth](targets/native/evidence/m3/sort/README.md)
in native sort work under a separate catalog.
All eleven altered implementations failed the corresponding checks.
The original catalog retains its old prices.
The [Array update](targets/native/evidence/m3/README.md#array-item-attributes-and-conversion)
corrects ordinary assignment, push and conversion from sparse Arrays.
Memory and SQLite reproduce the same descriptor observations and per-catalog receipts
after publication and reopen.
The [TypedArray sort measurements](targets/native/evidence/m3/typed-sort/README.md)
reproduce every comparison and shift during private replay.
At length 16, ascending and descending inputs incurred equal fuel despite taking
15 and 120 comparisons respectively.
The recovery checks reconcile logical reserve and spend, including failed replays.
[Delivery admission during private replay](targets/native/evidence/m3/README.md#delivery-admission-during-private-replay)
now checks one host function on the receipt fixture even with 512 unrelated guest closures.
The [eager restore measurements](targets/native/evidence/m3/README.md#restore-and-relink-work)
attribute 110,175 additional logical image bytes to the 512-closure seed.
[Known-name relinking](targets/native/evidence/m3/README.md#relinking-known-names)
now makes four name lookups for the four-name control, even with 512 unrelated names.
[Ordinary resume and reset](targets/native/evidence/m3/README.md#one-frame-read-on-ordinary-resume-and-reset)
now each read the framed side tables once. Both stores saved 48,864 logical bytes
in the 512-closure fixture with identical reserve and refusal boundaries.
The [function validation comparison](targets/native/evidence/m3/README.md#validation-of-repeated-function-bodies)
reduced each pass from 3,072 instruction visits to six for 512 closures sharing one body.
With 512 distinct bodies, both versions made 3,072 visits and the new pass kept 511
temporary tree entries in addition to its first inline key.
Compare selective reconstruction against the eager reader separately and measure physical
store reads.
In the [native relink comparison](targets/native/evidence/m3/positional-relink/README.md),
adding one 13-byte spelling to 4,568 positional names reduced copied spelling bytes from
3,375,957 to 39 on memory and reopened SQLite.
Nineteen histories retained their receipts and output, including rollback and private replay.
Growing the lookup table still rehashes historical names.
Cold restore and dirty name-section publication remain separate costs under the
[extension requirements](spec/registries/native-recovery-relink-work.md#extending-a-positional-table).
An [already-cancelled input](targets/native/evidence/m3/prelink-cancellation/README.md)
still grew a name table from 896 to 897 before the first guest dispatch.
Moving the signal check ahead of VM admission changed which failure the caller received
and whether an earlier private delivery survived.
The [Promise reaction price check](targets/native/evidence/m3/README.md#independent-promise-reaction-prices)
reproduces independently calculated absolute fuel through a script throw, one
job and its settlement, including one-short rollback and replay on both stores.
[Nested jobs and a later resolution of a published await](targets/native/evidence/m3/README.md#nested-reaction-and-resumed-await)
now match independent raw receipts and refusal points on both stores.
The [T1 trial](targets/native/evidence/m3/typed-sort/t1.md) now bounds the
default TypedArray sort loop with pre-work fuel and interruption checks.
At 1,025 descending Uint32 values, a fully funded native sort used 263,183 whole
units. With a budget of 500, the same input stopped at 501 attempted units.
The 48 focused strict Test262 cases have identical outcomes in T1 and ordinary M3.
The [combined catalog](targets/native/evidence/m3/README.md#combined-discovery-and-sort)
reproduces the independently priced delivery on memory and SQLite, including private replay.
Its checks cover two sorts, sparse source discovery, simultaneous scratch reservations
during nested coercion and cancellation while moving captured values.
The [sparse Array measurements](targets/native/evidence/m3/README.md#sparse-array-conversion-work)
isolate two uncharged walks that each visit every unrelated property on a
two-element source, plus an independently measured iterator lookup.
The [index-name fix](targets/native/evidence/m3/README.md#bound-the-work-for-each-property-name)
now rejects overlength spellings before hashing or UTF-8 validation.
The [combined source requirements](spec/registries/native-combined-source-work.md)
cover the remaining walks, cold iterator lookup, pending intrinsic installation
and sparse scratch.
The [revised pending-name lookup](targets/native/evidence/m3/README.md#bounded-queries-for-pending-names)
removed 2,304 dependency visits for 128 new JSON names in the ordinary layout.
It now queries 18 fixed dependency names and 140 fixed global names on both stores.
Intrinsic selection now uses a fixed number of metadata lookups, independent of unrelated
guest closures.
The combined catalog prices authoritative prototype and property walks during selection
and capture. D2 extends this to ordinary iterator method lookup.
Qualification still needs the remaining readiness, installation and delegated lookup costs.
The recovery experiment and the independent accounting checks have separate exit conditions.

### M4 measurements

The M4P1 consumer uses an exclusive SQLite connection and indexed restore on open,
abort and private prefix reconstruction.
The two-scale Number test covers lookup through publication and close.
The original fixed startup limits and the complete physical work budget remain open.
The [primitive edit profile](spec/registries/native-map-point-publication.md) now covers
publication, rollback and reattachment on the memory and SQLite backends.
The [recovery controls](targets/native/evidence/m3/README.md#reconstruction-follow-up)
cover replay failure and A's suspended continuation.
The [live cursor packet](spec/registries/native-map-cursor-publication.md) and
[seven guest controls](targets/native/fixtures/native-map-cursor/README.md)
now pass on both stores.
The committed 512-row gap took one indexed read at both fixture sizes.
The [reference profile](spec/registries/native-map-reference-publication.md) also passed
on both stores.
With a million distinct object keys and values, each measured hit selected one Map
row and decoded only the requested value and marker.
The [paired release traces](targets/native/evidence/m4/README.md#logical-wake-attribution)
locate all 1,041 idle slot reads in attachment, including 697 native-name owner checks.
Even a miss visited 5,292 chunk blocks during delivery.
The [SQLite pager measurements](targets/native/evidence/m4/README.md#sqlite-pager-and-file-requests)
counted 59 and 70 misses from opening through closing the writer for a first-key lookup
at 1,024 and 1,000,000 entries. Only five and eight of those misses occurred in delivery.
The [startup investigation](spec/registries/native-wake-startup.md) still needs
independent variation of ordinary heap history, allocator and device measurements.
The [native chunk-history probe](targets/native/evidence/m4/chunk-history/README.md)
isolated a first-use cost independent of Map size. An eight-byte append after a cold
restore of 128 MiB of densely spaced chunk headers requested 2,049 extents, including
a second read of the tail. The same append on the equal-size sparse layout requested
three extents. A warm second append requested none in either layout.
A [generation-bound empty free-list summary](targets/native/evidence/m4/chunk-summary/README.md)
now lets an indexed session skip discovery when its committed allocator knows it has no
reusable spans. On a cold SQLite delivery with 64 historical string extents, a matching
summary reduced logical chunk reads from 68 to four at the same guest receipt.
In the [128 MiB arena comparison](targets/native/evidence/m4/chunk-history/aligned-append/README.md),
a certified aligned append read zero backing extents, and clean dirty export visited zero.
With a single reusable span in a dense 128 MiB history, preflight still
[reads all 2,048 extents](targets/native/evidence/m4/chunk-free-spans/README.md).
The [next storage trial](spec/registries/native-chunk-free-spans.md) must find the same
span as the resident allocator and bound work even for a miss.
On the [bundled SQLite prototype](targets/native/evidence/m4/chunk-free-spans/prototype/README.md),
a prefix directory used 239 VM instructions for a constrained hit over 8,192 competing
size groups. The per-size SQL table took 24,605 for that case and was cheaper on simpler
lookups and split updates. Qualifying either representation requires atomic maintenance
with the chunk rows and the same view of free space throughout a staged delivery.
On the [dense SQLite baseline](targets/native/evidence/m4/chunk-residency/README.md),
128 MiB of prior history occupied 128.92 MiB in the cold process allocator.
A 12-byte append doubled the backing vector's capacity.
The [sparse arena](targets/native/evidence/m4/chunk-sparse/README.md) at `29a8e179f`
retained 65,536 usable chunk bytes on cold attachment and 196,608 after that append
at all three history sizes, from 1 to 128 MiB.
The [published short-view check](targets/native/evidence/m4/chunk-sparse/publication.md)
hardens an eight-byte view, writes through its aliases, replays after a refusal and
reopens on memory and SQLite at 1 and 100 MiB.
SQLite fetched zero intervening buffer rows at either size.
At 100 MiB the dense baseline exceeded the publication write-set limit.
The [sparse storage criteria](spec/registries/native-sparse-chunk-storage.md) also
cover full-range operations, compaction, faults and real device I/O.
IronHorse preserves guest object identity across restart and traces references from the
durable guest roots. For example, if two retained Maps refer to the same object before
publication, both must resolve to that same object after reopen.
The embedding consumer owns external names for those objects and recovery of application
requests after a crash.
The messaging protocol defines how peers exchange references and acknowledge delivery.
On reopen, IronHorse exposes the locally committed input frontier, ordered output and
any opaque transaction data the consumer supplied.
The [scope decision](spec/decisions/native-pin-recovery.md) supersedes the earlier handle trial.
The [guest-root identity check](targets/native/evidence/m4/README.md#guest-object-identity-after-cold-reopen)
passes at both fixture sizes, including one million entries.
The [M4T1 collection test](targets/native/evidence/m4/README.md#exact-collection-on-a-reopened-m4t1-map)
shows that the reopened collector visits the current row and preserves both live objects.
On the later M4R1 format, the [clean mark experiment](targets/native/evidence/m4/README.md#marking-the-mutable-map-after-publication)
verified the expected identities with and without the indexed Map root on both stores.
The [M6G1 publication trial](targets/native/evidence/m6/README.md) checks actual reuse
of the retired owner's slot after reopen and within a group whose commit reply was lost.
It checks weak transitions, later notification and the ordered output of callback jobs.
On a [quiescent shared-child checkpoint](spec/registries/native-combined-release-vector.md#catalog-scoped-shared-child-collection),
the caller can supply the catalog that authorized the child and publish exact collection.
The [native trial](targets/native/evidence/m7/shared-child-collection.md) checks a
child closure, saved await, aliased buffer and weak cleanup through publication and reopen.
The consumer schedules finalizer notification as a separate input.
At one million distinct Map values, collection read one million rows.
Each of the next two cold points read its one selected row at 107 logical bytes.
In that earlier implementation, one full slot page transferred 45 unrelated filler objects per point.
The [shared-child pruning comparison](targets/native/evidence/m7/shared-child-pruning.md)
starts with one million distinct object values, keeps the selected closure across a
Map clear and forks the resulting checkpoint.
The eager SQLite copy pruned one million obsolete rows in bounded transactions.
The deferred copy retained all one million.
Both published the same guest results and fuel through collection, resumption of the
await, an aliased-buffer write and a separate finalizer notification.
MemoryStore matched all six deliveries, reopening a VM session at each publication.
The first cold observation read one live Map row and one allocator segment, and issued
174,238 individual free-membership queries across 3,448 distinct slots in a debug build.
The [release-build measurement](targets/native/evidence/m7/allocator-membership-builds/README.md)
found 24 guest queries during that observation and 14,287 while attaching.
A bounded cache for allocator membership during attachment reduced the latter to 3,647.
At the cold point after notification the count fell from 14,445 to 3,676.
Both release comparisons matched at 1,024 and one million initial values.
The [sparse publication control](targets/native/evidence/m5/indexed-closure.md#sparse-publication-result)
later kept all filler bodies out of the two measured indexed closure wakes through close.
SQLite patched the touched slot in its existing canonical page inside the commit.
The first and second wakes transferred 3,424 and 3,427 individual slot records respectively,
independent of population.
Metadata for touched pages, chunk extents and physical SQLite I/O are separate costs.
On the [grouped recovery history](targets/native/evidence/m7/live-staged-recovery.md),
the Map keeps all one million entries through refusal, retry and publication of both inputs.
The later cold point reads one indexed row. Explicit collection reads all one million.
Forking a populated generation with two obsolete rows, pruning just one copy and continuing
through collection and notification produced the same receipts and ordered effects.
With the [public Endo adapter](targets/native/evidence/m7/authorized-consumer.md), the
two-entry seed exercises the same private replay through the normal delivery API.
MemoryStore and SQLite agree on receipts, ordered output and subsequent guest observations
through input 5. Separate SQLite writers exited immediately before and after commit.
Fresh processes recovered frontiers 0 and 2 respectively, and matched the funded
continuation after replaying or skipping the group.
In the [populated rejection test](targets/native/evidence/m7/populated-writer.md), a fresh
process opening the million-entry store after a precommit writer exit sees frontier 15,626.
It replays the three inputs with a fresh publication attempt ID.
After a postcommit exit it sees frontier 15,629 and the original batch.
Both histories reach frontier 15,633 and the cold point reads one selected Map row.
The [populated adapter history](targets/native/evidence/m7/authorized-consumer-scale.md)
continues through input 15,632 with one million distinct values and the selected object key.
Before sparse slot publication, the cold probe read one Map row, 3,437 slot records, one slot page and four chunk extents
at both sizes. The [separate SQLite open test](targets/native/evidence/m7/sqlite-cold-open.md) observed
45 statements and 2,839 SQLite progress callbacks on both prepared M6A1 populations.
The rejection history stages a heap write followed by an uncaught guest TypeError.
Running one credit short while rejecting the await recovers the two preceding staged inputs.
At both populations, the exact-budget retry preserves three FIFO jobs, the stored value
of 73 and the rejected continuation's result of 22.
At one million entries the cold probe fetches one selected Map row and the history reaches
input 15,633.
The [terminal throw trial](spec/registries/native-explicit-root-throw.md) also covers
an explicit `throw 93` on the small history using a separate trusted root artifact profile.
In the [two-executable SQLite test](targets/native/evidence/m7/explicit-root-reader/README.md),
each reader advances its own history and refuses the other one without changing its bytes.
The [public-adapter pruning comparison](targets/native/evidence/m7/authorized-consumer-pruning.md)
forks the same populated object-key history at both sizes.
Bounded maintenance removes two retired rows in one copy.
The million-entry copies match the first fuel refusal, exact retry and ordered results
through collection, notification and the final probe at input 15,633.
When the await rejects, separate pruned and deferred histories cover both a guest TypeError
and a trusted Script ending in an explicit throw.
At one million values all four histories reached input 15,634.
With sparse slot publication the final point read one Map row, 3,477 exact slot records,
four chunk extents and zero full slot pages in all four histories.
The [allocator publication repair](spec/registries/native-selective-free-inventory.md#publishing-promise-state-after-collection)
lets the checked writer service membership lookups while saving dirty Promise state.

M6P1 can reclaim retired SQLite Map rows in bounded transactions.
At the history quota, deferred and immediate pruning both refused the same insertion.
The [physical work measurements](targets/native/evidence/m6/README.md#physical-reclamation-on-sqlite)
cover small and large live tails.
The [combined native history](targets/native/evidence/m7/combined/README.md) now exercises
these boundaries alongside aliased views, a suspended await, closure state and loss of
a successful SQLite commit reply.
The earlier combined cold point fetched one selected row and a full slot page containing
68 unrelated object roots.
At `f4280e5e9` the same million-entry point fetched one selected Map row, 1,089 exact
slot records, 207 slot projections and zero full slot pages.
M6G1 collection refused the 4,097-entry and million-entry seeds under its geometry
limits. Both predecessors remained usable.
In a [disposable 4,097-row collection trial](targets/native/evidence/m6/row-limit/README.md),
raising only the row ceiling by one let the existing collector publish with default
consumer limits. It read 4,097 Map rows and 19,650 slot records and submitted 78,460
heap bytes for publication.
At `b1cf002be`, the [M6G2 catalog](targets/native/evidence/m6/large-collection/README.md)
collected and published the million-entry heap at 5,003,241 whole guest fuel units.
The 1,000,001st row refused collection without reading a Map body.
On M6G2, clearing the million-entry Map and collecting produced 4,000,024 free slot IDs.
Publication refused at the 4,096-ID limit before SQLite wrote the candidate.
The predecessor reopened and the next delivery committed.
The [A1 native histories](targets/native/evidence/m6/allocator-publication/README.md)
publish that class of allocator change and preserve exact slot reuse, including after
SQLite writer exit on either side of commit.
On the initial cleared-Map workload, the next cold point read one Map row and 977
allocator segments. Those segments alone transferred 16,000,060 bytes.
The [selective allocator trial](targets/native/evidence/m6/selective-allocator/README.md)
replays the same point on two copies of a committed heap. The qualified reader uses
zero ordered segments. A second fixture crosses an allocator segment boundary and
reuses the same five slots as the reference. A failed successor repeats just those
two segment reads during private replay.
Each fresh release process still issues 5,067 allocator membership queries.
Measure and reduce fixed restore work and quantify pager and device I/O.
The original wake limits remain open.
Keep earlier readers available.
Track the upstream global Proxy setter failure separately in the
[language baseline](targets/native/evidence/README.md#review-of-lost-passes).

## First checks

From the repository root, use Node 22.18 or later, Python 3.11 or later and the pinned Rust
toolchains.
The smoke cases also use the pinned XS submodule.
The native Map gate executes twelve historical controls against schema 38 and tests the
current reader separately with two archived SQLite files.
The graph audit needs the schema 38 commit in the local Git object store.
For a shallow checkout, fetch `c3475cbfc9c656295c4b435eaec533dd2cc6f82f` from
the branch remote before running the commands below.

```sh
git submodule update --init c/moddable
rust/engine/spec/specgraph setup
rust/engine/spec/specgraph status
gate=rust/engine/targets/native/workflow.py
python3 "$gate" audit
python3 "$gate" impact IH-U8H-WORK-1
python3 "$gate" impact rust/engine/ironhorse-vm/src/interp/property/integrity.rs
python3 -m unittest discover -s rust/engine/targets/native -p 'test_*.py'
out=$(mktemp -d)
python3 "$gate" run "$out/observation"
python3 "$gate" verify "$out/observation"
python3 "$gate" run "$out/pilot" --pilot
python3 "$gate" verify "$out/pilot" --pilot
# Generate the four XS bundles using the commands in .github/workflows/ironhorse-spec.yml.
python3 "$gate" run "$out/delivery" --m3
python3 "$gate" verify "$out/delivery" --m3
python3 "$gate" run "$out/map" --m4
python3 "$gate" verify "$out/map" --m4
```

The upstream graph reports generation status.
Its missing units are expected for retained behavior.
Only the [native evidence process](spec/decisions/retained-code-qualification.md) can
establish integration coverage for the declared build and store.
An inherited smoke pass leaves the independent work and restart obligations open.
