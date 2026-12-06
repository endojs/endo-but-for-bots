# M0 paired native SQLite baseline

IronHorse at `372e6adc087e4ca66700caa6380001a5b6cffc73` halted with `HeapExhausted`
on both 100 MiB direct native hardening fixtures, at 988,263 computrons each.
PigIron at `dbd6718610027970153de150d02a3b7837992dfc` published both and passed
fresh-process state verification.
The 1 MiB versions succeeded in both engines.

## Build identity and fixture boundary

| Item | Identity |
| --- | --- |
| IronHorse engine tree | `6be7110418f9b246fae52cf82db151b702b4f473` |
| IronHorse SQLite adapter tree | `2d046802ca56ffef3e87aa7f5d7bde74303e442c` |
| IronHorse persistent machine adapter blob | `58b28390a5ba0ec00b5eeec7f5eaf830b0ad61bc` |
| PigIron source tree | `cd6aa8b7b655b827af0e51dafcecc6b0f553ed5b` |
| Paired standalone Cargo lock SHA-256 | `919b0729f6879d46015067e841ba947281c91612a17e9313a60b0b7fbba28597` |
| Paired executable SHA-256 | `6adba828e7a8a4d1e6c94076ab1d78b12269d3dae700b292717cf49e9ef0d1af` |
| Compiler and host OS | Rust 1.91.1 (`ed61e7d7e`), arm64 macOS 26.6.2 (25G83) |
| SQLite | 3.45.0, bundled via rusqlite 0.31.0, WAL, `synchronous=FULL` |

The December 6, 2026 run used the historical `engine-trials/sqlite-performance` driver,
manifest template and lock unchanged.
The manifest's path substitutions point to the PigIron archive and current IronHorse checkout.
The build used `cargo +1.91.1 build --release --offline --locked -j2` and a separate target
directory.
PigIron used Script profile 69 and SQLite layout 6, with `native-sqlite`,
`native-finalization` and `conformance-cli`.
IronHorse used the lazy SQLite store at schema 38, `ironhorse-meter-10` and
`consensus` software math.
The paired driver gave PigIron one billion fuel credits per delivery and IronHorse one billion
steps and one billion computrons, with 1,024-computron meter checks, one million slots and
256 MiB chunks.
The two engines' meter units are independent.

Each sample opens a copy of a closed seed DB in a fresh child.
Seeding, copying the seed and a subsequent separate reopen verifier have their own phase
boundaries.
The host page cache is warm.
Other builds and tests ran concurrently, so wall times describe the observed run under load.
The workload uses two full-length views on the same buffer, a marker per 4 KiB page,
and a nested object for the expando case.
After publication the verifier checks non-extensibility, selected byte markers, a write visible
through the alias and, where present, frozen expando objects.

## Direct native hardening results

Timing columns are milliseconds.
Dispatch is p50 for completing samples and elapsed time to halt for the first failure.
The session includes native open, delivery, publication and close and excludes process launch.
The upper session number is the observed maximum of the small sample.

| Fixture | Engine | Successful sessions | Dispatch | Session p50 / max | Delivery charge | PigIron reads / writes |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 1 MiB pure | PigIron | 8 | 4.05 | 7.02 / 9.98 | 29 | 59 / 1 |
| 1 MiB pure | IronHorse | 8 | 547.79 | 668.49 / 736.92 | 795,746 | — |
| 1 MiB expando | PigIron | 8 | 4.30 | 7.08 / 10.72 | 40 | 107 / 9 |
| 1 MiB expando | IronHorse | 8 | 561.35 | 682.66 / 884.75 | 795,751 | — |
| 100 MiB pure | PigIron | 9 | 4.37 | 7.15 / 9.67 | 29 | 59 / 1 |
| 100 MiB pure | IronHorse | 0 | 490.33 to halt | — | 988,263 | — |
| 100 MiB expando | PigIron | 9 | 5.23 | 8.48 / 8.79 | 40 | 107 / 9 |
| 100 MiB expando | IronHorse | 0 | 480.03 to halt | — | 988,263 | — |

The driver blocked further attempts in a case after its first failure.
The 100 MiB PigIron row for each shape combines the initial successful observation and eight
engine-only follow-up samples.
PigIron counts adapter record operations within dispatch, including cache-served reads.
The closed 100 MiB seed files contained 121,233,408 bytes for PigIron pure, 120,070,144 for
PigIron expando and 105,795,584 for either IronHorse case.
The first IronHorse runs logged no publication phase.
A separate repeat for each shape reopened the failed child database read-only with SQLite
and found the seed manifest and whole main file unchanged.
Both repeat failures also reported 988,263 computrons.

The meter-10 [hardening traversal](../../../../ironhorse-vm/src/interp/property/integrity.rs)
enumerates keys during stamping and again during traversal.
The [TypedArray own-key implementation](../../../../ironhorse-vm/src/interp/property.rs)
materializes a string-backed key slot for each index before the hardener can skip it in its
stamping pass.
At 24 admitted bytes per slot in
[scratch admission](../../../../ironhorse-vm/src/interp/admission.rs), a full key list for
104,857,600 byte indices requires 2,516,582,400 bytes of admission.
That exceeds both the 256 MiB trial limit and the 512 MiB consensus ceiling, before including
the backing buffer and key text.
The historical IronHorse revision `017ebfbe424fdb575b5e151d6496b8ef79774171` also reported
both halts, at 988,264 computrons.
These fixtures exercise the native hardener with full-length aliases.
A short subview, nonzero-offset overlap and the separate SES worker hardener are outside
these results.

[Raw hardening phases](views.csv.gz) · [PigIron follow-up phases](views-pigiron.csv.gz) ·
[First failures](views-first-failures.txt) · [Read-only seed comparison](views-head.jsonl)

## Grouped rollback

Two executions of the historical rollback fixture produced identical output.
The funded control reopened at 42 in both engines.
On PigIron, B exhausted 1,000 fuel credits and the committed head stayed at the seed.
A remained staged.
With B retried at 1,000,000 credits, publication reconciled as committed and reopened at
frontier 3 with exactly two outputs in order, `[41]` then `[42]`.
A subsequent delivery read back 42.
On IronHorse, exhaustion of B's 5,000-computron crank preserved the published epoch and
rewound the machine to 7, discarding staged A.
Reopening with 5,000,000 computrons and replaying A and B produced 42 after publication.
The fixture measures the scalar state recovery contract and checks PigIron's ordered output
batch.
The IronHorse arm uses `PersistentMachine`, with `checkpoint_every = 10`.

The historical rollback Rust fixture and manifest template were copied into scratch, since
the original Python wrapper infers the local PigIron checkout from the script location.
The fixture sources were unchanged.
The scratch build pointed the manifest at the pinned archive and target checkout, and copied
the target's `rust/endo/src/ironhorse_engine.rs` beside the driver, as in the original wrapper.
This configuration adds `store-integrity` to IronHorse's `consensus` and uses PigIron's
`native-sqlite` and `native-finalization` features.
The standalone rollback project generated an offline lock
(`a6ac555233224e812d392c286a31340ddc2d4e9a326bbc00a5763b1b99dde52e` SHA-256)
then built in release mode with `--offline --locked -j2`.
The rollback executable SHA-256 was
`0900cc0f3eb7a0072bbbb2f029d7da8fc315d6805bf420f0b91d19ce26b7a494`.
The historical comparison names PigIron `b59a1562103ac9e500f79684ed2578998c47b6db`.
Its `src` and `gen` Git tree IDs and manifest contents match the `dbd671861002` archive
used here.

[Grouped rollback output](rollback.txt)

## Reproduction

Set `pig_repo` to a local Git repository containing the PigIron pin, `ih_repo` to the
target checkout, and `trial` to the archived `engine-trials/sqlite-performance` directory.

```sh
scratch=$(mktemp -d)
git -C "$pig_repo" archive dbd6718610027970153de150d02a3b7837992dfc rust/pigiron \
  | tar -x -C "$scratch"
python3 "$trial/setup.py" "$scratch" "$ih_repo" "$scratch/paired"
export CARGO_TARGET_DIR="$scratch/target"
cargo +1.91.1 build --manifest-path "$scratch/paired/Cargo.toml" --release --offline --locked -j2
bin="$CARGO_TARGET_DIR/release/paired-vat-bench"
"$bin" sqlite-version
python3 "$trial/run.py" "$bin" "$scratch/views.csv" --rounds 8 --size 1 --size 100 view view-expando
python3 "$trial/run.py" "$bin" "$scratch/views-pigiron.csv" --engine pi --rounds 8 --size 100 view view-expando
```

For the read-only follow-up, seed each IronHorse 100 MiB fixture with the binary's
`seed ih` command, copy its closed database and run `session ih` against the copy.
Compare `SELECT hex(value) FROM meta WHERE key='manifest'` after read-only reopen and compare
the main-file SHA-256 with the seed.
The captured child arguments were the case, `100 1 1` and the corresponding database path.

## Durable row inspection

The unchanged historical inspection driver completed all eight cases.
In IronHorse, the collection row remained identical after one Map read and changed hash
after one replacement at 1,024, 32,768 and 131,072 entries.
At the largest size, the serialized row occupied 5,242,897 bytes.
PigIron retained all 128 or 2,048 cycle `next` properties after its logical collection.
The row probe ran separately from the timed samples.

[Raw row inspection](inspection.jsonl)

## Matched controls at the same revision

The [main run](current.csv.gz) closed and separately verified 248 sessions across both
engines for counters, arithmetic, reads, replacements, collection, view writes and copies.
The [repeat](repeat.csv.gz) verified another 96 sessions with a narrower size selection.
Each case used up to four rounds.
The [memory trial](memory.csv.gz) measured a median 0.472 ms on IronHorse and 4.992 ms on
PigIron for warm 4,096-iteration arithmetic with reused bindings.
With new bindings per iteration the corresponding medians were 0.490 and 16.382 ms.
In the [collection cadence trial](gc-cadence.csv.gz), the median session with no explicit
collection took 14.00 ms on IronHorse and 187.06 ms on PigIron.
Collecting every fourth delivery brought those medians to 25.77 and 422.31 ms.
The engines have different reclamation behavior.
These loaded-machine samples do not establish release thresholds.

Use the build and driver paths from the direct fixture commands above.
The memory binary SHA-256 was
`9c0486a51102123fc7614aaab94d5b55f33bb12b5ea2d63a6f0c82b51de61370`.
The cadence binary SHA-256 was
`c58e65727a3625611b26eaf231124a61e5ae0a1d8a5119b9cfad97fd66a7a016`.

```sh
python3 "$trial/run.py" "$bin" "$scratch/current.csv" --rounds 4 --recovery \
  counter compute compute-reuse read replace gc view-write view-copy
python3 "$trial/run.py" "$bin" "$scratch/repeat.csv" --rounds 4 \
  --size 0 --size 4096 --size 32768 --recovery counter compute compute-reuse read replace
python3 "$trial/memory.py" "$CARGO_TARGET_DIR/release/memory-vat-bench" "$scratch/memory.csv"
python3 "$trial/gc_cadence.py" "$CARGO_TARGET_DIR/release/gc-cadence-vat-bench" "$scratch/gc-cadence.csv"
python3 "$trial/summarize.py" "$scratch/current.csv"
python3 "$trial/summarize.py" "$scratch/repeat.csv"
python3 "$trial/summarize.py" "$scratch/memory.csv" --memory
```
