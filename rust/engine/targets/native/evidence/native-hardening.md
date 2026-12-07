# U1 native hardening pilot

On December 6, 2026 the native candidate at `d9c6162f31075a6ab93898e69bb8d5013e411703`
passed the original two 100 MiB direct hardening cases at the unchanged heap limits.
The [stock baseline](paired/README.md) halted with `HeapExhausted` in both.
The default build retains `ironhorse-meter-10`.
Opting into `ironhorse-vm/native-view-harden` selects `ironhorse-meter-U1` across the Cargo
dependency graph.
Keep separate stores for the two schedules.
A rollback to stock must use a meter-10 store or replay from a compatible checkpoint.
No migration is provided.

## Same application input, different schedules

The [paired samples](paired/views-u1.csv.gz) use eight fresh processes per engine per case.
All 32 sessions published and passed verification in a further process.
Only the IronHorse feature selection changed in the standalone trial manifest, aside from
the paths to the candidate source archive.
Use the [baseline build](paired/README.md) with the candidate source, add
`"native-view-harden"` alongside `"consensus"` on the VM dependency, and run
`python3 "$trial/run.py" "$bin" "$scratch/views-u1.csv" --rounds 8 --size 100 view view-expando`.
Executable SHA-256 was
`960152574b5c64230bdf00e1d5c0fb1c71904764f6604780d1693193445de487`.

| 100 MiB fixture | U1 computrons | Median dispatch | Median publish | Median session | Maximum session |
| --- | ---: | ---: | ---: | ---: | ---: |
| Indexed only | 354 | 0.786 ms | 1.097 ms | 12.713 ms | 21.904 ms |
| Nested ordinary property | 359 | 0.829 ms | 1.127 ms | 10.052 ms | 34.249 ms |

These medians come from a busy arm64 Mac and include a warm host page cache.
The baseline charge of 988,263 computrons covered a failed prefix under another schedule.
No speedup ratio or regression limit follows from these measurements.

## Contract checks

The [change-impact report](impact-integrity.json) maps the two integrity passes to semantics
and work, and identifies restart as a dependent.
The [native recipe](../README.md) reproduced and verified two inherited smoke checks and
three opt-in tests.
See the [commands, feature sets and executable hashes](u1-results.json) and
[captured test observations](u1-observations.txt.gz).
The full local manifests include source fingerprints and executable paths.
Recreate those on the machine running the verification.

The SQLite tests use a more detailed guest fixture than the paired application trial.
Each of four geometries runs with two population patterns and two ordinary graphs.
The full-length cases use 8 bytes, 1 MiB and 100 MiB.
The fourth view covers eight bytes at offset 4,096 in a 100 MiB buffer.
The adapter compares uninterrupted execution with fresh-process eager SQLite recovery,
including descriptor and accessor checks, cycles, symbol edges, writes through shifted
aliases and a second harden.
Allocation, seeding, compilation and checkpointing are outside the hardening receipt.

| Strict delivery | Raw 16.16 | Whole computrons |
| --- | ---: | ---: |
| Matched empty delivery | 607,568 | 9 |
| Indexed only | 23,742,496 | 362 |
| Fixed ordinary graph | 25,033,472 | 381 |
| 1,024 ordinary edges, 8-byte control | 262,189,808 | 4,000 |

At one whole computron short the consumer test adapter withholds the checkpoint if the VM
completes before the next periodic check.
The fresh child sees the mutable seed at epoch 1.
A retry at the exact receipt publishes epoch 2 and a further child verifies it.
Separately, a 2,000-computron budget causes a VM meter abort at 2,050 with 491 of 1,023
extra children frozen in the discarded machine.
Reopening again shows the intact seed.
This exercises ordinary traversal and rollback in a disposable session.
The [public Endo delivery test](../../../../endo/tests/ironhorse_delivery.rs) also exercises
a staged prefix with both the full 100 MiB view and its shifted eight-byte subview.
A fresh process opens a copy of the committed seed while the control machine stays live.
Both retain the prefix when 69 credits refuse the hardening, then spend 70 on exact retry.
A separate observer recovers the two ordered outputs, the same byte alias, and the original
view and frozen descendant.
The accepted prefix costs 2,658,448 raw units and the accepted hardening costs 4,626,648.
The observer costs 10,393,256 raw units in both histories.

The separate VM library test pins its own simpler script at 22,956,064 raw units bare
and 23,286,400 with a nested property, independent of size and density.
It saw no indexed emissions, overlapping arena reads or new numeric names during hardening.
The largest individual logical scratch request was 912 bytes throughout.
A positive control observes eight emissions from `Reflect.ownKeys` and a read from `v[0]`.
The baseline also emitted 16 keys for the two passes over an 8-byte view.
The original VM probe measures the largest individual scratch request.
The [allocation study](hardening-allocations/README.md) measured simultaneous temporary
allocations, numeric key spelling, indexed enumeration and overlapping backing reads in
the native call, in memory and after fresh-process SQLite restore.

## Adverse checks and provenance

A fresh Sol check author received the frozen resume node, vector registry and behavior node
in that concatenation order, SHA-256
`aebf2e63bff86905c54bee23891adc8c061c973d0b113d91a06bf9dd15a08fe3`.
The first submitted guest checks had SHA-256
`5474e311d58c9df5399d71c43a77ec93e93e79f04a14ad7f107bad1405784ed2`.
The adapter author changed dense setup to repeated bulk copies before measurement.
The resulting checks have SHA-256
`16462462556b8501695da7842b274b1236a21bae238eca2d809da3ac1ad56fed`.
The check author's environment did not enforce filesystem isolation.
Independent qualification and adjudication remain open.

In disposable source copies, run the recipe's SQLite small test after each isolated change
to `ironhorse-vm/src/interp/property/integrity.rs`.
Forcing both passes through the general key enumeration path fails the size-independent
fuel assertion at 1 MiB.
Suppressing the ordinary referent enqueue for eligible views fails guest verification of
the frozen child.
The unchanged meter-10 red control also fails the size assertion, measuring 24,140,192
raw units at eight bytes and 52,150,552,608 at 1 MiB.

## Compatibility controls

Both schedules passed the focused compiler and VM golden costs, snapshot and migration
checks, and the native semantics, allocation and property dispatch controls.
Opposite schedule identities are refused on container, eager and lazy resume.
The proprietary exact-cost corpus still requires meter 10.
An additional test confirms that its gate refuses both stock and experimental tags under U1.
All 39 related forwarding, invocation and multi-crank integration tests passed under both
schedules with their original raw costs.

The SES worker test installs a different JavaScript hardener.
An initial run used the historical comparison bundle and failed its allocation bound.
Rebuilding the current bundle with `packages/thixotrope/scripts/bundle-ironhorse-worker.mjs`
produced SHA-256 `56a9be7ae9a6b119ff43e5960eee325c9a6c8cac4f7ade2ab495c1ed32c58a82`.
With `IRONHORSE_SES_SHIM_REQUIRED=1`, both schedules passed `harden_large_bytes` through
1 MiB and the separate `harden_large_bytes_parity` control.
The 100 MiB result applies to the native hardener only.
