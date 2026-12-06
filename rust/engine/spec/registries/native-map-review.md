---
id: native-map-review
kind: registry
target: rust
depends: [native-selective-wake, native-durable-map]
affects: [IH-WAKE-FIXTURE-1, IH-WAKE-POINT-1, IH-WAKE-ACCOUNTING-1, IH-WAKE-QUIET-1, IH-WAKE-RELEASE-1, IH-MAP-KEY-1, IH-MAP-EDIT-1, IH-MAP-ITER-1, IH-MAP-PUBLISH-1, IH-MAP-TRACE-1, IH-MAP-FORMAT-1]
---

# M4 ownership and evidence

The reviewed [vectors](native-map-vectors.md) define the complete milestone.
Use the [pilot observation interface](native-map-pilot-harness.md) for the scoped check.
See the [source crosswalk](native-map-sources.md) for pinned provenance and the
[eager control](../../targets/native/evidence/m4/red/README.md) for the first failure.
Native audit and impact track the reviewed inventory and the planned pilot recipe.
The [numeric observations](../../targets/native/evidence/m4/README.md) fail the fixed root
budgets and lack the required adverse arms.
The separate `--m4` recipe checks exact Rust cases only.

| Requirement | Owner | Surfaces | Vectors |
| --- | --- | --- | --- |
| IH-WAKE-FIXTURE-1 | Native harness | A, E, H | W1, W2 |
| IH-WAKE-POINT-1 | VM and snapshot | A, B, C | W1, W2, E1 |
| IH-WAKE-ACCOUNTING-1 | Native harness and SQLite | B, C, D, E, H | W2 |
| IH-WAKE-QUIET-1 | VM and snapshot | B, D, H | W2 |
| IH-WAKE-RELEASE-1 | Endo consumer and snapshot | C, E, F | W1, P1 |
| IH-MAP-KEY-1 | VM collections | A, B, C | W1, E1 |
| IH-MAP-EDIT-1 | VM and snapshot | A, C, D, E | E1, I1, P1 |
| IH-MAP-ITER-1 | VM collections and snapshot | A, B, C, G | I1 |
| IH-MAP-PUBLISH-1 | Endo consumer and store | C, D, E, F | P1 |
| IH-MAP-TRACE-1 | Exact collector and snapshot | A, B, C, G | F1 |
| IH-MAP-FORMAT-1 | Store, snapshot and consumer | B, C, E, F | F1 |

## Retained paths and candidate checks

Paths are relative to `rust/engine` unless prefixed `../endo`.
Freeze exact paths and case identities in the recipe after reviewing the affected revisions.

- **A. Native collections.** Review `ironhorse-vm/src/interp/natives/collection.rs`,
  together with the proposed VM `src/trial_map.rs` and `src/interp/persist.rs`,
  including collection dispatch, key encoding, iterator carry/disposal, forEach,
  adder paths and supported Map methods. Review `interp/natives/dispatch.rs`
  and the snapshot tests in `ironhorse-snapshot/tests/iterator_carry.rs`.
  Carry existing tombstone-compaction and helper tests. Use
  `resumed_cleared_cursor_stays_retired` as a compatibility control.
- **B. Body and restore.** Review `ironhorse-vm/src/value.rs`,
  `src/interp/restore.rs`, `src/interp/persistence.rs`, `src/interp/snapshot_rows.rs`,
  `src/interp/snapshot_views.rs`, `ironhorse-snapshot/src/slot_codec.rs`, and
  `src/stored_slots.rs`. Recheck reference validation and free/directory initialization.
  Validate thin metadata without decoding payloads. Retain portable image
  and ordinary resume cases from `ironhorse-snapshot/tests/store_checkpoint.rs`
  and historical snapshot fixtures including `state_golden.rs`.
- **C. Snapshot and store seam.** Review `ironhorse-snapshot/src/machine.rs`,
  `src/store.rs`, `src/store_sections.rs` and `src/snapshot_roster.rs`.
  Review `ironhorse-vm/src/interp/delivery.rs` for backing and failure admission.
  M3's `resume_publication_machine_from_store` open and `resume_publication_at`
  rewind currently call `resume_store_core` and build an eager image.
  `resume_from_store_lazy` refuses trial restore and opens small state/free-list
  data before attaching pages; `StorePageSource::slot_page` decodes the whole
  page. The isolated pilot may use that comparison. Full qualification must
  instrument the actual successor consumer at both open and replay.
  Inspect entry-point/code load, free-row validation, property-chain/body loads,
  and `checkpoint_to_store_core` selection, extraction, encoding and dirty iteration.
  Preserve existing point and commit interfaces where suitable.
  Keep sparse checkpoints, corrupt row refusal, unrelated authority, commit pairing,
  resume and retry checks in `ironhorse-snapshot/tests/store_checkpoint.rs`,
  including `a_failed_commit_keeps_the_free_list_mark_for_the_retry`.
- **D. Work and dirtiness.** Review `ironhorse-vm/src/snapshot_dirty.rs`,
  `ironhorse-vm/src/interp/persist.rs`, `ironhorse-vm/src/interp/metering.rs`,
  `ironhorse-meter/src/lib.rs` and `src/releases.rs`. Record logical
  in-memory and durable work separately and preserve existing meter interpretations.
- **E. SQLite.** Inspect `../endo/ironhorse-store-sqlite/src/lib.rs`, including
  `commit_verified`, layout/open checks, bounded row access and close.
  Extend `tests/migration_fixtures.rs`, `tests/row_corruption.rs`,
  `tests/writer_exclusion.rs` and `tests/engine_lifecycle.rs` in that package.
  Include historical conversion, damaged index validation, sparse publishing,
  dirty retry and absence of accidental automatic migration.
- **F. Consumer.** Inspect `../endo/src/ironhorse_engine.rs`, its native delivery
  path and `../endo/src/ironhorse_delivery.rs`, plus the retained receipt tests in `../endo/tests/ironhorse_meter_bounds.rs`.
  Extend the M3 gate and publication harness to include pinned identity, marker
  syscall, Map generation, frontier, published receipt and output identities.
- **G. Exact tracing.** Review `ironhorse-snapshot/src/machine.rs` and its
  `full_collect_core`, `ironhorse-vm/src/gc.rs`, `src/interp/gc.rs` and
  `src/interp/gc_tables.rs`. Cover `ironhorse-snapshot/tests/full_collection.rs`,
  `ironhorse-snapshot/tests/gc_fail_closed.rs`, relevant VM lazy native checks,
  and Map-specific retained-edge oracle. Scope this to the durable Map's effect
  on the exact graph. Leave conservative page reachability and general incidence
  indexing, independent cleanup and reclamation to their own review.
- **H. Integration.** Extend `targets/native/ownership.json`, recipes,
  workflow and their tests. Record executable hashes, platform, toolchain, lockfiles,
  effective features/limits and reviewer provenance. Use isolated processes and
  reviewed counter hooks. Freeze the contract, fixtures, counter schema and
  outcomes before independent checking. Preserve strict admission, exact test
  identity and stale, empty and incomplete evidence refusals.

## Existing controls and dependencies

- The [native baseline](../../targets/native/evidence/README.md#map-controls)
  reports a stock million-object Map hit reading 40,000,017 bytes of COLL and
  80,024,800 slot bytes during attachment, and guest charge of 27 computrons.
  This is a failure witness for selective cold wake. Preserve the stock control.
- The isolated SQLite pilot in `../endo/ironhorse-store-sqlite/src/trial_map.rs`
  uses a separate storage identity and an offline fixture conversion.
  The archived indexed trial at `017ebfbe42` is a positive control for one-row point
  access, publication deltas and an explicit exact-GC traversal. Interleaved reruns
  agreed on 175 results and receipts. A million-object hit read one indexed row and a
  5,120-byte slot page holding 64 keys and 64 values, so a page call does not prove
  body isolation. Numeric keys have co-resident value bodies too. Resume still
  allocated dense arena metadata. Stock and candidate must be rebased at `372e6adc08`.
  Reinspect restore and snapshot changes since the original trial, including disposal.
  Former checkpoints often re-extracted a million entries despite zero changed COLL rows.
- PigIron WAKE, the SQLite collection layout and native workload history are
  transferred contract, design and vector sources from handoff `43958514e62f`.
  Use `rust/pigiron/tests/vat_wake.rs` and `map_iteration.rs` as sources
  for fixture coverage. The point-table split and WAL attribution lessons
  inform the controls. Equivalent profiles, record encodings and throughput
  require native IronHorse results.
- Reclamation evidence shows that pricing logical GC by retained physical inventory
  can change success after optional deletion. Keep physical retention observable
  while preserving guest outcomes and admitting profile semantics.
- M3 delivery and atomic publication are prerequisites for a complete external
  release and pin witness. The staged gate remains independently adjudicated.
  Stop at mapped or observed if the required evidence is missing. A successful
  fixed-width numeric pilot supports the selection seam and access traces only.

## Indexed publication

The [successor decision](../decisions/native-indexed-publication.md) and
[its vectors](native-indexed-publication-vectors.md) extend C, E and F.
The isolated pilot cannot publish through the M3 consumer.
At `2ad2e7657` the adapter has no M4P1 mode and native delivery refuses attached backing.
The [eager failure](../../targets/native/evidence/m4/red/README.md) applies to open and replay.
An independent Sol author received the reviewed vector draft and M3 harness packet
in a fresh context on the shared filesystem.
The [six checks](../../targets/native/fixtures/native-indexed-publication/checks.rs)
cover the first small guest fixture.
Use fresh histories with keys 1099511627776 and 1099511627780 on global Map `m` and
markers 305419896 and 123 respectively.
Execute the same checks against resident and reopened storage.
Budget, scale, interruption and mixed-tuple controls remain separate obligations.

## Number edits

The [model decision](../decisions/native-map-mutation.md) stages point edits, ordered
successors and checked delta export before any writer change.
At `bc57e41fd` the dense trial cannot represent a sparse delete or a generation clear.
There is no successor model or source trait.
Use the [observation interface](native-map-overlay-harness.md) and
[mutation vectors](native-map-mutation-vectors.md) to check the first layer.
Keep the initial agent submission in the
[reference packet](../../targets/native/fixtures/native-map-mutation/README.md).
The author received draft vectors and public contracts in a fresh context.
Run from the fixture directory with Node and compare the standard Map and arithmetic
reference results before observing any runtime candidate.

```sh
node oracle.mjs | diff -u expected.json -
shasum -a 256 -c SHA256SUMS
```

The reference pack covers JavaScript semantics and expected sparse reads.
It does not exercise IronHorse. The full consumer publication, exact tracing,
memory, physical work and compatibility gates stay open.

A second Sol author received the model interface, draft vectors and existing public Slot
and key declarations. The [first seven Rust checks](../../ironhorse-vm/tests/number_overlay.rs) at
`b88fe77e0` have SHA-256 `c6062af2058ebfc3c2ebddac98c9116d36838928bd19db5bb0439525504d91d2`.
They [failed to compile](../../targets/native/evidence/m4/red/overlay.txt) before the
successor module existed.
The fake source controls record projection requests and simulate locator checks.
A real reference lifetime, a measured allocation limit and a complete writer require
separate evidence.
The fixed row weight makes both history ceilings coincide.
The attempt ceiling also prevents independently overrunning the private reservation.


The [first run](../../targets/native/evidence/m4/overlay-first.txt) passed all seven.
The check author's initial source scanned its small reference rows for each seek.
After review, the fixture builds two indexes before attachment and uses point and range
lookups for the measured calls.
The expected-order model retains its independent full comparison.
A [malformed Number check](../../targets/native/evidence/m4/red/overlay-numbers.txt)
exposed acceptance of a stored negative-zero key.
Check the stored key separately from its canonical point index.
Keep signed zero in values and reject noncanonical stored NaNs.
The additional cross-owner clear case checks the full retained inventory and fresh replay
without granting any authority to persist this model.

## Point publication

The [M4P2 packet](native-map-point-publication.md) covers the first disposable writer.
The VM owns native dispatch, refusal, prices and the staged edits.
Snapshot owns directory admission, resident backing, verified batches and attachment.
SQLite owns indexed projections, writer validation and transactional storage.
The Endo adapter owns the exact catalog, profile, recovery reservation and grouped replay.
Retain the original M4P1 witnesses alongside the new point publication checks.

The [missing entry points](../../targets/native/evidence/m4/red/mutable-admission.txt)
were checked against the pre-change Endo and SQLite libraries at `f1d1e936c`.
The local snapshot library had already been invalidated by a rebuild.
Its missing module and unavailable prior artifact are separate from these three
compiler diagnostics.
The graph packet and original checks predate the integrated implementation.
Snapshot interface edits began during preparation of this baseline.
Treat this as a missing-interface control and keep independent qualification open.

### Integrated review findings

The first resident create rejected its own fresh store before bootstrap metadata existed.
Admit the explicit resident oracle and always reattach before returning a mutable session.
The generic session constructor returned an unpartitioned initializer in the lower-level
test, so its mutable arm now refuses before committing.
Use the bootstrap-only entry to consume that initializer.

The first wrapper regression published an ordinary `for…in` enumerator and failed on reopen.
Keep an enumerator that still points at the wrapper and reject only Map data iterators.
The first seed loop also copied a lexical variable's slot ID into the key.
Strip transient slot metadata from both fields and preserve the value's signed zero.
Compare the two backends after forcing replay of `Set.prototype.isSubsetOf` over the Map.
The original 10 and 1,000 key probes each dispatched 14 bytecodes.
A dispatch count alone missed 990 additional lookups.
Check the conservative reservation and the guest receipt separately.

The first effect-envelope test staged an extension too large for its writer.
Require the original prefix to remain publishable after refusal and check the exact
cursor boundary independently.
The first sparse resident writer replaced unchanged edge allocations.
Retain those allocations and visit the removed suffix on geometry shrink.
At the SQLite boundary, reject substitution of a different in-range header owner.
The first lost-reply test recovered 3,208 durable slots but still cached only 3,203.
Refresh the selected geometry when reconciliation reads the authoritative head.
Retain the unmodified history on every rejected open.

## Live cursor packet

The [M4C1 packet](native-map-cursor-publication.md) starts after the point and replay
controls at `9595e6752`. The earlier application ID and meter identity remain separate.
The [admission check](../../targets/native/evidence/m4/red/cursor-admission.rs) used
the three library artifacts from that revision's `q1_unpublished_replay` log with
`rustc +1.91.1 --edition=2021 --emit=metadata`.
All [four entry points](../../targets/native/evidence/m4/red/cursor-admission.txt)
were absent. The probe never opened a file.
The earlier mutable consumer also rejects both native cursor creation and implicit
iteration in `mutable_primitive_keys_jobs_and_unsupported_paths`.

- The VM owns the one-owner primitive successor mode, deletion masks, native dispatch,
  fresh result allocation, iterator state and reachability classification.
- Snapshot owns typed cursor transfer, section encoding and admission, restore ordering
  and checkpoint inclusion. Validate the whole bounded iterator section on update.
- The two stores own discriminator checks, lease and generation fences, and point,
  ordinal and successor projections.
- The Endo adapter owns catalog and meter identity, replay reservation and the paired
  guest controls. Compare the same sequence of submitted inputs on the two backends.
- The existing iterator carry, compacted tombstone, clear retirement, reused result and
  point-profile refusal controls stay on their own historical paths.

### M4C1 physical read accounting

Count one logical inclusive lookup for each active step.
The next-ordinal fence, an empty base or a private clear can prove that no eligible
base row exists. Charge the same step in those cases and skip the storage query.
An eligible private append still wins over exhaustion.
Record ordered SQL attempts separately from returned rows and ordinal-only projections.
The two neighbor reads for each committed-row deletion are ordered attempts as well.

The cold matrix crosses a 512-row gap twice, first while the deletions are private
and then in a new process with the deletion batch committed.
Use 512 deletions to stay below the smaller 1,024-entry fixture while leaving live
neighbors at both ends. Each deletion reads its key and its two neighbors.
Creation, projection, a private clear and repeated done need no ordered SQL queries.
The first step after reopening a populated new generation needs just one.

### Guest changes to the prototype

IH-MAP-ITER-1 distinguishes a cursor's internal brand from its ordinary prototype.
Create with the native Map iterator prototype. A guest can subsequently change the
prototype and call the original next method with the cursor as its receiver.
Preserve both that prototype and the internal brand across publication.
Validate a live, distinct iterator owner and the selected source using their typed state.
Do not infer the internal brand from prototype equality.
The [pre-fix check](../../targets/native/evidence/m4/red/cursor-prototype.txt) emitted
the first key with a null prototype but could not reopen the resulting history.

### Compatibility with the shared row API

The first integration added a field to the public iterator row.
The row release check rejected the changed declarations, which would require advancing
both the portable and store formats even for consumers that never use this trial.
Keep the release-six declarations and the existing portable encoding unchanged.
Expose the optional u64 bound through a typed iterator-row accessor.
For tags 16 through 18 only, the existing variable byte payload field, historically
named `str_bytes`, holds exactly eight big-endian bytes in transit.
These tags carry no text. Check the tag and width before using the accessor.
Restore the bound to the VM's sequence field and leave the live text buffer empty.
On disk emit those eight bytes directly after the source, with no length, string,
index, result or other legacy field. The M4C1 signature remains mandatory.

## M4R1 reference publication

The [reference packet](native-map-reference-publication.md) follows M4C1.
Two Sol reviewers inspected the VM and store independently.
A third Sol reviewer examined the cold fixture, slot reuse and authority boundary.
They identified the need to validate committed and newly staged references against
different allocator views and to keep object metadata probes separate from body reads.
The trusted history assumption and disabled indexed collection limit the lifetime claim.
The existing attachment lease alone conveys no authority to recover a guest export.

The [earlier reader](../../targets/native/evidence/m4/red/reference-before.rs)
[rejects](../../targets/native/evidence/m4/red/reference-before.txt) object keys
and values at bootstrap and on set. A primitive edit passed.
The [new entry points](../../targets/native/evidence/m4/red/reference-admission.rs)
were [absent](../../targets/native/evidence/m4/red/reference-admission.txt).
The probes used Rust 1.91.1, edition 2021, and the library artifacts recorded by the
`q1_unpublished_replay` witness at `cdf6ac9a9`. The admission check emitted metadata only.

- The VM owns the tagged identity and primitive comparison, overlay, source selection,
  cursor and checked charges. Retain the no-collection gate for mutable Maps.
- Snapshot owns seed extraction, row and candidate validation, execution profile
  fences, resident lookups, indexed attachment and publication.
- SQLite owns a separate application ID, verified candidate and selected kind/free
  projections, attempted read counters and transactional rollback.
- Endo owns the trusted program identity, replay reserve, alias and prefix checks,
  and the fresh-process matrix. Historical profiles keep their original entry points.

## Startup accounting after M4R1

A separate Sol review traced the global, native-name, small-state and chunk arena
paths against the [observed idle baseline](../../targets/native/evidence/m4/README.md#object-keys-and-values).
The [startup vectors](native-wake-startup.md) separate acquisition, attachment,
delivery, publication, close and deferred work.
Retain the original budgets. Their qualification remains open.

## Proposed handle trial

The [M4R1 probe](../../targets/native/evidence/m4/red/pin-before.rs)
[returned the marker](../../targets/native/evidence/m4/red/pin-before.txt) and
confirmed that no guest handle service was present before or after reopen.
It used Rust 1.91.1 and the library artifacts of the
`reference::identity_and_presence` witness at `fea9bf163`.
Keep that behavior for the existing reader.

Separate Sol reviewers examined delivery and storage.
A third reviewed recovery after loss of private state.
The [handle draft](native-map-pin-publication.md) uses a single typed binding as
the durable strong root. A normal guest alias cannot witness that root.
Distinguish a current proof used to resolve a lost reply from the immutable origin
of an older binding. Retain the consumer's existing exclusive writer discipline.
The [handoff decision](../decisions/native-pin-recovery.md) describes the two
levels of result comparison after a crash.

### First startup observation packet

The [observer interface](native-wake-observer.md) applies to the M4R1 logical
baseline. The [archived run](../../targets/native/evidence/m4/reference-evidence.tar.gz)
contains [sixteen ordinary results but no phase attribution](../../targets/native/map/startup/missing.json).
The existing gate therefore cannot tell which restore steps consume the idle baseline.
Keep the checker and patch separate from the shipping source.

- The VM observer owns slot and chunk acquisition, cache and directory events,
  global chains, prototypes and final checks.
- Snapshot and SQLite own native names, section restore, slot and row transfer
  accounting and the additional control reads.
- The fixture owns phase boundaries through close, an independent unmodified run,
  build and seed provenance, trace reconciliation and negative controls.
