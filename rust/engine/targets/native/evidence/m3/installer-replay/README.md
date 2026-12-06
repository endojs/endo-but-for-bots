# Pending intrinsic installation in cold private-prefix replay

This probe uses `Program::compile_combined_lookup` and the native
`DeliveryMachine` publication path at revision
`6fa2c6fc06c0983657ef15bdde51e68f9fbe4bd2`.
It covers native MemoryStore reconstruction and SQLite database reopen.
For each backend and workload, it publishes a seed with one unrelated JSON
name above the installed-name floor.
It reconstructs the machine for a funded observation and again for an
exact-fuel delivery.
A zero-fuel successor refuses, forcing the machine to reconstruct the
committed seed and privately replay the exact-fuel prefix.
The witness checks that the committed seed is unchanged before publishing
the reconstructed prefix.
It reopens the publication and reads the retained JSON object.

The workloads create 0, 1, 32, or 128 fresh JSON keys during the delivery.
The source-miss control converts a one-element array-like object with no
`@@iterator`.
In the acquired-next workload the source iterator method parses the JSON
before returning an intrinsic Array Iterator.
The intrinsic-Array control parses the JSON before ordinary Array admission
checks iterator readiness.
The measured prefix creates its output buffer before parsing.
It leaves key reflection to the reopened read because `Object.keys` can itself
invoke pending intrinsic installation when converting stored keys to strings.

The [summary](observed.tsv) records the restored, relinked, post-delivery, and
post-publication name states.
Each state is `floor:name-count:earlier-name-id:next-id:late-roster-count`.
The roster is the 18 fixed installation dependency spellings.
The measured entry has no `next` atom, and the probe inspects the actual
restored name table for its installed ID.
Installer debit and poll counts come from the same call counter instrumentation
as the [standalone witness](../iterator-pending-install/README.md).
The native delivery trace compares funded, exact-fuel, and private replay
receipts, dispatch counts, and name states.
The guest witness verifies the published conversion byte and the count and
final value of the JSON keys after reopen.

## Results

MemoryStore and SQLite agreed on receipts, dispatch counts, output, and name
states in all 12 paired cases.
The seed restored at floor 469 with 470 names.
Relink caught up the seed name and reached floor 472 before each measured
delivery, including replay.
`next` stayed at ID 76, and all 18 dependency spellings were already below
the floor on seed restore.

| Path | Installer calls in the prefix | Floor after replay and reopen |
| --- | ---: | ---: |
| Source miss | 0 | 472 |
| Acquired next | 1 | 472 + fresh JSON keys |
| Intrinsic Array | 1 | 472 + fresh JSON keys |

Every measured installer call incurred zero raw debit, gross debit, and meter
polls.
The source miss left its fresh names pending through publication and reopen.
The zero-fuel successor's relink did advance the floor in the discarded
attempt, and private reconstruction restored the committed seed before
rerunning the prefix.

This run covers ordinary positional name tables and recorded global binding
history.
It tracks the native delivery meter and logical name states.
Restored duplicate spellings, unrecorded or shared global histories, and
newly eligible fixed dependencies need separate evidence.

## Reproduction

Run with Rust 1.91.1, the offline Cargo cache, and the checkout's Moddable
submodule and generated XS bundles available.
The runner archives the pinned sources into a disposable tree and applies
the tracing changes only to that copy.

```sh
./run.sh /path/to/endo /tmp/iterator-installer-replay.log
python3 -B summarize.py /tmp/iterator-installer-replay.log > /tmp/iterator-installer-replay.tsv
diff -u observed.tsv /tmp/iterator-installer-replay.tsv
```
