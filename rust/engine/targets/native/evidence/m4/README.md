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

The [combined native run](../m3/README.md#current-native-integration-run) verified 41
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
