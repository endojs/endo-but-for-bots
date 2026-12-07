# IronHorse branch selector inventory

This audit compares `codex/ironhorse-persistent-vm` through `09611392d` with its fork,
`372e6adc087e4ca66700caa6380001a5b6cffc73` (`bots/llm`).
It follows manifest and build changes, runtime entry points, store constructors and their callers,
and the probe and CI configurations.
The earlier engine enablement, Endor's XS-first CLI, daemon heap selection, software math and
store-integrity features, and Thixotrope worker configuration were already present at the fork.
The branch adds no installed-daemon or worker CLI option or runtime environment selector.
The features below are selectable by an embedding build or a caller of the indicated Rust API.
[Branch ownership baseline](../ownership.json) · [Endo manifest](../../../../endo/Cargo.toml) ·
[Endor command dispatch](../../../../endo/src/bin/endor.rs)

The December 6 handoff at `43958514e62f` calls for an opt-in strict persistent profile
that preserves existing callers, historical charge schedules and supported store readers.
M7 calls for one named profile to pass combined workloads and compatibility gates before
independent browser restart.
Those requirements justify preserving the incumbent paths during qualification.
They leave the disposition of each experimental constructor to a later decision about its
consumers and stored histories.
[Target roadmap and pinned handoff](../../../ROADMAP.md) ·
[Handoff decisions and limits](https://github.com/endojs/endo-but-for-bots/blob/43958514e62f8bb16cd5cbc5ce27d8340d445b54/rust/engine-trials/ROADMAP.md#decisions-and-limits)

## Recommended release path

Choose one metering schedule for newly created persistent vats after qualification.
The combined catalog is the candidate that already runs the two sorts and Array discovery
in one delivery and reproduces its price on replay.
Keep isolated prices as regression fixtures. A public constructor for each price experiment
has little value once downstream callers and retained histories have been accounted for.
On the sparse mixed fixture, ordinary delivery consumed 444 whole fuel units and the combined
catalog consumed 516 for the same 18-byte output.
A caller with 444 units would see a successful delivery under the former and rollback under
the latter.
The current source-derived catalog identity means even keeping those constructors in a
new build cannot by itself reopen stores from an earlier build.
For any history that must survive, preserve its compatible executable or qualify a migration.
[Mixed delivery and replay](m3/README.md#combined-discovery-and-sort)

The indexed Map trials and literal loader cover narrower inputs than the existing engine.
Reference Maps still exclude collection.
The portable trials cover literals, straight-line numeric functions and a rooted family of
strict Scripts with metered calls and forward branches.
Both need broader behavior before they can serve as general defaults.
Keep transaction fault hooks in test builds.

## Pinned selections

This is the promotion checklist for the audited revision, `09611392d`.
The [delivery admission change](m3/README.md#delivery-admission-during-private-replay)
at `f5016cfbf` and [name relinking change](m3/README.md#relinking-known-names) at
`41ca1162a` apply across delivery catalogs.
Both enter the existing VM source fingerprint and add no selector.
The test observer changes at `3c6a8d9c3` also enter that fingerprint.
At `f412319b6` ordinary delivery automatically reuses the encoded frame length from
its [freshly restored session](m3/README.md#one-frame-read-on-ordinary-resume-and-reset).
Its adapter edit enters the same fingerprint. The existing eager restore entry points
remain available. The new snapshot API returns the length with the same restored session.
At `94cdfd366`, `IH_M3_SPLIT_PUBLICATION_DB` identifies a child process's disposable
database for the [split publication check](m3/README.md#split-publication-crash-control).
The [retained function body change](m3/README.md#validation-of-repeated-function-bodies)
at `e06a06685` applies to both eager validation passes and enters the VM source fingerprint.
The [guest identity check](m4/README.md#guest-object-identity-after-cold-reopen) uses
the existing M4R1 profile at both scales. The M4H1 external handle proposal was retired
before it introduced a selector.
The defaults refer to the indicated entry point.
Update the selected values, their code definitions and the corresponding receipts or format
fixtures together in the promotion commit. Add a row here when a new trial introduces a choice.

| Selection | Default at this revision | Explicit trial values | Where to update and verify |
| --- | --- | --- | --- |
| Native hardening and meter | `native-view-harden` off, `ironhorse-meter-10` | On selects `ironhorse-meter-U1` across the linked meter and VM | [VM features](../../../ironhorse-vm/Cargo.toml), [meter version](../../../ironhorse-meter/src/lib.rs), [append-only release ledger](../../../ironhorse-meter/src/releases.rs), [exact-cost corpus](../../../ironhorse-262/src/xst.rs), [100 MiB controls](../recipes/uint8array-harden.json) |
| Endo delivery adapter | `native-delivery` off in the default `ironhorse-engine` build | On also selects native U1 hardening | [Endo features](../../../../endo/Cargo.toml), [module export](../../../../endo/src/lib.rs), [delivery recipe](../recipes/native-delivery.json) |
| Standalone delivery pricing | `Program::compile` selects `IH-M3-1` | `IH-M3-S1`, `IH-M3-T1`, `IH-M3-S1-T1-D1`, `IH-M3-S1-T1-D2` | [Catalog and resume identity](../../../../endo/src/ironhorse_delivery.rs), [VM dispatch](../../../ironhorse-vm/src/interp/delivery.rs), [build fingerprint](../../../../endo/build.rs), [reference receipts](../fixtures/native-combined-discovery/receipts.json) |
| Persistent Map layout | Ordinary store open and ordinary Maps. Indexed publication requires explicit selection | Offline numeric trial or matching catalog/store pair. The `IH-M6G-1` and `IH-M6G-2` collection catalogs use the same physical formats with distinct profile digests. Both support the M6P1 SQLite format. The A1 allocator catalog uses its own matching store identity. | [Indexed profiles](#indexed-store-and-map-profiles), [store constructors](../../../../endo/ironhorse-store-sqlite/src/lib.rs), [million-entry and reopen controls](../recipes/native-map-controls.json) |
| Compiler-free artifact | Existing execution path. Loader invoked explicitly | `IHAOT001`, version 1. Profile 1 uses mapped context 1 or trusted context 2. Profile 2 uses trusted context 2. Profile 3 uses both contexts, profile 4 uses trusted context 2, and profile 5 uses both contexts. The profile-6 terminal-throw trial uses trusted context 2. | [Artifact definitions](../../../ironhorse-vm/src/aot.rs), [admission recipe](../recipes/native-aot-trial.json) |
| Endo and SQLite transaction fault injection | `publication-test-hooks` off | On in the designated fault tests | [Endo features](../../../../endo/Cargo.toml), [SQLite features](../../../../endo/ironhorse-store-sqlite/Cargo.toml), [native harness](../workflow.py) |

At `6c5fb8517`, `Program::authorized_child_allocator_collection` adds an opt-in catalog for
previously verified Scripts on the existing allocator store and `native-delivery` build.
Select it with `create_indexed` or `resume_indexed`.
Its history identity binds the root entries, mapped catalog and quotas alongside the meter
and store format. Existing source-based constructors still select their ordinary paths.
A prior source fingerprint requires its matching reader.
The [small consumer qualification](m7/authorized-consumer.md) covers this constructor on
MemoryStore and SQLite and the ordinary reader's refusal of a shared-child history.
At `76eba9f66`, the same API accepts a root authorized by the profile-6 verifier.
The artifact ID contributes to the Program digest and thus to the persisted profile digest
alongside limits and the build's source fingerprint.
Both trials use the `IH-M6A-1/authorized-child` catalog and M6A1 store.
The history digest distinguishes the exact artifacts and configuration.
The same-build check refused both cross-history opens before writes.
[Profile-6 consumer evidence](m7/authorized-consumer.md#explicit-terminal-root-throw)

At `4c7d807ef`, a verified leased allocator attachment shares up to 4,096 committed
slot-membership answers while restoring the machine.
The cache expires before guest execution. It applies automatically on the qualifying
attachment and uses the same stored representation and meter.
The release comparison covers [both Map populations](m7/allocator-membership-builds/README.md).
The [SQLite cold-open observer](m7/sqlite-cold-open.md) uses the SQLite wrapper's hooks
feature in the store crate's test dependencies.

When a price or format changes, assign the new release identity and retain the old ledger
entry. Record which saved histories use a compatible reader, which have a tested migration,
and which are disposable fixtures. Verify exact fuel, one-short rollback, reopen and private
replay against the selected release before marking the new defaults here.

## Build and delivery choices

| Selector and introduction | Default and scope at the audit tip |
| --- | --- |
| `native-view-harden` on the meter and VM, `d9c6162f3` | Off by default. The VM feature forwards to the meter, selecting the U1 release for the linked Cargo graph. Eligible attached fixed-length native Uint8Arrays with the standard prototype skip indexed enumeration in both hardening passes. Other receivers use general hardening. |
| Endo `native-delivery`, `92308283f` | Off by default. Enables the Rust delivery adapter, inherited `ironhorse-engine` and VM U1. It exposes an opt-in library API. Endor and the Thixotrope worker still use their existing paths. |
| Endo and SQLite `publication-test-hooks`, `d9136c6fe` | Off by default. Endo forwards the feature to SQLite and allows fault hooks from external tests. SQLite's own unit-test build can use its internal hooks. This is fault injection for transaction and reply-loss evidence. |

[Meter selection](../../../ironhorse-meter/src/lib.rs) ·
[VM features](../../../ironhorse-vm/Cargo.toml) ·
[Hardening eligibility and traversal](../../../ironhorse-vm/src/interp/property/integrity.rs) ·
[Endo module exports](../../../../endo/src/lib.rs) ·
[SQLite fault hooks](../../../../endo/ironhorse-store-sqlite/src/publication.rs)

**U1 disposition.**
The direct 100 MiB native cases succeed within the pilot limits and the stock path exhausts the
heap in those cases.
Small controls cover ordinary descriptors, graph traversal, indexed byte aliasing, replay and
cross-schedule refusals.
The SES worker uses another hardener, and its recorded parity evidence reaches 1 MiB.
Promote U1 only for its eligible native receiver class after the retained qualification review,
including independent work coverage.
Keep general hardening for other receivers.
A release selecting U1 needs compatible fresh histories or replay from a compatible checkpoint.
Keep the stock executable with stock histories.
The exact-cost XST corpus accepts the stock meter 10 pin and refuses it under U1.
The corpus test also refuses an invented U1 pin.
[U1 evidence and compatibility controls](native-hardening.md) ·
[Stock pin test](../../../ironhorse-262/src/xst.rs) ·
[Qualification rule](../../../spec/decisions/retained-code-qualification.md)

**Native delivery.**
The VM entry and private byte effect were introduced in `f0db51ffb`, atomic
heap/frontier/effects in `7e7402912`, and the public adapter in `92308283f`.
An embedder constructs trusted strict Script entries, installs lockdown with no guest compiler,
and supplies an output tag.
`DeliveryMachine::{create,resume}` pair a catalog with ordinary publication storage
(`MemoryStore` or SQLite `open_publication`).
The VM requires deterministic math.
Catalog limits for inputs, journal, output and recovery have explicit host defaults.
The caller supplies fuel per delivery and can add cancellation, a deadline or a dispatch ceiling
with `DeliveryControl`, whose default adds none.
These are admission and execution policies.
`publish`, `dispose` and `reconcile(writer_settled)` implement publication protocol decisions.
Receipts, `usage` and recovery measurements are observations.
Successful fuel/quota refusal and replay tests support the strict bounded adapter as a distinct
embedding surface.
No evidence here qualifies it to replace ordinary guest execution or node/daemon worker APIs.
[Adapter and defaults](../../../../endo/src/ironhorse_delivery.rs) ·
[VM controls](../../../ironhorse-vm/src/interp/delivery.rs) ·
[M3 evidence](m3/README.md) ·
[Outstanding delivery review](../../../spec/registries/native-delivery-review.md)

### Standalone native delivery catalogs

All selectors below are explicit constructors on `Program` and select corresponding VM
entry points.
They pair with ordinary publication storage.
Indexed catalogs use baseline M3 charging.
Plain `Program::compile` still selects baseline M3.

| Selector and introduction | Selected path and evidence needed for promotion |
| --- | --- |
| `compile_sort` (`IH-M3-S1`), `8512c274a` | S1 charges Array sort and toSorted work and scratch, including moves and dispatch to a supplied comparator. The default comparison also prices string work. Independent cost, coercion, interruption and replay checks cover the trial. |
| `compile_typed_sort` (`IH-M3-T1`), `4f3c21ea9` | T1 charges default TypedArray sort and toSorted, with view-scoped byte access. Exact and one-short budgets, private replay, aliasing and callable comparator controls support that scope. General comparison and other TypedArray operations remain separate. |
| `compile_combined` (`IH-M3-S1-T1-D1`), `3dc8385bc` | Runs both sorts and charges D1 for admitted Array source discovery and capture. `4b82bea3e` gates mixed receipts, nested aggregate scratch and bounded intrinsic lookup. Ordinary iterator lookups and incomplete readiness accounting remain qualification gaps. |
| `compile_combined_lookup` (`IH-M3-S1-T1-D2`) | Inherits the combined S1, T1 and D1 catalog and charges ordinary-owner and named-slot reads in the TypedArray constructor's iterator fallback. The [D2 contract](../../../spec/registries/native-iterator-lookup-trial.md) pins the two lookup sites. The D1 reader retains its historical prices. |

On one arm64 release fixture with 1,025 Uint32 elements, T1 `sort` took 15.4 µs for ascending
input versus 57.8 µs originally.
Descending input took 2,958.9 µs under T1 versus 1,334.4 µs originally.
The funded descending quadratic loop checks each comparison, shift and placement.
This favors predictable refusal under constrained budgets and leaves a funded throughput
tradeoff to assess before raising it to a default.
[S1 evidence](m3/README.md#opt-in-sort-accounting) ·
[T1 evidence](m3/typed-sort/t1.md) ·
[D1 qualification boundary](../../../spec/registries/native-combined-discovery-trial.md#qualification-boundary) ·
[Combined witness recipe](../recipes/native-delivery.json)

**Compatibility.**
`IH_M3_SCHEDULE` hashes the meter, RegExp and VM source trees plus the Endo delivery adapter
at build time.
It is part of a compatibility identity and has no process-environment override.
A new build can therefore reject an old store even when it still exposes the same constructor
and charging arm.
Adapter identity also binds meter and math identities, layout/version, catalog definitions,
compiled entries, startup script, tag and limits.
Store profile/manifest checks refuse mismatches.
Changed limits, catalog selectors or incompatible executables require fresh matching histories.
Retained stores need the exact compatible executable or a separately supported reader.
No trial-profile migration or reinterpretation of committed inputs is implemented.
A forced migration or loss of a supported reader needs an owner decision.
A disposable fixture can be discarded and reseeded.
Separate S1/T1 routes still provide focused controls within a compatible build.
Retire either only after callers and retained histories have been accounted for.
[Schedule build inputs](../../../../endo/build.rs#L34-L46) ·
[Identity construction and store selection](../../../../endo/src/ironhorse_delivery.rs) ·
[Release pins](../../../ironhorse-meter/src/releases.rs)

## Indexed store and Map profiles

The default store entry remains `SqliteHeapStore::open`.
Specialized layouts have distinct format and profile checks and require a private original path
with exclusive ownership.
A catalog with a private initializer enters through
`DeliveryMachine::{create_indexed,resume_indexed}` and a matching store backend.
The profile chooses only the admitted Map.
Ordinary collections still require their existing implementation.
The limits and selected object lifetime are part of the contract, and telemetry about returned
rows, pages or slots remains separate from that contract.
[SQLite format constructors](../../../../endo/ironhorse-store-sqlite/src/lib.rs) ·
[Delivery attachment](../../../../endo/src/ironhorse_delivery.rs) ·
[Map overlay modes](../../../ironhorse-vm/src/trial_map/successor.rs)

| Selector and introduction | Scope and evidence |
| --- | --- |
| `convert_trial_maps` then `open_trial_maps` (M4T1), `a6b0e7d0e` | One-time offline conversion of an eligible, verified ordinary v38 **fixture copy** into the standalone Number lookup layout. This is the sole trial conversion route. The independent numeric matrix matched the selected rows at both sizes and failed the frozen startup/root budgets in all 12 candidates. Keep it as a comparative probe. |
| `compile_indexed` with `create/open_indexed_publication` (M4P1), `5b028d7d7` | Private initialized indexed Number lookup plus bounded selective slot checkpoint and atomic publication. The 14-process matrix verifies selected results, fuel and slot relationships. Physical pager work, startup and allocation budgets remain open. |
| `compile_mutable` with `create/open_mutable_publication` (M4P2), `bb209a861` | Sparse set/delete/clear overlay for one Number-key Map with primitive values and point-only admission. The overlay model preceded integration in `f1d1e936c`. Paired tests cover edits, rollback, lost replies and reopen. Iterator use is outside this path. |
| `compile_cursor` with `create/open_cursor_publication` (M4C1), `a766d71de` | Live Number Map cursors with persisted ordinal fences and checked restore. Paired guest controls and the 14-process size matrix cover cursor operations, staged and committed gaps, clear and exhaustion. |
| `compile_reference` with `create/open_reference_publication` (M4R1), `fea9bf163` | Object identity keys and references plus live cursors. Same-heap locator validation precedes publication. The 16 fresh-process probes reach one million entries and check selected kind/body work. This profile excludes collection, slot reuse across collected references and migration. |
| `compile_collection` with `create/open_collection_publication` (M6G1) | Fresh M4R1-derived history with explicit logical collection, guest registry notification and atomic owner retirement. The [trial contract](../../../spec/registries/native-collection-trial.md) pins the meter and geometry for the memory and SQLite comparison. |
| `compile_large_collection` (M6G2), `b1cf002be` | Uses the same logical collector and collection stores. The [catalog](../../../spec/registries/native-large-collection.md) binds the million-row ceiling, slot ceiling and host replay allowance. The original constructor selects G1. The Cargo feature set and store constructors are the same. |
| `compile_allocator_collection`, `new_allocator_collection_publication`, SQLite `create/open_allocator_collection_publication` (M6A1), `8df1be818` | A fresh catalog and matching M6A1 SQLite application ID admit wide allocator updates and bounded pruning. The physical tables are shared with the prior design. The [trial contract](../../../spec/registries/native-allocator-collection-trial.md) binds the group limits. The [release fixtures](m6/allocator-publication/README.md) measure the cold allocator reads that still prevent default promotion. |
| `create/open_reclaiming_collection_publication` (M6P1) | A fresh SQLite format with consumer-requested removal of retired Map rows. G1 and G2 can each use this format with their own catalog digest. See the [physical maintenance contract](../../../spec/nodes/native-physical-reclamation.md). |
| `create/open_array_publication` (M4A1) | Introduced at `212fb8da5` for fresh SQLite stores with an ordinary Array item index. The directory and item rows commit with the canonical heap. Each reader checks its own store identity. See the [Array trial](m4/selective-arrays.md). |
| `create/open_array_owner_proof_publication` (M4AP), `c6bd0c6e2` | Fresh SQLite histories publish keyed Array membership and capacity charge with the heap. M4A1 and M4AP each reopen their own format. The [first native tests](m4/array-owner-proof.md#native-m4ap-checkpoint-seam) retain a full canonical Array shadow on attachment. |

At `8ac12a59b` the A1 delivery consumer uses paired selective attachment automatically
when its SQLite history carries a current ordered-inventory marker. Verified bootstrap
establishes the marker. A verified successor maintains it in its heap transaction.
Histories with absent or stale markers, the general-purpose attachment API and the
MemoryStore reference use eager checks. The [selection and measurements](m6/selective-allocator/README.md)
use the same program catalog, guest meter and physical tables in both cases.

[Disposable conversion](../../../../endo/ironhorse-store-sqlite/src/trial_map.rs) ·
[Numeric matrix](m4/README.md#native-sqlite-numeric-trial) ·
[Indexed publication](m4/README.md#indexed-publication) ·
[Point publication](m4/README.md#mutable-number-publication) ·
[Cursor results](m4/README.md#live-number-map-iterators) ·
[Reference results](m4/README.md#object-keys-and-values)

**Disposition.**
Keep the original executable and store paired, reopen only with the matching profile and bootstrap
a fresh private history for each successor.
The fixture converter refuses publication histories and offers no reverse conversion.
Disposable rollback means selecting the prior pair after closing the trial.
Broad replacement still needs work on caller integration, retained state, corruption and crash
authority, pager and allocation attribution, and reference lifetime.
The point, cursor and reference capabilities differ enough to keep those boundaries explicit.
The historic pilot can be retired from use once its evidence can be reproduced by a successor
under the same independent budgets.
[Map review ledger](../../../spec/registries/native-map-review.md) ·
[Reference lifetime restrictions](../../../spec/registries/native-map-reference-publication.md)

## Compiler-free literal trial

`4842458f0` adds standalone `ih_aot_compile 1|2` and `ih_aot_loader admit|map`.
Context 1 is mapped Script and context 2 is trusted Script.
The loader verifies explicit size/work limits before execution.
The `map` arm also verifies exact source, context, binding and grant.
The current accepted execution is a strict signed-byte literal.
The pilot builds the producer and a `--no-default-features --features consensus` loader
separately and checks that the loader excludes the compiler, runtime bridge and XS.
No default compiler, loader or persisted snapshot route selects this path.
The 81 independent cases support this admission slice.
Wider instruction semantics, guest Compartment authorization, caching and integrated restart
remain prerequisites for any replacement.
There is no existing-history migration for this artifact path.
[Producer](../../../ironhorse-compile/src/bin/ih_aot_compile.rs) ·
[Loader](../../../ironhorse-vm/src/bin/ih_aot_loader.rs) ·
[Verifier](../../../ironhorse-vm/src/aot.rs) ·
[Build and admission evidence](m5/README.md)

At `eed3ec872`, the offline `ih_aot_closure_compile` producer and the
`ih_aot_loader admit-closure` command select profile 2 explicitly.
This trial accepts the ordinary compiler's numeric closure family in the trusted root.
Checkpointed closure execution and release format selection remain open.
[Closure acceptance evidence](m5/README.md#verified-numeric-closures)

For the same-environment restart trial, `ih_aot_rooted_compile` emits profile 3,
trusted root context 2.
The explicit `ih_aot_rooted_restart` SQLite binary selects the consensus and
native-view-harden VM features and uses the existing standalone publication path.
Reopening a trial history requires the matching boot, catalog, meter and store identity.
[SQLite restart controls](m5/rooted-restart.md)

The child trial uses `ih_aot_rooted_compile --mapped` for context 1.
The embedding test selects a shared child-delivery VM, supplies its immutable catalog,
and uses the shared delivery entry explicitly.
A catalog source and child grant together determine which mapped Script can run.
The compiler-free SQLite witness uses `ih_aot_rooted_compile --driver` to package
each of its five frozen root Scripts in profile 4 with trusted context 2.
It verifies the resulting artifacts and binds their IDs and exact sources before delivery.
The fixture uses publication domain `IH-AOT-NATIVE-CHILD-SQLITE-2`.
Revision `a21b29d54` reads the preceding trial's disposable histories.
The child history covers synchronous execution.
Suspended work retains a separate qualification.
[Child delivery criteria](../../../spec/registries/native-aot-child-delivery.md) ·
[SQLite child restart controls](m5/child-restart.md)

The async trial uses `ih_aot_rooted_compile --combined-mapped` and `--combined-driver`
for profile 5, with mapped context 1 and trusted root context 2 respectively.
The `ih_aot_combined_restart` witness selects publication domain
`IH-AOT-NATIVE-COMBINED-SQLITE-1` and requires the matching catalog and binding.
Ordinary execution continues to use its existing compiler and checkpoint rules.
[Async restart controls](m5/combined-restart.md)

The explicit root throw trial uses `ih_aot_rooted_compile --combined-root-throw`.
It emits an `IHAOT001` version-1 envelope with profile ID 6 and a source digest bound
to trusted context 2.
The profile-5 options still emit ID 5 and refuse an explicit general throw.
The trial option changes only the offline artifact selection.
The Endo consumer uses the existing explicit constructor and verified mapped catalog,
and it creates a fresh history for the successor.
There is no added Cargo feature, daemon or worker flag, runtime environment selector,
or history conversion.
The existing verifier and history readers retain their explicitly selected identities.
[Compiler admission packet](../../../spec/registries/native-explicit-root-throw.md) ·
[Offline producer](../../../ironhorse-runtime/src/bin/ih_aot_rooted_compile.rs)

The same trial accepts `grouped` and `staged` fixture modes to publish a two-input
group and to replay its prefix after a fuel refusal.
The commit-boundary runner enables the existing SQLite `publication-test-hooks` feature
only on its disposable writer. Both modes use the profile 5 meter and store identity.
[Grouped restart and process exits](m5/grouped-restart.md)

Revision `3f2a6f5ae` enables this writer feature in the
[closure recovery check](m7/closure-recovery.md).
`IH_COMBINED_COMMIT_EXIT` selects the instant before or after SQLite COMMIT.
`IH_CLOSURE_REFUSAL_FUEL` runs the closure observation with a short budget and exits after
verifying the VM's fuel refusal. The ordinary fixture uses its funded delivery path.

For the indexed child trial the compiler-free consumer selects `indexed` and supplies a
second binding for the three [Map drivers](../fixtures/native-aot-indexed-child/inputs.json).
The trial uses a fresh M6P1 SQLite history with its own profile digest.
The offline numeric Map conversion remains tied to its historical schema 38 reader.
[Indexed child contract](../../../spec/registries/native-aot-indexed-child.md)

The same compiler-free witness accepts `indexed-closure BINDING_SHA SIZE` for
a closure-valued Map and `objects OBJECT_FILL_SHA` as the additional fixture arguments
for distinct object values. The profile digest binds the size, filler programs, fill
limits and shape. The object fixture uses a three-million-slot ceiling so its million
entries can each own a property slot. The indexed SQLite format already accepts up to
sixteen million slots. These are test driver selections for freshly seeded stores.
[Closure-valued point criteria](../../../spec/registries/native-aot-indexed-child.md#closure-valued-point)

At `ea5cbfa52` the `collect-closure` test mode seeds an M6P1 object-valued Map and selects the Large
geometry for one catalog-authorized collection before the two closure observations.
Its fixture profile binds the geometry limits and fuel allowance.
At `19447688e` embedders select shared-child collection and notification by supplying
the child's catalog to the corresponding StoreSession methods.
Both methods use the existing indexed publication format.
[Shared-child evidence](m7/shared-child-collection.md)

At `6568bab6e` the `pruning-closure` native fixture uses the existing M6A1 allocator publication
profile to publish a wide sweep after `Map.clear()`.
Its `prune` and `drain` arguments issue detached maintenance calls at an exact SQLite head.
The ordinary SQLite and allocator APIs retain their existing selections.
In a `publication-test-hooks` build, `IH_CLOSURE_COLLECTION_FUEL` sets the collector
budget for exact and one-short runs.
A store created for this fixture binds its seed and maintenance scripts and guest limits.
[Paired pruning evidence](m7/shared-child-pruning.md)

At `e3b224d09` the native `staged-live-closure` fixture uses M6A1 with a populated
Map for grouped delivery, rollback, collection and notification.
The `warm` option keeps the funded MemoryStore session attached across publications.
The short and exact fuel arguments select the refusal and retry on the same guest B.
[Grouped live-Map evidence](m7/live-staged-recovery.md)

At `502b4ce8f` the fixture accepts a separate preparation program and identifies
that complete publication history in its test profile.
The `prepare` action builds a current Map generation through ordinary guest inputs.
The `prune` action invokes the existing store maintenance operation once at the fork.
[Physical fork](m7/live-staged-recovery.md#physical-pruning-while-the-million-entries-stay-live)

At `a39d822a6` an ordinary native delivery rejects a registered weak key with a
guest TypeError on the dense Array constructor path.
The existing Program fingerprint selects the reader. Shared-child catalog V1 and
the unmetered runner retain their previous completion.
[Reader and replay controls](strict-weak-builtins/README.md#registered-symbol-completion-and-paired-sqlite-history)

The rooted and combined child catalog constructors retain V1 by default.
Embeddings can select `ChildCatalogVersion::V2` with `new_versioned_with_budget`
or `new_combined_versioned_with_budget` to admit guest TypeError for registered
symbols in dense weak constructors.
The catalog digest binds this choice for the shared child checkpoint.
The Endo publication profile additionally binds the live execution-source fingerprint.
Both readers require a matching history, including the same admitted catalog version.
This Rust API adds no build flag, CLI option, or runtime environment variable.
[Shared-child reader controls](../../../spec/registries/native-registered-weak-constructor.md#qualification)

Use `projected-closure` to repeat the temporary-Array Map construction on M4A1.
The sparse Array fixture selects `resident-arrays`, `indexed-arrays`, or `projection-arrays`.
The projection mode opens M4A1. Its M4AP counterparts are `proof-closure` and `proof-arrays`.
Both indexed Array store comparisons accept `guest-only` to omit diagnostic lookups after delivery.
These selectors are native witness arguments for comparing stores made by their paired writers.
[Selective Array contract](../../../spec/registries/native-selective-arrays.md)

## Observation and build tooling

- `668b5b173`, `d9c6162f3`, `6a52af6b3` and `a6b0e7d0e` establish
  the pinned graph and `workflow.py` audit/impact/run/verify modes.
  The default run uses inherited stock smoke.
  `--pilot`, `--m3` and `--m4` select exact witness recipes and build feature sets.
  CI runs smoke, U1 and M3 and fingerprints the four generated XS bundles for M3.
  Stack size, bytecode-cache and graph environment settings in the workflow configure evidence.
  [CLI and evidence recipes](../README.md) ·
  [CI workflow](../../../../../.github/workflows/ironhorse-spec.yml)
- `a6b0e7d0e` adds `m4_point seed|convert|probe|plain` and the numeric matrix runner.
  Seed/secret, `--create`, `--timeout` and `--tuple` are fixture controls.
  `plain` supplies the arithmetic control.
  Store trace counters and arm/disarm of injected trial commit failures support observation
  and fault testing.
  `0d24d6084` adds separate cold wake timing and attribution probes.
  Timing fields, SQL rows/steps and accounting classifications describe measured work.
  [Numeric runner](../map/RUN.md) · [Cold wake attribution](m4/README.md#logical-wake-attribution)
- `IRONHORSE_NATIVE_VIEW_TEST_{PHASE,PATH,LIMIT}`, `ENDO_M3_SQLITE_TEST_CHILD_{DB,PHASE}`,
  `IH_M3_*`, `IH_ATOMIC_*`, `IH_M4P_*`, `IH_M4P2_*`, `IH_M4C1_*` and `IH_M4R_*`
  identify fixture children, inputs, crash points or wake cases.
  They and the ignored release/size matrices are test harness controls.
  The inherited SES shim environment was used for comparison only.
  [U1 child fixture](../../../../endo/ironhorse-store-sqlite/tests/native_view.rs) ·
  [Atomic consumer fixtures](../../../../endo/tests/ironhorse_delivery_boundaries.rs) ·
  [Named native tests](../workflow.py)
- `7e0e96b9b` fixes Cargo rebuild tracking for the inherited XS source-versus-prebuilt selection.
  The existing selected artifact still follows source availability.
  [XS build script](../../../../endo/xsnap/build.rs)

## Salient changes without a separate rollout selector

- `6eaf1a028` corrects Array item attributes, observable TypedArray constructor reads and
  sparse admission for passive inherited data.
  The guarded fast and ordinary paths are chosen by receiver/prototype semantics.
  `98cfd1e68` bounds key classification.
  `cb701f749` bounds ordinary pending-name queries while retaining positional fallback for
  admitted duplicate spellings and incomplete history.
  `1852ccbc3` uses fixed boot identities for linking, validates restored native metadata,
  and preserves the prior boot fingerprint, aliases and missing-identity behavior.
  These changes should ship with the semantics they protect.
  Keep compatibility fallbacks while older admitted images require them.
  [Array conversion and compatibility](m3/README.md#array-item-attributes-and-conversion) ·
  [Pending-name evidence](m3/README.md#bounded-queries-for-pending-names) ·
  [Identity tests](../../../ironhorse-vm/src/interp/tests/intrinsic_identity.rs)
- `f0db51ffb` adds matcher interruption and settled credit accounting and drains the
  delivery FIFO with private effects.
  These choices follow active native delivery.
  `d9136c6fe`, `9595e6752` and `cdf6ac9a9` tighten selected-batch proof,
  prefix reconstruction and preservation of both operational and restore failures.
  The active adapter applies those safeguards in all its affected profiles.
  [Matcher evidence](m3/README.md#matcher-interruption) ·
  [Recovery evidence](m3/README.md#reconstruction-follow-up)

This audit establishes source defaults, admission boundaries and recorded qualification status.
Traffic and store inventories for downstream users of the Rust interfaces remain unknown.

## Cold attachment follow-ups

Prepared iterator construction at `541e3efac` is automatic when the VM can establish
the standalone iterator surface. Other histories enter the ordered installer.
At `f588cc8bf` empty evaluator tables also skip reference-machine construction
automatically. These changes add no build flag or catalog selection.
The adapter still binds histories to the VM source fingerprint.
[Iterator comparison](m3/ready-qualification/README.md) ·
[Evaluator restore comparison](m3/evaluator-restore/README.md)

At `61e0af390` the existing indexed publication path can carry a generation-bound
empty chunk free-list summary. A matching summary is consumed at attachment under the
exclusive lease. Missing metadata or a mismatched generation keeps checked discovery.
This adds no store constructor, format migration, or operator switch.
[Store qualification](m4/chunk-summary/README.md)

At `29a8e179f` every lazy chunk arena stores faulted rows sparsely.
Existing Rust callers can still dereference `ChunkSlice::Guard` to `[u8]`.
Callers that explicitly named its former `std::cell::Ref<[u8]>` payload need to adapt
to the new guard type.
The change uses the existing store format and selection, including the adapter's
source-bound reader identity.
[Short-view publication](m4/chunk-sparse/publication.md)
