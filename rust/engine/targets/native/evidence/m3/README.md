# Native delivery controls

## Preserving both failures

The [verified M3 run](dual-evidence.tar.gz) at
`cdf6ac9a9d31dce0d672655e9c61facb6a94ff02` covers 45 native delivery controls.
All 36 Python workflow tests passed.
The archive contains the input manifest, command lines, test logs and binary digests.
Run the [delivery gate](../../README.md#record-native-delivery-controls) at that revision
to reproduce the observation.

A fresh review found two paths that lost the original operational error when
reattaching to the authoritative state also failed.
The [contract](../../../../spec/registries/native-reconstruction-failure.md)
was extended before the [failing checks](dual-failure-before.txt) were recorded.
Separate Sol agents wrote the tests and the adapter change.
The implementation now preserves both causes in `Error::Recovery` for execution,
private replay and known publication or disposition failure.
A successful restore still reports the original error alone.
An uncertain write still requires reconciliation before further work.

The two new checks each cover four combinations.
They exercise cancellation, an expired deadline, a failed batch insert transaction
and a failed batch removal transaction, with and without loss of the restore read.
In each case the private group disappeared, the previous durable history and pending
occurrence survived, and the next input emitted 42.
After a failed restore, further execution and publication required a fresh attachment.
A direct reset consumed no private replay attempts.
The interruption checks use an already-set cancellation or expired deadline.
They do not establish a maximum response time inside a long native operation.

## Reconstruction follow-up

The [verified run](replay-evidence.tar.gz) at
`9595e6752e0e1dd740790d46ec97e5feefcbd2b6` covers 43 delivery, 57 Map and 81
compiler-free literal cases. All 35 Python workflow tests passed.
The archive contains the three input manifests, test logs, feature configurations,
recorded command lines and binary digests.
Use the [native commands](../../README.md) at the recorded revision to recreate executables.

The [new controls](../../../../spec/registries/native-reconstruction-failure.md)
address two gaps in the earlier M3 review.
They keep the existing strict catalog, single-writer assumption and opt-in feature.
No dependency or durable schema changes.
The disposable catalog binds its build digest. Use the matching binary and store together.

1. A corrupted receipt or effect and a displaced SQLite head originally left the
   [invalidated group counted as staged](recovery-before.txt).
   Now the adapter reports the failure and restores a readable authoritative head.
   It never reruns the old prefix against a different history.
   A fresh input can then publish at the next durable ordinal.
   A private replay that refuses its original allowance also reports an engine error.
   The latest failed group's work is available from `last_failed_recovery()`.
   Its budget and staged counts do not carry into the next group.
   If reattachment fails, `Error::Recovery` retains both failures and further guest
   execution and publication stay blocked until a fresh resume.
2. A separate Sol 6.2 author received the graph requirements, harness and existing
   frozen checks, with instructions to avoid the implementation and prior results.
   The [supplement](../../../../../endo/tests/ironhorse_delivery/q1_replay.rs) retained
   first-submission SHA-256
   `91437b5fd0abc7de48f2fb4d7709f4cfa086f932a31988bd5a4ad3a2146313e0`.
   A shared lexical value and two awaits survived a one-short second input, private
   reconstruction, B-only retry, publication and SQLite close and reopen.
   The two backends matched on input names, ordinals, allowances, results and receipts.
   A second resolution had no additional effect.
   This case already passed before the reconstruction fix.
   The harness observes the final state and effects. It does not identify the exact
   instruction interrupted by fuel exhaustion.

This remains an opt-in integration result.
The authors shared a filesystem and the fuel thresholds used funded probes.
Absolute guest prices, general recovery and interruption bounds, and independent
qualification remain open.

## Earlier native integration run

The [archived run](native-integration.tar.gz) at
`f1d1e936cfa23003694d321ff9646900f6de7ac5` includes separate input manifests, exact
commands, Cargo feature sets, executable digests and logs.
All 40 delivery controls, 41 Map controls and 81 literal cases verified.
The 34 Python checks also passed.
Use the [native gate instructions](../../README.md) at the recorded revision to recreate
the local binaries before verifying new observations.
The archive omits machine-specific executables.

Two additions to the [earlier run](#consumer-transaction-and-refusal-checks) cover open
questions about when publication is allowed.

- The VM observed the actual checkpoint predicate in the active script with no queued jobs,
  between jobs with an empty stack, and in the final job with no other runnable job.
  All three refused publication.
  The script and second job threw, and the VM drained in order with bytes 10, 20 and 30.
  One await remained suspended. A later delivery resolved it twice and emitted 40 once.
  The probes run only in the VM unit test.
  Separate consumer tests check durable state, rollback and reopen.
- A SQLite input changed the guest state and returned a view without emitting.
  Its publication committed, then the test suppressed the store reply and disabled the
  adapter's recovery read.
  New input, another publication and disposition stayed blocked.
  Once the store was available, the consumer recovered the silent commit and the older
  pending batch. After reopening, the next input emitted 44.
  A stale disposition left both batches intact.
  The current owner retired the first and preserved the second occurrence identity.

These checks establish the opt-in M3 behavior on the tested trusted single-owner path.
A consumer opening a trusted store without the submitted request relies on its atomicity.
General interruption and reconstruction bounds and complete independently derived
guest-phase receipts remain open for qualification.

## Original trial

At `82aa45fb6` the paired rollback driver against the original interface reproduced
[the loss of A](prefix-baseline.txt).
A writes 41 over the durable 7, B exhausts its allowance, and the old path restores 7.
The retry arm explicitly resubmits both inputs.
See [the original paired controls](../paired/README.md) for the driver and invocation.
The 15 meter bounds and 13 store worker tests passed on the same baseline.
The opt-in delivery feature, VM delivery API and publication API were absent.
The new checks initially failed to build against that baseline.

A fresh Sol 6.2 agent wrote the [guest and black-box checks][checks] using only
[the packet](packet.sha256) as assigned input, before seeing a build or candidate results.
The packet contains the four named graph documents and
[the harness interface](../../../../spec/registries/native-delivery-harness.md) as `harness.md`.
The SHA-256 of the first submitted checks file was
`b5f06db0af3165085d425d7ad4f3d24769d0e980641511431ba792b3a4cb4624`.
The check author had a separate context and a shared filesystem.
The run supplies integration evidence only.
The one-short tests measure a funded probe and therefore cannot establish the absolute
cost of a guest computation independently.

[checks]: ../../../../../endo/tests/ironhorse_delivery/checks.rs

## What the trial admits

The Endo feature `native-delivery` selects consensus Math, the U1 hardener and a trusted
catalog compiled as strict Scripts before the first delivery.
`DeliveryMachine` owns the store, interpreter, input journal and private outbox.
It installs a fixed-tag native byte-copy operation and runs native lockdown at boot.
The consumer supplies the next ordinal, entry name and whole budget.
A successful input returns only its accounting receipt.
`committed()` reads the durable tuple, even when the session has more work staged.
The consumer supplies a fresh publication ID and its recoverable input cursor on publish.
A missing acknowledgement blocks new work until reconciliation.
After process loss the exclusive owner uses the authoritative proof and durable cursor.
An explicit disposition records the consumer's handoff of one batch.
The persistent machine and legacy reader continue to use their original APIs.

The experiment admits neither external host functions nor dynamic compilation.
The existing bytecode compiler and trusted fixture catalog provide the entry bytes.
General portable verification and combined compartment restart belong to M5.
The [meter notes](meter.md) describe the interruption points and [storage notes](storage.md)
describe the transaction, compatibility boundary and independent readers.
The profile binds the exact bytecode, names, binding tag, boot fingerprint, Math provider,
formats, U1 weights, policies, logical limits and a build-time SHA-256 over sorted paths and
contents of the VM, meter, RegExp and delivery adapter Rust sources.
A source-only change can invalidate a fixture even if it preserves semantics.
This conservative policy applies to disposable trial stores.

## Recovery model

The fixture caps the resident interpreter at 1,000,000 slots and 256 MiB of chunk space.
The latter accommodates the 100 MiB fixture, its side storage and temporary work.
One group defaults to 256 inputs, 1 MiB of logical journal records, 4,096 output records,
128 MiB of copied payload and 2^51 recovery units.
These are configurable experiment settings for a short burst with one large payload.
They are separate from both a production resource recommendation and the consumer's policy
for committed backlog.
The VM checks remaining record and byte capacity before copying.
Publishing or aborting releases the private ledger.

One recovery unit represents one logical byte processed, one dispatch or one whole unit of
gross work rounded up per input.
The reserve includes two passes over the encoded slot, chunk, free-list and small-state
payloads, room for the two arenas, and two metadata reads including transaction data.
The trial reserves 512 fixed bytes per control record for its framing and proofs.
Each step adds its journal bytes (89 plus ASCII name length), gross work before credits,
dispatch count, an arena allowance, two passes over bytecode, a worst-case 16-bit lookup
per symbol byte, and two passes over remaining output capacity including 12 framing bytes
per record.
The charge is intentionally conservative for these fixtures.
It measures logical recovery capacity, with elapsed time reported separately.
A worst-case bound on CPU work for every admitted native operation, relink and restore
still needs evidence.

Before accepting an input the adapter checks the whole previous reserve against remaining
capacity. It repeats the check on tentative success using the enlarged reserve.
It charges the old reserve before every reconstruction, including a failed one.
Reconstruction verifies the original head and manifest before loading heap bodies, then
checks the head again after restore, under the sole-writer contract.
The replay loop has a pre-opcode dispatch limit for each recorded input.
It compares completion, receipt, dispatch count, gross charges and every effect.
A displaced head or a mismatched replay invalidates the group.
The consumer can publish or abort a valid prefix even when the next input cannot fit.
The current scheme eagerly restores the whole heap on rollback.
It provides the comparison case for selective wake in M4.

## Review findings

The independent review found a missing charge-point identity, a matcher that consulted
the lifetime meter, unguarded symbol linking, a frontier that could disagree with the
heap's crank count, and insufficient accounting for reconstruction.
The build digest, delivery-local RegExp checks, admission boundary, transaction-time
frontier check, head guard and revised reserve address those findings in the trial.
The relink test triggers a real slot-ceiling refusal before the guest marker can run.
See the [adjudicator's observations](adjudication.md) for the review before final fixes.
The concurrent-writer scenario in that report remains outside the supported ownership model.

For the independent arithmetic control, the old non-strict example predicted 443,672 raw
units for `throw 7;` and the strict fixture disproved that prediction.
Disassembly shows BEGIN_STRICT, INTEGER, THROW and an unreachable RETURN.
Only the first two instructions pay the full dispatch charge.
Three invocation charges, those two dispatches, the 17,688 setup residual and 32,768 escape
replacement give 378,136 raw units and five whole credits.
The test pins the sequence as well as the receipt.
Independent phase-by-phase prices for the larger job and hardening fixtures remain open.

## Verified observations

At `7e0e96b9b06ec40709a46cc011793806600a75fc` the gate recorded and verified 30
delivery tests, three hardening pilot tests and two inherited smoke tests.
The [result index](results.json) includes exact commands, toolchains, effective engine
features, binary and log digests and the SHA-256 of each sorted input hash map.
The [captured test output](observations.txt.gz) includes the recovery and hardening
observations. The full logs and machine-specific manifests are in the run directories
`delivery-2`, `pilot-2` and `smoke-2` under `/private/tmp/ih-m3-fb3d` on the build host.
Recreate them with [the gate commands](../../README.md) at the recorded revision before
checking the fingerprints. The 21 gate tests and both directions of impact and trace passed.
The unchanged default Endo controls passed again, 15 meter and 13 store worker cases.
No dependency or lockfile change was required.

A first pass at `6a52af6b3` recorded 30 successful verdicts but failed verification.
Cargo was tracking a missing XS fallback archive during source builds, relinking the
consumer test binary on every invocation. The nine consumer cases had nine different
executable hashes. Tracking the actual inputs gave all nine tests one binary digest
and the verifier accepted the new run without changing its checks.

| Observation | Result |
| --- | --- |
| B exhausts after A stages | Resubmitting B alone published 41 and 42 once each, in order. |
| Top-level throw, nested jobs and sleeping await | Published 10, 20 and 30, then 40 after the authorized reply. |
| Sender process ends before acknowledging the first send | Two processes transmitted 41, 41, 42 and 43. The durable receiver accepted 41, 42 and 43. |
| Three failed inputs after an inexpensive prefix | Three private replays, 183 dispatches, 13,777,752 raw units, 97 journal bytes and one payload byte. |
| Three failures after the expensive prefix | Three private replays, 209,232 dispatches, 13,713,912,336 raw units, the same retained byte counts. |
| Whole 100 MiB view and shifted eight-byte view in a 100 MiB buffer | Each checked hardening delivery with output cost 4,626,648 raw units, or 70 whole credits. Each refused 69 and survived exact retry, publication and reopen. |

The trial uses a separate SQLite application identity.
Rollback to the previous runtime uses its earlier store and consumer replay source.
Keep independent qualification open for the missing observations in the graph holes.
This record establishes native integration for the tested configuration.

## Consumer transaction and refusal checks

At `d9136c6fe` the expanded [M3 gate](../../README.md) recorded and verified all 38 cases.
The [observations and first independent price worksheet](boundaries.tar.gz) include
the commands, build features, input fingerprints and logs.
Run the gate from that revision to recreate the local test binaries.
The hook feature appears only in the consumer transaction crash case among Endo checks.
The 21 existing consumer tests and eight new checks also passed together.
The consensus VM passed 341 library and 14 delivery tests, with one ignored library case.
Four inherited exhaustion tests now restore the original slot ceiling after the fault.
Their former reset to the largest unsigned 32-bit value exceeded the consensus ceiling.
The 34 Python gate checks passed.

The new cases exercise three distinct failure boundaries.

- [Admission pressure](boundary-before.txt) originally spent the full prefix reserve
  by repeating 1,764,038 dispatches after a pure property-name refusal.
  The linker now identifies refusals that precede any change.
  The next low-budget input reaches execution, and the staged prefix still publishes once.
  Potentially mutating refusals continue to require reconstruction.
- A child stops immediately before or after SQLite commits publication or disposition.
  A separate connection reads the rows while the child is suspended.
  The parent kills the child and reopens the database.
  In all four cases the observed rows survived intact, the absent transition alone needed
  retry, and the next guest input emitted 43.
  Two trigger failures also prove that rejecting a late write rolls back earlier batch edits.
- [A second review](reconcile-before.txt) found that a proof could mask a missing batch,
  a changed historical payload or a row with the correct revision and wrong heap token.
  A reader reconciling the submitted request now rejects all three.
  The exclusive indexed reader fetches only the selected row.
  Recovery from arbitrary edits to a trusted database without a retained request remains
  outside this trial. A bare open cannot infer an omitted payload from a digest alone.

A separate Sol author derived the byte-copy differences from the accounting packet
before seeing results.
Both stores matched the four expected margins after warm execution, exact retry and
reopen. The nine-byte offset control produced the same payload and debit.
Independent absolute costs of complete async and nested guest phases, general recovery
bounds and retained-code qualification remain open.

The [indexed regression run](map-regression.tar.gz) at the same revision verified
32 checks including 14 separate cold probes.
Across both sizes each hit read one entry, misses returned zero rows and no case
scanned or wrote the Map.
The [physical work limits](../m4/README.md#indexed-publication) remain open.

## Matcher interruption

The [checkpoint packet](../../../../spec/registries/native-matcher-interruption.md)
pins a relative price and interval inside a long regular expression match.
The [previous witness](matcher-before.txt) accepted a doubled interval.
The [new witness and three isolated mutations](matcher-results.txt) check equality,
the attempted debit, the preceding settled debit and the next two checkpoints.
All 14 release tests in the VM delivery suite passed.
The matcher witness failed on each deliberate change.

At 50,203 whole credits the correct matcher accepted the first observed checkpoint
and refused at 51,227, a difference of 67,108,864 raw units.
The same differences held after a preceding unrelated delivery.
This establishes the local interval of 1,024 charged dispatches.
The absolute setup debit, the cost of copying captures and comparing backreferences
inside a dispatch, and operational cancellation latency remain open.

The [full gate](matcher-gate.tar.xz) recorded and verified 45 delivery checks with
the revised matcher witness.
The extracted archive also passed verification against the original local executables.
Use the [delivery commands](../../README.md#record-native-delivery-controls) with
this revision to recreate a run.
The archive contains logs and digests and omits the executables.

## Default sort accounting

A [separate diagnostic](sort/README.md) found a native work gap that the 45 checks
do not exercise.
Both default array methods decoded 12,058,624 UTF-16 units when sorting 256 strings
of length 4,096.
Their individual charges stayed identical to those for length one.
The following experiment keeps the existing price profile as its control.

## Opt-in sort accounting

The [delivery archive](sort-s1.tar.xz) records the 52 checks at
`8512c274a57133659bdb6e2796956ac1e40bb837`.
Run the [delivery commands](../../README.md#record-native-delivery-controls)
at that revision to reproduce them.
Seven added checks cover the separate [S1 schedule](../../../../spec/registries/native-sort-s1.md).
Only `Program::compile_sort` selects it.
The ordinary catalog retains the original sort prices.
The trial binds execution sources to admission, so retain the matching executable
for any previously created store.

For 256 alternating strings, both methods paid 134,217,728 extra raw units at
one UTF-16 code unit per string and 296,414,609,408 extra at 4,096.
The [independent calculation](../../fixtures/native-sort-s1/README.md)
prices the difference between catalogs.
The native samples also reproduce the earlier absolute charges for the original catalog.
Early and late mismatches pay the same upper bound for pair comparisons.
The VM traces distinguish the actual pairs examined.
The checks cover exact budgets, one-short refusals, nested scratch,
warm and reopened decode checkpoints, and a failed B followed by B-only retry
with A still staged on memory and SQLite.

Eight VM mutations and three guest mutations each failed a previously passing witness.
The VM controls altered the poll stride, decode price or timing, pair price,
initial or tail moves, nested admission and surviving buffer capacity.
Two guest controls incorrectly charged default work for a custom comparator
or an undefined operand.
Calling the right conversion first changed the observable trace from
`01LlRrxyRL` to `01RrLlxyRL`.

The ordinary unlocked Test262 runner used the original harness and the native
evidence pin `380d42b73e4b386bdd4364655ca130b03c3ba735`.
Of 169 strict cases, 49 sort, 21 toSorted and 94 conversion cases passed.
Four resizable-buffer fixtures and one cross-realm case were shared skips.
All 168 cases in the previous selection retained their pass status.
The cross-realm case was outside that selection.
This comparison covers shared language behavior.
It cannot establish delivery prices, lockdown compatibility or full-suite parity.

A disposable build in the archive adds a cancellation signal after the first
1,024 left decode units and reduces the chunk ceiling to 2 MiB.
On memory and SQLite, cancellation discarded the unpublished group.
Submitting the prefix and the cancelled input again published the expected bytes.
In a different run, a nested right decode needed 2,097,156 cumulative scratch bytes.
The Heap refusal preserved the staged prefix and prior committed output.
A replacement B observed the original receiver and trace.
The instrumentation changes the build identity.
These observations establish the fault paths at that ceiling.
End-to-end interruption latency and the production price choice remain open.

The archive includes `reproduce.sh`, test inputs, commands, observations and
digests, with no executable or Test262 checkout.
Extract it outside the checkout and run the script from the repository root at
the recorded revision with `corpus` pointing at the pinned Test262 directory.
The isolated guest controls use the real interpreter, adapter and SQLite crates
in a minimal Cargo workspace.
The unmodified full delivery gate runs in the repository workspace.

### Inherited array assignment failure

The diagnostic `seed_descriptor_probe.rs` in the archive also reproduces a
separate failure at `a2e1d93db` and the S1 revision using ordinary delivery.
After `const x = 'x'; const a = []; a[0] = x;`, the new element is already
read-only before a sort.
Direct strict assignment and a mutating sort then throw.
An array literal containing the same value produces a writable element.
The price fixture uses the existing diagnostic's global properties.
The later integration run below covers the correction.


## Array item attributes and conversion

The native delivery gate at `6eaf1a028da4b5099ac827fc740311cfb219c8e5` passed
56 cases, including four new Array cases.
The extracted archive also verified against the recorded native executables.
The archive includes both original failures, the partial fix, the sparse admission
regression, independent expected bytes, execution logs and reproduction commands.
See the [evidence archive](array-attributes.tar.xz) and [handoff packet](../../fixtures/native-array-item-attributes/README.md).

A direct indexed assignment and a packed push now create an ordinary writable property
even when the value comes from a constant binding.
Replacing a sealed item preserves its destination attributes.
The independent three-input check records 35 bytes before mutation, 82 bytes during
mutation and 35 bytes after reattachment.
Node reproduced all three expected records.
IronHorse matched them in ordinary M3 and the S1 catalog using memory and SQLite.
Each SQLite run closed and reopened after every publication.
Receipts matched across stores within each catalog.
Reintroducing the original creation behavior failed at seed byte 2.
Clearing all destination flags instead failed at mutation byte 42.

The original witness also revealed that typed conversion dropped Array elements
stored under ordinary property names.
An independent five-element example returned `[1,2,3,0,0]`.
The correction observes each index and invokes getters in iterator order.
A sparse source can inherit plain data and convert within the same budget as
the corresponding source with holes.
Separate controls verified the ordinary byte results, exact-budget completion,
one-short rollback and shadowing of an inherited getter.
The semantic and sparse-admission requirements are in the
[Array contract](../../../../spec/nodes/native-array-item-attributes.md) and
[source vectors](../../../../spec/registries/native-array-item-sources.md).

A broad run passed 345 native VM library tests and 48 integration tests in six
suites. The library suite skipped its explicitly selected 100 MiB matrix.
All 42 native workflow tests passed.
The strict Test262 selections covered assignment, array length, sort, toSorted,
seal, freeze, push and typed-array construction from objects.
All 706 strict verdicts matched their comparison runs.
There were 691 passes, ten skips and five existing failures involving destructuring
assignment to a constant binding.
The run used the original harness in the unlocked runner at Test262
`380d42b73e4b386bdd4364655ca130b03c3ba735`.
Review of total work for a short sparse Array with many unrelated named properties
remains open. Old stores retain their original descriptors and require their matching
executable under the trial's build-bound identity.

## Default TypedArray sorting and replay

The [native TypedArray measurements](typed-sort/README.md) cover 44 delivery
cases, eight private replays, and reserve capacity and spend on failure.
Sorting 16 descending Uint32 elements required 120 comparisons and 120 shifts
without an interruption poll in the insertion loop.
Both input orders used the same fuel on both stores.

## Sparse Array conversion work

The [measurement contract](../../../../spec/registries/native-array-sparse-source-work.md)
holds the Array length at two, with one present element and a trailing hole.
The [source, observers and results](sparse-source.tar.gz) cover 64 native delivery
cases at `d3667b604` plus eight existing typed-source length tests.
Adding 512 unrelated named properties to the receiver or its immediate prototype
raised named-slot visits from 53 to 565 **in each of two passes**.
Neither pass charged fuel or polled for interruption.
A fully populated Array skipped both passes.

| Unrelated receiver properties | Named-slot visits per sparse pass | Iterator lookup arena reads after SQLite reopen | Same lookup after warmup |
| ---: | ---: | ---: | ---: |
| 0 | 53 | 6 | 6 |
| 32 | 85 | 79 | 15 |
| 128 | 181 | 271 | 15 |
| 512 | 565 | 1,039 | 15 |

The iterator lookup runs on the fully populated control as well.
The SQLite resident adapter loaded 13 to 15 slot pages during resume, before
the measured operation.
The cold and warm lookup columns describe the VM's property cache.
All constructors in this matrix incurred zero additional VM slot-page loads.
The test-only observer build used the plain schedule identity so catalog inputs
matched. The comparison verifies equal receipts and guest observations.
The archive includes the seed programs, phase counters and logs for
ordinary data, inherited accessors, coercion order and early size refusal.
To check the archived observations, extract it and run
`python3 -B verify.py logs` from its directory.

### Bound the work for each property name

At `98cfd1e68`, the classifier reads a key's stored byte length first.
A name longer than ten bytes cannot spell a canonical Array index.
For a shorter name, the classifier checks its decimal spelling and range
before consulting the reverse symbol table.
This also covers a raw index spelling that conflicts with the reverse mapping.
The [classification experiment](index-name.tar.gz) records the byte counts
at the reverse lookup and UTF-8 validation calls.

| Key | Original bytes submitted to hash / validation | New bytes submitted to hash / validation | Result |
| --- | ---: | ---: | --- |
| `4294967294` | 10 / 10 | 10 / 10 | Largest Array index |
| `4294967295` | 10 / 10 | 0 / 10 | Ordinary property |
| 32,778-byte nonindex name | 32,778 / 32,778 | 0 / 0 | Ordinary property |
| 1 MiB nonindex name | 1,048,576 / 1,048,576 | 0 / 0 | Ordinary property |

The regression covers canonical and noncanonical names, non-ASCII keys,
missing and conflicting IDs, cold and warm property lookup, and restoration
of the same symbol layout.
The trial bounds bytes examined per visited slot. The number of slots visited
still grows with unrelated properties in the guard and both discovery passes.

Eight [iterator accessor controls](source-iterator.tar.gz) matched Node and
IronHorse before and after lockdown. For the locked prototype cases, setup
installs the accessor before lockdown and conversion runs afterward.
Using `Array.prototype.values` itself as a getter produced a TypeError.
A getter that appended a value and returned the intrinsic method ran exactly
once and the conversion included that value.
The [combined catalog requirements](../../../../spec/registries/native-combined-source-work.md)
retain these observations during future accounting changes.

The [native regression archive](index-name-gates.tar.xz) records 69 verified
delivery checks and 103 verified Map checks at `d6eed5c0b`.
The million-entry SQLite fixture hit one row and decoded the selected value
and marker at each tested location. Misses decoded zero entry bodies.
The hit used 1,048 slot reads at both 1,024 and 1,000,000 entries.
The explicit 100 MiB Uint8Array hardening matrix also passed.
A full view and an eight-byte subview over the 100 MiB buffer made zero
indexed reads and interned zero index names, including with an extra
ordinary property on the view.

### Intrinsic installation during a sparse conversion

Names created by `JSON.parse` in the same delivery can still be waiting for
intrinsic installation when the TypedArray constructor checks the source
iterator. The [ordinary M3 experiment](pending-intrinsics.tar.gz) captured
that state after reconstructing from MemoryStore and reopening SQLite.

| New JSON keys | Pending names copied at the iterator check | Dependency records examined | Global-name visits |
| ---: | ---: | ---: | ---: |
| 0 | 0 | 0 | 0 |
| 1 | 1 | 18 | 1 |
| 32 | 32 | 576 | 32 |
| 128 | 128 | 2,304 | 128 |

The installation phase added zero raw fuel and performed zero interruption
polls in each case. JSON parsing incurred its own charges earlier in the
delivery. Ordinary computed property assignment consumed its pending names
before reaching the same check.
The combined profile must account for reachable installation work as well
as the two walks over the source and its prototypes.

### Bounded queries for pending names

The [paired native runs](pending-name-queries.tar.gz) execute the same inputs at
`5e026e852` and `cb701f749`.
For the ordinary M3 symbol layout, the revised installer queries the fixed
dependency and standard-global spellings by ID.
The four JSON cases below ran after both MemoryStore reconstruction and SQLite reopen.

| New JSON keys | Previous name copies | Previous dependency visits | Revised name copies and suffix visits | Fixed dependency queries | Fixed global queries |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 0 | 0 | 0 | 0 | 0 |
| 1 | 1 | 18 | 0 | 18 | 140 |
| 32 | 32 | 576 | 0 | 18 | 140 |
| 128 | 128 | 2,304 | 0 | 18 | 140 |

For each nonempty batch, 70 global queries select incremental candidates and 70
check for missing globals in the active environment.
The earlier implementation also performed the environment check.
These counts measure work inside name selection.
All 22 cases preserved the complete receipt, emitted bytes, iterator choice and
installation floor.
The measured installation still charged zero raw fuel.
Extract the archive and run `python3 -B differential.py .` to verify the logs.

Two accepted snapshot layouts retain the positional lookup.
A duplicate spelling beyond the installation floor can activate a dependency even
when the first occurrence lies below it.
A shared environment can also carry an
existing global property with missing binding history.
The [VM cases](../../../../ironhorse-vm/src/interp/tests.rs) exercise both restores.
The [delivery regression](../../../../../endo/tests/ironhorse_delivery/array_sources.rs)
uses the four original raw receipts to verify rollback at one unit short and
publication at the exact budget on both stores.
A separate mixed-name fixture introduced a short key, 65,536 ASCII characters,
32,768 non-ASCII characters, or one unpaired surrogate.
Each key appeared before or after the names `all` and `map` in the JSON record.
Guest key readback succeeded and all 16 store/case receipts and outputs matched
the earlier revision.

The standard native Test262 runner compared `JSON.parse`, `Promise.all`,
`Set.prototype.union` and `TypedArray.from` with XS on corpus
`380d42b73e4b386bdd4364655ca130b03c3ba735`.
Of the 225 strict cases, 224 passed and one produced a nonprimitive completion
that the comparison runner skips.
This run used the ordinary unlocked language environment.
The [native validation archive](pending-name-validation.tar.xz) includes those
per-case results, the mixed-name scripts and both verified gate manifests at
`5cba1da7f`. All 73 M3 and 103 M4 checks passed.
The allocation audit now follows the ordinary, S1 and T1 sort dispatches to the
actual scratch reservations. All 28 checks in that suite passed.

### Baseline for the combined catalog

The [mixed control](mixed-source-control.tar.gz) runs one unchanged entry under
the ordinary, S1 and T1 catalogs at `cb701f749`.
It sorts eight alternating strings and eight descending Uint32 values, converts
a retained sparse or compact Array, and publishes one 18-byte effect.
Every expected byte and receipt matched across 16 reconstructed memory seeds and
eight reopened SQLite seeds for each catalog.

| Catalog | Whole-delivery raw receipt | Increase over ordinary |
| --- | ---: | ---: |
| Ordinary | 29,154,496 | 0 |
| S1 | 30,727,360 | 1,572,864 |
| T1 | 30,317,760 | 1,163,264 |

The T1 sort itself costs 1,294,336 raw units, including 131,072 already charged
for collection in the ordinary catalog.
These controls give the combined trial a separately checked sort subtotal.

### Combined discovery and sort

The [D1 fixture](../../fixtures/native-combined-discovery/README.md) prices the same
delivery under one catalog for Array sort, TypedArray sort and Array source discovery.
The [archived layout and price calculation](combined-discovery.tar.xz) used the ordinary
engine at `ae72e5900` to enumerate the undeclared-index and compact seed layouts.
The expected receipts were committed at `9ff1e9acf` before the D1 implementation.

| Receiver layout | No extra names, raw | With 512 extra names, raw |
| --- | ---: | ---: |
| One hole | 33,856,704 | 59,022,528 |
| Fully compact | 32,103,616 | 40,492,224 |

On the sparse input, each extra name costs one visit during iterator lookup, one during
eligibility and one during capture.
The compact input pays for the iterator lookup alone.
The [consumer check](../../../../../endo/tests/ironhorse_delivery/combined_discovery.rs)
covers 16 layouts with the names on either the receiver or an intermediate prototype.
Each runs from a reconstructed MemoryStore, a resident SQLite machine and a reopened
SQLite database.
One unit short refused at the same debit on all three, the committed seed survived,
and the exact budget reproduced the predicted receipt and one 18-byte output.
A refused successor forced the successful input through private replay at its original price.
A separate build that skipped the sparse receiver debit published all 18 expected bytes
but charged 33,840,320 raw. The absolute price check caught the missing 16,384.

With 0, 32 and 512 unrelated retained closures, intrinsic linking made six live function
metadata lookups for the full link, one for a pending install and zero after it caught up.
The ordinary conversion still cost 2,674,624 raw on all three store paths.
The [VM tests](../../../../ironhorse-vm/src/interp/tests/intrinsic_identity.rs) also check
canonical aliases and accessor attributes after restore and when a slot has been reused.
These counts cover live function identity. Pending name and binding history, property
installation, ordinary iterator fallback and physical store costs need separate qualification.

The same [evidence archive](combined-discovery.tar.xz) includes the strict Test262
object-source constructor comparison at corpus `380d42b73e4b386bdd4364655ca130b03c3ba735`.
Both catalogs returned normally on 46 files and threw on the same 11.
Two cross-realm cases require a host facility absent from this runner.
Twenty of the 57 executed files used more raw fuel under the combined catalog.
These are differential results in the locked-down delivery environment.
The [native gate records](combined-gate.tar.xz) at `4b82bea3e` verified all 87 M3
delivery checks and all 103 M4 controls, including the million-object Map wake fixture.

## Independent Promise reaction prices

The [worksheet](../../fixtures/native-reaction-work/worksheet.md) was frozen
at `ca7967870` before a separate author ran the VM.
It prices a strict script that attaches a reaction to a fulfilled Promise
and then throws.
The published seed controls a Boolean inside the reaction.
The three-entry catalog executes the same measured artifact on both seeds.

| Published Boolean | Raw at top-level throw | Raw used by reaction | Total raw | Exact whole budget |
| --- | ---: | ---: | ---: | ---: |
| false | 1,717,576 | 1,147,136 | 2,864,712 | 43 |
| true | 1,717,576 | 1,278,208 | 2,995,784 | 45 |

Both stores matched the predicted raw totals with a resident machine and
after reopen.
The true branch executed two additional instructions.
At one unit short each delivery reported the predicted final debit, with
1,717,576 raw units at the previous successful check.
At its exact budget each reached quiescence with zero fuel remaining and no
outbound effects.
An underfunded successor triggered one private replay at the original price.
The committed frontier remained at the seed until publication.
The [native run and phase traces](reaction-price.tar.gz) also show the reaction
frame cost 393,752 raw units and Promise settlement cost 32,488 in both arms.
Nested reactions and resumption of a suspended await still need independent
absolute price calculations.

The [full native gate](reaction-gate.tar.xz) recorded and verified all 57 M3
delivery cases at `c8321ec26`.
All 44 native workflow tests also passed.
The named Promise test uses the frozen script files and prices in normal CI.
The archive retains each case log and its digest alongside the build fingerprint.

### Nested reaction and resumed await

At `6d0fa41b8`, both new delivery checks matched the independent worksheets frozen
at `c9b1e0309`.
The nested script throws after registering a handler that queues a second handler.
The await fixture publishes a suspended guest frame, then calls its resolver in a later
delivery. A separately funded probe reads the value written by that frame and publishes
the byte `7` on both stores.

| Measured delivery | Whole receipt | Exact raw receipt | Last settled raw before one-short refusal |
| --- | ---: | ---: | ---: |
| Nested, false branch | 74 | 4,892,288 | 3,745,152 |
| Nested, true branch | 76 | 5,023,360 | 3,745,152 |
| Resolve a published await | 24 | 1,592,064 | 838,144 |

The [nested worksheet](../../fixtures/native-nested-reaction/worksheet.md) prices the
script and each of its two jobs.
The [resumed-await worksheet](../../fixtures/native-resumed-await/worksheet.md) prices
the resolver script and the resumed frame separately.
At one whole unit short, the nested cases refused during the inner job's settlement and
the await case during settlement of the async function's result.
Resident execution, reopen and private replay reproduced the exact successes.
The [price sensitivity check](async-prices.tar.xz) kept the original one-job control
green while both new checks caught a one-raw-unit increase with identical published bytes
and whole fuel.

## Delivery admission during private replay

The [recovery admission control](../../../../spec/registries/native-recovery-admission-work.md)
compares a staged A, a fuel-refused B, and the resulting private replay of A.
The fixture has one host function, the fixed-tag emitter.
The baseline at `c9b1e0309` inspected every function before starting the guest meter.
At `f5016cfbf` the VM consults an ordered index of registered host-function owners
and checks their live metadata. Creation and restore maintain the index, and collection
removes dead owners without treating them as roots.

| Unrelated retained guest closures | Baseline entries visited per admission | Revised entries visited per admission |
| ---: | ---: | ---: |
| 0 | 704 | 1 |
| 32 | 736 | 1 |
| 512 | 1,216 | 1 |

The [comparison packet](recovery-admission.tar.xz) contains all 18 paired observations
across MemoryStore and reopened SQLite.
A and its replay each used 2,658,448 raw fuel. Private replay recorded 32 dispatches.
B refused at 1,393,944 attempted raw with 1,328,408 last settled.
Only A published, with one byte `41` under tag 7.
A later input read the same marker from the guest heap.
Durable heap geometry and logical recovery spend matched at each closure count.
The independent [VM checks](../../../../ironhorse-vm/tests/fixtures/delivery_host_admission.rs)
also exercise indexed delivery, host row restoration and reuse of a collected slot.
The [verified native gates](async-admission-gate.tar.xz) at `abf8c1b56` cover 91 delivery
checks and 103 Map controls. The VM unit suite passed 371 tests with one ignored.
The 48 workflow checks and the pinned VM Clippy checks also passed.

### Restore and relink work

A second [phase measurement](recovery-restore.tar.xz) at `abf8c1b56` used the same six
inputs and counted what the eager publication reader actually returned when reconstructing
A. Both stores returned these logical image sizes at startup and during private replay.

| Retained closures | Slot pages | Slot bytes | Chunk bytes | Framed side tables | Total bytes |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 13 | 64,140 | 92,402 | 12,417 | 168,959 |
| 32 | 14 | 68,620 | 92,530 | 14,783 | 175,933 |
| 512 | 27 | 135,820 | 94,450 | 48,864 | 279,134 |

The 512-closure seed transferred 110,175 more bytes than the empty seed.
Slot pages accounted for 71,680 of those bytes. The Arrays and Functions sections added
36,447 bytes, and chunk storage added 2,048.
The SQLite reader queried the manifest 19 times for the empty seed and 33 times for
the largest seed.
Startup also reread the framed side tables once to compute the recovery reserve.
The measurements count backend results, without measuring SQLite pager or disk traffic.

Relinking A on this revision made 755 name comparisons; relinking B made 544.
The closure count left the name table almost identical across seeds, so it could not
establish how this cost scales with historical names.
The [relinking contract](../../../../spec/registries/native-recovery-relink-work.md)
varies the name table independently.

### Relinking known names

The [name-table comparison](relink-names.tar.xz) varies the number of unrelated names
on the durable seed at baseline `abf8c1b56` and candidate `41ca1162a`.
Its measured known-name script reads a global and emits byte `40`.
A second script introduces one property name and emits byte `41`.

| Extra names | Baseline historical entries copied during preflight | Baseline name comparisons for four known names | Revised historical entries copied or scanned during known-name lookup |
| ---: | ---: | ---: | ---: |
| 0 | 469 | 681 | 0 |
| 32 | 501 | 713 | 0 |
| 512 | 981 | 1,193 | 0 |

On each positional table the revised known-name script queried the inverse name table
four times. These counts exclude hashing the incoming spellings and the separate
aligned-table equality check.
Introducing a new name used five lookups, followed by the existing table
extension and full rebind. Growth can still copy and scan the historical name table.
For legacy tables with inconsistent or duplicate name positions, the linker searches the
forward table once for the requested spellings and preserves their first positions.
It skips byte-level comparisons with names of unrequested lengths.
A missing spelling can still require a full forward traversal on that path.

The [consumer test](../../../../../endo/tests/ironhorse_delivery/relink_admission.rs)
reopened both stores, rejected the second script at 46 whole fuel, replayed the first
at 2,461,336 raw and accepted the second at 3,084,720 raw.
Publication contained exactly two effects, in the order `40`, `41`.
After reopening, the second script ran again at the same price.

The [native gate packet](relink-gate.tar.xz) at `3c6a8d9c3` records 94 delivery
checks, 103 Map checks and three native hardening checks, including the 100 MiB matrix.
All 200 verdicts verified against their recorded inputs.
The full deterministic-math VM suite passed 1,444 tests with 25 ignored.
The packet also includes all 48 workflow tests and the Rust 1.88 VM Clippy run.

### One frame read on ordinary resume and reset

At `f412319b6`, the ordinary restore returns the length of the encoded small-state
frame it just validated. The adapter uses that length to price the recovery reserve.
It still checks the final publication head and rereads the manifest to check its heap token.
Bootstrap and an acknowledged publication on a resident session read the frame for the
committed head they are pricing.

| Retained closures | Frame bytes saved on each resume or reset | Logical reserve for the committed seed |
| ---: | ---: | ---: |
| 0 | 12,417 | 288,774,408 |
| 32 | 14,783 | 288,788,356 |
| 512 | 48,864 | 288,994,758 |

On each seed, both memory and reopened SQLite returned one frame on resume and one
on abort. The previous reader returned two in each operation.
Private prefix replay used one frame in both builds.
The comparison covers bytes returned by the store interface.

The [paired measurements and reproduction commands](recovery-reserve-reuse.tar.xz)
include both recovery-capacity checks at one unit below, exactly at and one unit above
the reserve. At the exact extended reserve, a fuel-refused B replayed A in 32 dispatches
at 2,658,448 raw units. Publication produced one byte, 41.
A later guest probe read 41 after reopen.
The [public-entry tests](../../../../../endo/tests/ironhorse_recovery_reserve.rs)
also reject an unreadable or inconsistent final manifest and a malformed first frame.
A displaced head stopped private replay before its first heap body read.

### Validation of repeated function bodies

The [baseline trace](retained-body-baseline.tar.gz) at `f412319b6` counted instructions
visited by snapshot validation and by the VM when it restored the function table.
The counts below are per pass. They reproduced during cold open, abort and private replay
on both memory and SQLite.

| Retained closures | Rows with a body | Distinct bytecode ranges | Instructions visited per pass |
| ---: | ---: | ---: | ---: |
| 0 | 0 | 0 | 0 |
| 32 | 32 | 1 | 192 |
| 512 | 512 | 1 | 3,072 |

Each nonempty seed shares the same six-instruction range across distinct closures.
The [trial contract](../../../../spec/registries/native-recovery-admission-work.md#trial-of-repeated-retained-function-body-validation)
requires checking every closure's owner and captures even when a body walk can be reused.
It also calls for a distinct-body control to measure the extra cost when there is little
sharing.

The [paired comparison](retained-body-comparison.tar.gz) at `e06a06685` repeated
these observations on memory and SQLite, during resume, abort and private replay.
Both validation passes now walk each distinct segment, start and length once.
They continue to check every function's owner, capture and range bounds.

| 512-closure seed | Previous instruction visits per pass | Current visits per pass | Keys kept in the auxiliary tree |
| --- | ---: | ---: | ---: |
| All closures share a six-instruction body | 3,072 | 6 | 0 |
| Each closure has a distinct six-instruction body | 3,072 | 3,072 | 511 |

Each nonempty pass keeps its first key inline. Distinct bodies add temporary tree
entries without saving instruction visits in the all-distinct case.
The observer measured visits, entries and logical bytes returned by the store.
Heap allocation bytes and elapsed-time effects remain unmeasured.
Store reads, receipts and rollback outcomes matched the baseline.
After reopening, the first and last of the 512 closures still returned 0 and 511.

### Split publication crash control

The [crash vector](../../../../spec/registries/native-delivery-vectors.md#r1--store-failure-crash-and-reconciliation)
asks whether an observer can detect a deliberately split publication.
The [SQLite test](../../../../../endo/tests/ironhorse_delivery/boundary.rs) at `94cdfd366`
stages A and B through the consumer. A fixture trigger defers the outbox row to a second
transaction. The child signals the parent once the first transaction has committed.
The parent then opens an independent reader and reads the guest marker from a cold VM.

| Durable boundary | Guest marker | Input frontier | Ordered output bytes | Oracle |
| --- | ---: | ---: | --- | --- |
| Original publication | 7 | 1 | Empty | Accepts original tuple |
| Killed after heap/control commit, before outbox commit | 42 | 3 | Empty | Rejects mixed tuple |
| Child released to commit the outbox | 42 | 3 | 41, 42 | Accepts complete tuple |

At the mixed boundary, the committed consumer cursor already covered input 3.
Reopening the database after killing the child reproduced the same tuple.
In the completion arm, the oracle checked the publication proof and the two tagged
outputs against the submitted request. The ordinary atomic writer retains its separate
before-commit and after-commit process controls.

The [gate observations](ordinary-recovery-gates.tar.xz) at `a5d6840dd` recorded and
verified 97 M3 delivery checks, 103 M4 Map checks and all three U1 hardening checks.
The packet also contains the full snapshot suite (751 passed, 22 ignored), the
33 delivery-boundary tests, the 48 workflow tests and the pinned snapshot Clippy run.

### Ordinary iterator method lookup

The [D2 schedule](../../../../spec/registries/native-iterator-lookup-trial.md)
at `4e45b8894` charges 16,384 raw fuel before each ordinary owner and each examined
named slot for two lookups during TypedArray construction from an object.
They select the source's iterator method and the acquired iterator's `next` method.
The [native tests](../../../../../endo/tests/ironhorse_iterator_lookup.rs)
hold the guest's effects fixed while moving methods down a prototype chain or behind
more property names. Inserting 96 visited names costs another 1,572,864 raw units.
Inserting the same names after the first match adds zero.
The tests check exact and one-short fuel, getters, nested calls and the same ordered
effects after cold reopen and private replay on memory and SQLite.
Two [mutation controls](iterator-lookup-controls/README.md) removed only the owner debit
or only the named-slot debit. Each allowed the conversion at a budget of 529 where
the unmodified VM refused it. The guest witness detected both changes.
Three VM witnesses also check the first matching raw slot and stop on interruption or
fuel exhaustion before reading a deliberately unreadable backing record.

The [strict Test262 comparison](iterator-lookup-language/README.md) ran all 59 pinned
numeric and BigInt TypedArray constructor object-argument cases on D1 and D2.
Both returned normally in 46 cases and threw in the same 13 cases.
D2 increased raw fuel for 32 cases. Completion class, output and dispatch count agreed
for every case. The native delivery result exposes only the completion class of a throw.
The test ratchets every passing case.

The [installer probe](iterator-pending-install/README.md) isolates a later phase.
It observed zero fuel and zero delivery polls inside one installation with 0, 1, 32 and
128 new JSON names, including when the acquired iterator was an intrinsic Array iterator.
The installer consumed every pending name in the nonempty cases.
Measuring accepted restored layouts and bounding the physical work of installation remain open.

The [native gate observations](iterator-lookup-gates.tar.xz) at `4e45b8894`
verified 107 delivery checks, 120 Map checks and all three hardening checks.
The native VM library suite passed 377 tests with one ignored, and all 49 workflow tests passed.

### Pending names in a restored iterator conversion

The [replay probe](installer-replay/README.md) checked 12 paired MemoryStore and SQLite
cases. After a zero-fuel successor failed, private reconstruction reproduced the funded
conversion’s name floor, receipts and outputs. On a source miss, 128 new JSON names remained above the floor after
publication and reopen. Acquiring the iterator's `next` advanced the floor by 128.
The [guest control](installer-semantics/README.md) demonstrates why testing `next` alone
cannot justify skipping installation. On an unlocked standalone VM a subsequent
property read emitted 7 without the conversion and 31 with it.

The [paired physical measurements](installer-work/README.md) at `bbc04928f` change
how a restored duplicate-name table with complete global history is handled.
For 128 short names, the revised installer visited the pending interval once, copied zero
name bytes and tried zero positional global bindings.
It still made 2,304 bounded spelling comparisons. The prior path copied 1,920 bytes,
made 2,304 dependency row visits and tried 128 positional globals.
For a 65,536-byte non-ASCII spelling and a lone surrogate, copied name bytes fell from
65,539 to zero. The long spelling was excluded by length before comparison.
The cold native tests cover all 18 trigger spellings, ID exhaustion, and the resulting
property and allocation order. The shared-environment control still repairs missing
global binding history on its existing path.

Both versions still traversed 822 intrinsic roster entries on the nonempty standalone
fixtures. The [locked boot and cold resume probe](installer-semantics/eager/README.md)
found all effective installer spellings below the floor and all applicable globals
already recorded in one committed standalone seed.
The [readiness requirements](../../../../spec/registries/native-iterator-ready-surface.md)
specify what an implementation must check before using that fact to skip work.

The [native gates](pending-name-gates.tar.xz) at `bbc04928f` verified 110 delivery,
120 Map and reclamation, and three hardening verdicts.
The consensus VM library passed 380 tests with one ignored. All 49 workflow tests passed.
The [constructor language checks](iterator-lookup-language/README.md) reproduced
every original D1/D2 receipt in the locked 59-file comparison and all 738 file records
in the separate XS-oracle constructor subtree.

## Prepared iterator construction

The [independent qualification](ready-qualification/README.md) compared 24 cold memory
and SQLite cases, including a failed successor, private replay and a later cold read.
The prepared standalone path saved 822 installer roster visits and 140 global queries
per nonempty iterator conversion while preserving the existing guest checks and receipts.
At `541e3efac` each cold attachment derived the proof once.
An intermediate build also derived it for a temporary reference machine.
The disabled shortcut restored the physical work, and the unconditional shortcut changed
the later guest result on an unlocked machine.
The accepted duplicate and partial histories used the full installer.
The [capacity controls](ready-qualification/capacity-refusal/README.md) interrupted a
required installation at real slot and chunk limits. Retrying from the checkpoint at
exact fuel produced byte-identical successor snapshots.

The [native gate archive](prepared-and-chunk-gates.tar.xz) records 114 delivery,
129 Map and reclamation, and three hardening verdicts at `61e0af390`.
All 391 enabled consensus VM library tests, 754 snapshot tests and 160 SQLite tests passed.
The focused strict Test262 run repeated 46 normal completions and the 13 previously
classified throws on both delivery schedules.
The archive includes the release million-entry Map observations.

The [evaluator restore follow-up](evaluator-restore/README.md) brought the delivery
gate to 116 checks. In a separate paired native run, all 24 empty tables skipped the
temporary reference machine, while nine nonempty tables retained their reference builds.
