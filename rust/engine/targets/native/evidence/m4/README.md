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
