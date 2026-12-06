# Selective wake evidence

The [negative controls](red/README.md) show eager work in the M3 trial.
The earlier [indexed control](../README.md#map-controls) selects a row but decodes adjacent
marker bodies in the same slot page.

A fresh GPT-6.2 Sol check writer received only the assigned [packet](packet.sha256) and a
request for a numeric pilot oracle, budgets and sensitivity checks.
The task used a separate context with a shared filesystem.
The [original submission](independent/pilot.py) and its [digest](independent/first.sha256)
precede production edits.
Its synthetic self-test checks the evaluator, without measuring an engine.
The target still needs measured events, adverse controls, review and adjudication.
Keep physical and logical counters distinct.
A single SQL result row cannot establish a bound on SQLite page visits.

References to pin authority or pin recovery below describe the scope of the historical
trials. External object-handle IDs, pin publication and their crash-recovery protocol
belong to the consumer or OCapN. The current engine qualification covers retained
guest reference identity and reachability across restart, exact tracing, stored record
integrity and verification from committed state through ordinary consumer scheduling.

From this directory check the original submission and input hashes.

```sh
(cd independent && shasum -a 256 -c first.sha256 && python3 pilot.py self-test)
(cd ../../../../spec && shasum -a 256 -c ../targets/native/evidence/m4/packet.sha256)
```

## Native SQLite numeric trial

Run [the fixture driver and checker](../../map/RUN.md) with a fresh secret, `--create`
and `check --matrix`.
The [observations](numeric.tar.gz) include the two closed seed hashes, executable SHA-256,
build command and effective limits in `configuration.json`, all 14 child outcomes and
process measurements, the 12 candidate traces and the complete verdict in `verdict2.log`.
The oracle secret stays outside the evidence.
A rerun with a fresh secret exercises different marker assignments and random probes.
The independent author revised the checker before measurement to check matrix completeness,
retain measured process RSS as descriptive and require a consistent selected identity.
The [submission digests](../../map/SHA256SUMS) pin this second version.
The earlier version above remains available for comparison.

The driver makes a strict, locked-down guest allocate a native Map and distinct objects.
It substitutes independently chosen Number markers in the initial checkpoint before commit,
checks the stored image, closes the legacy store and converts a disposable clone offline.
This covers lookup on a validated store with a synthetic seed.
It does not demonstrate guest insertion of a million independent marker numbers.
The trial accepts ordinary eligible v38 seeds only, under a separate M4T1 discriminator.
The historical and M3T1 publication readers remain separate.

| Per process, both sizes | Count | Logical searches | Rows returned | Direct slot reads | Unrelated marker bodies observed |
| --- | ---: | ---: | ---: | ---: | ---: |
| First, middle, last and random hit | 8 | 1 | 1 | 1,036 | 0 |
| Gap and outside miss | 4 | 1 | 0 | 1,034 | 0 |
| Arithmetic control | 2 | 0 | 0 | 1,034 | 0 |

All 12 candidate results matched the oracle.
Both arithmetic controls returned 42.
All 14 processes read the same set of 1,034 slots at startup.
Each hit added just the selected instance and marker property.
Instrumented Map and direct-slot statements reported zero full-scan steps.
No full slot page or instrumented collection update appeared.
These observations cover the isolated guest call on a fresh clone.

**All 12 candidates failed the frozen root limits.**
The checker counted 1,036 visits, 1,069 events, 33 metadata rows and 4,401,233 charged bytes
against limits of 16, 32, 32 and 65,536 respectively.
One of the 1,034 startup slots represents the Map owner and counts as collection work.
The other 1,033 count at 4 KiB each, with 12,139 section bytes and 157,926 extent bytes.
This is an adapter charge.
It cannot establish physical SQLite page traffic.
Review of the initial run traced 697 cold slots to native-name owner validation.
The runtime fetched the same 64 KiB extent twice for allocation boundaries and payload checks.

Keep the limits unchanged.
The matrix also lacks the adverse arms, and physical pager, WAL, close, cached accesses,
allocation history, and actual publication work still need independent coverage.
Retest unrelated ordinary objects, free and dirty histories, mixed layouts and equivalent
memory operations before claiming bounded work.
The separate `--m4` gate checks individual Rust tests.
It cannot qualify the numeric matrix, durable publication, pins or the full Map surface.

## Correctness and regression gates

The [four captured gates](controls.tar.gz) at `a6b0e7d0e` include the two subsequent
test-only refinements to the indexed header control and registry line wrapping.
Each observation records the actual file hashes, executable, features and test identities.
Run and verify passed for 15 Map controls, 30 delivery cases, three hardening pilot cases
and two inherited smoke cases using the commands in [the roadmap](../../../../ROADMAP.md).
The indexed controls include writer and checkpoint pairing, retry, marker corruption,
identity keys, iteration, entry replacement, insertion and owner retirement.
The standalone snapshot suite passed 732 tests with 22 ignored, including doctests.
The SQLite package passed 142 with seven ignored.
The default VM library and GC registry passed 363 with one ignored.
All 27 native workflow tests passed.
These counts overlap the named gates.

## Indexed publication

At `5b028d7d7` the [captured observations](indexed-publication.tar.gz) verify 32 named
`--m4` controls and all 30 `--m3` controls.
The former include the [14 individual process results](indexed-wake.jsonl).
To reproduce just the process matrix, use the same native dependencies as M3 and run
from the repository root.

```sh
RUST_MIN_STACK=33554432 cargo +1.91.1 test --release --locked --offline -p endo \
  --features native-delivery --test ironhorse_indexed_wake -- \
  --exact indexed_wake_matrix --ignored --show-output
```

Use the opt-in M4P1 create or existing-only open path on a private original path.
The owner holds an exclusive SQLite connection until close.
M3T1 and M4T1 readers cannot take over an indexed publication history.
The disposable program's strict initializer, native catalog, build-sensitive schedule,
limits and profile must match on resume.
Keep the original binary and store together.
Roll back a trial by discarding the disposable history and selecting the prior pair.
No migration of committed inputs between these profiles is supported.

The initializer builds the native Map and marker objects with actual guest code.
The parent checks each closed fixture's keys, ordinal order, marker values and distinct
body slots using the independent wrapping arithmetic of the earlier eager control.
It launches a separate process per input with a complete copy of the closed SQLite file set.
The catalog contains fixed inputs, including one deterministic sample.
The independently keyed, post-seed sampling experiment above remains a separate control.
The child publishes and reads exactly the selected batch by committed identity.
The parent compares the authorized bytes with its own marker sequence, classifies every
direct slot fault by fixture membership and checks the paired fuel and slot counts.

| Case at each scale | Rows | Marker slots | Direct slot reads | Raw 16.16 debit |
| --- | ---: | ---: | ---: | ---: |
| First, middle, last, sample | 1 | 2 | 1,043 | 5,754,824 |
| Gap and outside | 0 | 0 | 1,041 | 3,509,880 |
| Arithmetic | 0 | 0 | 1,036 | 607,512 |

The traced statements reported zero scan steps, Map writes and unrelated body reads.
A marker output can append heap slots.
The first integration assertion that no page could transfer failed at page 20.
The verified sparse checkpoint preserves its opaque prior tail and uses per-slot reference
projections to compute the new page summary.
The revised test permits just that identified final page once and its matching projection.
It records 2,660 bytes plus 133 projection rows at 1,024 entries and 100 bytes plus five
projection rows at a million entries.
Arithmetic transfers neither.
A separate slot fault still fails the body check if it reads an unrelated object.
The initial fixture auditor also needed to accept native Integer markers and copy any
remaining SQLite recovery sidecars after closing its read handle.

The paired small controls compare the resident and restarted receipts for failed B,
private reconstruction, retry, explicit abort, FIFO jobs and ordered output.
Independent store injections cover bootstrap interruption and missing or altered effects
or proof during reconciliation.
The separate process exit test stops immediately before publication or after it returns.
A process kill inside the SQL transaction and post-COMMIT before acknowledgement remains
a separate test.

The scale results establish behavior for this bounded fixture on the traced adapter paths.
They do not clear the earlier root failures.
Startup still reads over a thousand slots.
The trace starts after connection open, before VM attach, and ends immediately before
connection close.
Measured time includes close.
Full physical pager and WAL observations, adversarial work controls, large edited histories,
independent absolute metering, pin authority and exact maintenance remain open.
The latest standalone runs passed 21 Endo delivery tests, 146 SQLite tests with seven
ignored, and 31 Python workflow tests.

## Number edit model

The [combined native run](../m3/README.md#earlier-native-integration-run) verified 41
Map controls at `f1d1e936c`.
The same 14 cold probes still cover selective Number reads through M4P1 publication.
Nine additional checks exercise the
[isolated Number edit model](../../../../spec/registries/native-map-overlay-harness.md)
over an immutable in-memory source.

The original seven checks at `b88fe77e0` passed against the first implementation,
whose source SHA-256 was `13bce32e441ae2b3fa6cfac6d631cdc0d85c3579c27c6b7c52aeba7ab66de3d3`.
After review the test source uses separate ordered and key indexes for lookups.
The added cases reject malformed stored Number representations and inconsistent live
counts, and check a clear that would exceed retained history after another owner's append.
The staged changes survive rejection and replaying the prefix reproduces the same deltas.

These nine checks exercise a Rust model.
They do not execute guest edits through a SQLite writer or demonstrate million-row edits,
durable cursor identity, physical work limits, pin recovery or exact durable collection.

## Mutable Number publication

The [combined run](point-publication.tar.gz) at
`bb209a861a073da146357e597e7d27f40f56105e` follows the
[point publication packet](../../../../spec/registries/native-map-point-publication.md)
at `fc9ccc2bc` and the [integrated review](../../../../spec/registries/native-map-review.md#integrated-review-findings).
The archive carries input digests, feature sets, exact commands, executable hashes and logs.
It includes 40 delivery, 57 Map and 81 literal verdicts plus 35 Python workflow tests.
Recreate the binaries with the [native gate](../../README.md) at the recorded revision.
The archive omits executables.

The consumer ran the same strict catalog against the resident and SQLite stores.
A replaced an entry, deleted another, appended a third and emitted 3, 42, 44.
B cleared the Map, inserted a new value and emitted 1, 71.
One credit short, B left only A staged and neither batch visible.
Resubmitting B alone at its exact measured budget published both effects once.
The controls also covered explicit abort, failed writes, lost acknowledgement and process
exit inside the writer on each side of commit.
The separate M3 kill controls still run through the original consumer profile.

Each SQLite arm started from one offline seed and opened a fresh process for each operation
in sequence. The parent checked selected stored slots, ordinals, retained totals and generation
after each close. These are instrumented adapter counts.

| Guest operation | Map rows read | Entries written | Header writes | Map bytes written | Direct slot reads | Raw charge at 1,024 / 1,000,000 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Replace | 1 | 1 | 0 | 65 | 1,041 | 3,296,926 / 3,296,926 |
| Delete | 1 | 1 | 1 | 56 | 1,044 | 2,690,689 / 2,690,689 |
| Insert | 0 | 1 | 1 | 97 | 1,047 | 3,313,330 / 3,313,330 |
| Clear | 0 | 0 | 1 | 32 | 1,050 | 2,895,480 / 10,887,288 |
| Reuse a cleared key | 0 | 1 | 1 | 97 | 1,053 | 3,313,330 / 3,313,330 |

The byte column counts 65 per put, 24 per delete locator and 32 per changed header.
The separate retained-total record changed once on deletion, insertion and reuse.
These counts exclude SQLite index pages, heap records, proof, outbox and WAL bytes.
All ten probes recorded zero ordered reads, neighbor projections, tracing rows and
instrumented full-scan steps.
Clear's physical entry count stays zero while its logical charge rises by eight raw units
per additional live entry.

This disposable profile supports Number keys and undefined, null, Boolean or Number values.
Unsupported indexed operations refuse the delivery.
Retain the original M4P1 executable for reading its exact tuple.
Use a fresh history when changing profiles. There is no migration or dependency change.
The new consumer checks share the implementation workspace and remain provisional.
Complete physical accounting, independent prices, startup budgets, live iterators,
reference lifetime, pin recovery, reclamation and exact collection remain open.

## Live Number Map iterators

The [M4C1 packet](../../../../spec/registries/native-map-cursor-publication.md)
and [seven paired guest checks](../../fixtures/native-map-cursor/README.md)
were recorded at `16f34d332`.
The implementation at `a766d71de` uses the same indexed delivery boundary, with a
distinct catalog profile, store signature and SQLite application ID.
The [verified run](cursor-evidence.tar.gz) at
`1c7bc2baa5120639bd31e63a2f8c91b4731f98e9` includes 43 M3 delivery,
83 M4 Map and 81 M5 literal checks, plus 36 Python workflow tests.
It includes logs, input and executable digests, commands and observed build features.
Reproduce each gate at that revision using the [native instructions](../../README.md).
The supplemental logs record 745 passing snapshot tests and 22 ignored, 380 passing VM
checks and one ignored, and 54 passing Endo checks. The last two runs preceded the
snapshot-only test follow-up. They overlap the named gate cases.
The snapshot error inventory now recognizes the existing mutable Map error helper.
All eleven previously uncovered labels have direct tests, with no new exceptions.

The new native path supports keys, values, entries, default iteration and implicit
iteration over one selected Map with Number keys and primitive values.
Held results and entry pairs retain identity across close and reopen.
The paired tests matched all submitted inputs and receipts, including a one-short
second input, private reconstruction and retry of that input alone.
Other checks cover helper closure in a promise job, a storage fault, a lost publication
reply, private writer loss, an ordinal above 32 bits and a guest-changed prototype.
The [first prototype run](red/cursor-prototype.txt) reproduced a valid committed
iterator that the reader rejected. The restore check now uses typed internal state
and rejects owners with incompatible built-in state.
The shared row schema, portable format and prior release fingerprints are unchanged.
Legacy readers reject the new trial, even on a history with no iterator rows.

Each cell below reports the same counts for 1,024 and 1,000,000 initial entries.
The release test opened a new writer process for each step at each size.
Counts include resume, publication and the proof read.

| Step | Key queries | Ordered queries | Full Map rows read | Entries written | Direct slot reads |
| --- | ---: | ---: | ---: | ---: | ---: |
| Create two iterators | 0 | 0 | 0 | 0 | 1,041 |
| First step on each | 0 | 2 | 2 | 0 | 1,051 |
| Delete 512 entries and advance one iterator | 512 | 1,025 | 513 | 512 | 1,054 |
| Advance the other across the committed gap | 0 | 1 | 1 | 0 | 1,057 |
| Clear and insert one entry | 0 | 0 | 0 | 1 | 1,057 |
| Advance after clear and observe exhaustion | 0 | 1 | 1 | 0 | 1,063 |
| Observe done twice more | 0 | 0 | 0 | 0 | 1,066 |

The 1,025 ordered queries include two ordinal-only projections per deletion.
No instrumented query recorded a full-scan step.
Raw receipts matched across sizes except for eight additional raw units per extra
live entry at clear. The 512 deletions leave the same size difference as at seed.
A single row returned by SQLite does not bound physical page reads, WAL traffic,
startup allocations or total work.
This cursor profile excludes identity keys and reference values.
Independent qualification, forEach, upsert, pins, exact tracing and reclamation remain open.

## Object keys and values

The [reference profile](../../../../spec/registries/native-map-reference-publication.md)
adds object keys and values to the selected Map without changing the historical readers.
The [six independent guest cases](../../fixtures/native-map-reference/README.md)
matched across the resident and SQLite histories, including the underfunded second
delivery and its exact retry.
A separate Node run reproduced the uninterrupted guest sequences and the read after
omitting the aborted input. That check covers only the JavaScript expectations.

The [provisional archive](reference-evidence.tar.gz) captures the gates at
`fea9bf163aa2afa2838b3fcb6c7dc74557c7fecd`.
It contains the verified 45 delivery, 103 Map and 81 literal admission checks,
their source and executable digests, raw logs and 37 workflow tests.
Use the [native instructions](../../README.md) at that revision to rerun them.
The Map gate includes 20 additional controls.
One confirms that a new object reused a slot that had held a deleted property.
It tests a Proxy, its target and the global object as distinct keys through rollback,
publication and reopen.
Another damages the kind projection for a selected value.
The failed delivery leaves the durable cursor unchanged.
Repairing the projection lets the retry select the same entry.

The [release fixture](../../../../../endo/tests/ironhorse_reference_wake.rs) seeded each
Map with distinct ordinary keys and values. Each key had the same property and value.
The parent audited the closed database and mapped every slot to its entry and role.
Each probe ran in a fresh writer process.
The edit changed a marker through the Map. A separate process read that marker via
a saved ordinary alias without searching the Map.
Both scales produced the same direct counts and guest charges.

| Probe at 1,024 and 1,000,000 entries | Map rows | Kind checks | Direct slot reads | Raw charge |
| --- | ---: | ---: | ---: | ---: |
| First, middle, last or sample | 1 | 2 | 1,048 | 5,836,753 |
| Fresh same-shaped key | 0 | 0 | 1,046 | 3,953,049 |
| Idle arithmetic | 0 | 0 | 1,041 | 607,512 |
| Change selected marker | 1 | 2 | 1,048 | 6,426,577 |
| Read updated marker through alias | 0 | 0 | 1,051 | 5,427,144 |

Each hit read the selected instance and its marker property.
No probe decoded an unrelated entry body or recorded a Map write, trace or full-scan step.
A publication that appended slots also transferred a partial tail page.
Editing the marker transferred its 5,120-byte page as well.
The fixture checks the page numbers, lengths and reference projections separately.

The access trace starts after SQLite open.
The idle probe still exceeds the original startup limits.
These results leave physical reads, WAL, allocations, peak memory, adverse histories
and exact collection open.
The profile excludes collection and reuse of collected instance identities.

## Guest object identity after cold reopen

At `5341339f1`, the [guest-root tests](../../../../../endo/tests/ironhorse_reference_wake.rs)
ran on SQLite with 1,024 and 1,000,000 entries.
Guest code looked up an object, assigned it to a global and emitted a success byte only
if it was strictly equal to the independently retained alias.
At each size this delivery used one key lookup and returned one Map row.
The consumer published, checked the recorded output, and closed the store.

A fresh attachment reopened the same head.
The next input read the saved global, checked strict equality again and emitted the
expected four-byte object marker. The committed batch carried that marker at tag 7.
The trace recorded zero key reads, ordered reads, returned Map rows and full scan steps
during the follow-up. These counters cover the indexed Map operations.
The [startup measurements](#logical-wake-attribution) track the other work of attachment.

At `09611392d` the [native verification logs](../m3/retained-body-and-map-gates.tar.xz)
record all 105 Map checks, 99 delivery checks and three hardening checks passing.

## Exact collection on a reopened M4T1 Map

The [historical SQLite control](https://github.com/endojs/endo-but-for-bots/blob/c3475cbfc9c656295c4b435eaec533dd2cc6f82f/rust/endo/ironhorse-store-sqlite/tests/trial_map_session.rs)
at `7825a3c57` gives a Map one object key and replaces its object value with another
having the same properties.
Only the Map retains the key and replacement strongly.
After checkpoint and cold reopen, the store reports zero Map rows traced before collection
and one during collection.
The weak reference to the old value clears.
The surviving weak references resolve to the key and value returned by ordinary iteration,
and their marker properties survive.
An uninterrupted resident VM produces the same guest observations.

Both machines have pending cleanup and an empty guest callback log immediately after
collection. Explicit notification appends the old registration's held marker once.
This control exercises the M4T1 indexed store.
Exact collection of the later mutable M4R1 format remains open.

The [independent controls](current-edge-controls.tar.gz) each omit one indexed edge
visit in a disposable native debug build.
Omitting the key visit clears the live key's weak reference.
Omitting the value visit clears the live value's weak reference and makes notification
run the current registration as well as the old one.
The unchanged test rejects both results.
All 106 [native Map checks](collection-gate.tar.xz) passed at `7190c8084`.

## Marking the mutable Map after publication

The [17-case mark trial](clean-mark.tar.xz) at `a3c9c2f56` compared the ordinary
resident collector with an observation build of M4R1 on memory and SQLite.
Both durable stores retained the physically present row from before a clear.
The current generation contained three rows. Two of them shared a value.
With the Map rooted, the pass marked exactly five of the ten named target objects.
Dropping the global Map reference left all ten targets unmarked despite the live
directory record. All ten WeakRef wrappers remained reachable in both histories.
The [fixture and checker](../../map/mark/README.md) resolve the identities using the
committed predecessor and current rows, globals and weak bindings.

| Clean SQLite attachment | Map rows returned | Ordered lookups | Slot kind reads | Ordinary slot records read |
| --- | ---: | ---: | ---: | ---: |
| Map rooted | 3 | 4 | 4 | 2,176 |
| Map dropped | 0 | 0 | 0 | 2,169 |

The fourth rooted lookup found the end of the current generation.
The mark pass still follows the other VM roots when the indexed owner is unreachable.
The SQLite repetitions each opened a separate copy of the same closed database.
The memory runs covered both the just-published attachment and a reattachment.
Each successful durable observation preserved the committed head, frontier, effects,
heap, weak bindings and fuel. The existing maintenance entry points still refused
collection on those M4R1 sessions.

Omitting key or value visits, following a retired row, rooting the directory, and
substituting the old same-shaped value all failed the independent exact-mark oracle.
A store error after one returned row produced no mark result.
Retrying on an untouched copy produced the original marked set.

The [VM ephemeron control](ephemeron-mark.tar.gz) adds two rooted WeakMaps.
When the indexed Map made A reachable, the entries A → B and B → C kept both B and C
alive. A separate unreachable key D did not keep its value alive.
Stopping the collector after one ephemeron round lost C. This control used a VM
test source for the indexed rows. The durable experiment above exercised actual stores.

These observations establish clean-boundary marking on the named graph.
The [collection publication contract](../../../../spec/registries/native-collection-publication.md)
covers the next step, including weak transitions, retired owner slots and atomic recovery.

## Logical wake attribution

The [paired release experiment](../../map/startup/README.md) used the runner from
`0d24d6084` and disposable copies of `4b435848d`.
The [archive](startup.tar.xz) contains both Cargo reports, raw logs, hashes and the
summary derived by the previously frozen checker.
All 16 instrumented cases reproduced every original field except elapsed times.
The original gate and the additional logical ledger agreed at both scales.
The observations below cover the original adapter counters from attachment through proof.
The two scales had identical byte totals in each row.

| Operation | Attach | Deliver | Publish |
| --- | ---: | ---: | ---: |
| Idle arithmetic | 164,264 | 0 | 0 |
| Hit | 164,264 | 53,981 | 3,596 |
| Miss | 164,264 | 53,864 | 3,596 |
| Edit selected marker | 164,264 | 53,981 | 10,260 |
| Read alias after edit | 191,346 | 140 | 3,680 |

Attachment accounts for all 1,041 idle slot transfers.
Native-name owner checks read 697, prototype chains read 235 and globals read 78.
The remaining 31 came from snapshot adoption, final checks and other restore work.
The native-name boundary walk and the subsequent length checks each fetched extent
zero, adding 131,072 bytes to the 20,820 slot bytes, 12,340 section bytes and 32 header bytes.
Shared-machine reconstruction also visited 54,807 property-chain nodes and appended
5,291 chunks.
These are logical events and can overlap the work represented by the byte totals.

Each first lookup, including a miss, visited 5,292 chunk blocks during delivery and
transferred extent one twice.
A change that defers scanning until the first allocation could pass an idle-only check.
Vary chunk history separately and measure attachment, first use and publication together.
The fixture holds ordinary heap history fixed as Map cardinality grows.

The event vector itself reserved 14,680,064 bytes per observed probe.
The disposable observer cannot establish production peak memory.
Physical pager and WAL traffic, allocator use, crash recovery and the original limits in
the [startup plan](../../../../spec/registries/native-wake-startup.md) remain open.

## SQLite pager and file requests

The [paired run](sqlite-pager.tar.xz) measures SQLite work from opening each connection
through closing its exclusive writer. The [reproduction instructions](../../map/pager/README.md)
identify the pinned engine, bundled SQLite and the events counted.
Both native builds produced identical guest outputs, fuel and logical Map counters across
all 16 cases. The checker reconciled 65,979 ordered observation records, including work
on temporary pagers released before connection close.

Each column shows the 1,024-entry result followed by the 1,000,000-entry result.
Cache misses span open through close. The delivery column isolates the guest operation.
The last column counts requested bytes at the SQLite file interface during close.

| Guest operation | Total pager misses | Delivery pager misses | Main database bytes written at close |
| --- | ---: | ---: | ---: |
| Idle arithmetic | 47 / 54 | 0 / 0 | 8,192 / 8,192 |
| Look up the first key | 59 / 70 | 5 / 8 | 73,728 / 73,728 |
| Look up an absent key | 56 / 65 | 2 / 3 | 73,728 / 73,728 |
| Edit the selected object's marker | 64 / 79 | 5 / 9 | 81,920 / 90,112 |
| Read its alias after reopening the edit | 55 / 64 | 0 / 1 | 69,632 / 69,632 |

Attachment alone incurred 28 and 32 misses at the two sizes.
After the first-key lookup, close requested 73,728 bytes of WAL reads and the same
number of main-database write bytes at either size, with zero close-time increments
of the SQLite pager write counter.
The parent audited and copied each seed before the fresh writer attached, so the
operating system could serve requests from its cache.
The experiment leaves storage-device I/O, memory-mapped accesses, allocations and
recovery from an interrupted publication unmeasured. The wake ceilings remain open.

## Prior chunk history at fixed payload size

The [native arena experiment](chunk-history/README.md) at `bbc04928f` used the same
eight-byte payload and two eight-byte appends on 1, 16 and 128 MiB backing histories.
Dense and sparse layouts have the same byte length and different numbers of headers.
On the 128 MiB dense layout the first append fetched 134,283,264 bytes through 2,049
backing requests, including the tail read after rebuilding the free-space index.
The sparse layout made three requests. The second append made zero in both.
A cold direct read of the selected payload required one extent at every size.
Clean dirty-list export on the largest layout still examined all 2,048 directory entries.
The probe measures the VM arena and its backing interface with a resident oracle.
Complete SQLite publication, allocator traffic and device I/O remain separate.
The [startup criteria](../../../../spec/registries/native-wake-startup.md#first-allocation-after-a-cold-wake)
cover qualification of a successor allocator lookup.

## Cold allocation and sparse dirty export

The [native publication fixtures](chunk-summary/README.md) at `61e0af390` compare a
valid empty free-list summary with four independent fallback cases on closed SQLite stores.
With the same 64 historical strings, a cold delivery read 223,858 logical chunk bytes
with the summary and 4,418,162 bytes on each fallback.
Both stores reproduced the same staged effects, publication and later read after replay.
The [arena observation](chunk-history/aligned-append/README.md) isolates the adjacent
tail read on an extent-aligned append.
At 128 MiB an admitted empty summary produced zero backing reads on either layout.
A missing summary still required 2,048 discovery reads on the dense layout.
Across those four layouts clean dirty export visited zero entries and an edited extent
visited one. Contiguous placeholder allocation and physical storage traffic have separate
qualification criteria.

The [mixed free-space fixtures](chunk-free-spans/README.md) establish a separate baseline.
Even with one near or far fitting hole, preflight visited all 4,096 headers in the dense
128 MiB layout. The [native process observations](chunk-residency/README.md) separate
allocator ownership, vector capacity, logical residency and process peak resident memory.

The [native gate archive](../m3/prepared-and-chunk-gates.tar.xz) includes a fresh release
run of the million-entry reference Map at `61e0af390`.
Each hit selected one Map row and only the requested instance and marker at both scales.
A miss visited zero value bodies and took 1,046 direct slot reads at either scale.
The idle control still took 1,041 direct slot reads.

## Sparse backing on native wake

At `29a8e179f` the same small append used 196,608 allocator-reported chunk bytes at
1, 16 and 128 MiB of prior history.
The measured bound includes a separate allowance for transient work and metadata.
The [physical comparison](chunk-sparse/README.md) gives the frozen limits, dense control,
allocator measurements, refault and eviction results.
The [published buffer fixture](chunk-sparse/publication.md) covers an eight-byte update,
rollback, private replay and reopen on both stores.
The 100 MiB case completes within the existing publication quota.
The million-entry object Map matrix still selects one Map row per hit, with 1,041 direct
slot reads for idle attachment.
Selecting a reusable chunk in a nonempty free list remains a separate startup cost.
