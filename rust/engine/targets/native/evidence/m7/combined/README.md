# Combined native delivery, collection and restart

The [guest history](../../../../../../endo/tests/ironhorse_combined_history.rs) retains a
Map with object keys and values, two overlapping byte views, a closure that shares a
mutable cell with a suspended async function, and a weak target with a live registry.
It runs through the existing native delivery API.
The small history has eight Map entries and uses one locked compartment.
The two release builds independently compiled the engine and adapter at `d319452f9` and
`3a46b3410`. Their [observed results](release-summary.txt) agree.
At `ab4f208f3`, the [native gate archive](native-gates.tar.xz) records and verifies all
144 Map, collection and reclamation checks, including the four combined checks.

## What the guest observes

| Operation | Committed output in order |
| --- | --- |
| Read the selected entry while the await is pending | `[0,41,21,0]` |
| Harden a view, write through its alias, update the captured cell | `[1,17,24,41]` |
| Update the cell again, resolve the Promise, drain its jobs | `[2,64,29,41]`, `[3,64,36,41]`, `[4,36]` |
| Collect, then read the weak target, selected entry, byte and cell | `[6,1,41,64,36]` from the later read |
| Request finalizer callbacks and drain their jobs | `[5,91]`, `[7,92]` |

With the first update staged, the second update exhausted a budget of 274 whole units.
Private replay repeated the first update once.
A retry at exactly 275 units published both updates and their reactions once in one batch.
Memory and SQLite produced the same raw and whole receipts, refusal boundaries and
committed output across warm execution and reopening.
A separate SQLite arm lost the caller's reply after the commit.
Reopening recovered the batch at input frontier three with the correct predecessor and
transaction proof.

Collection required 3,276 whole units. One unit less preserved the predecessor.
The weak target disappeared, the selected value survived, and callbacks ran only
after the separate notification input.
A second notification emitted nothing.
On the reclamation-enabled SQLite format, physically removing eight retired rows
preserved the manifest, current Map directory, receipts and subsequent guest output.
An independent check of the last publication proof distinguished a guest throw from a return.

## Cold point access and collection limits

Both SQLite runs created a predecessor through guest JavaScript, closed the connection,
reopened, read an entry, published the output and detached.
The table counts work through detach. The subsequent offline scan identifies the root
slots of the fixture's Map keys and values; it runs outside the measured point operation.

| Map entries | Allocated slots | Selected / unrelated Map row reads | Individually read selected / unrelated object roots | Unrelated object roots in one transferred heap page |
| ---: | ---: | ---: | ---: | ---: |
| 4,097 | 19,667 | 1 / 0 | 1 / 0 | 70 |
| 1,000,000 | 4,003,279 | 1 / 0 | 1 / 0 | 68 |

The selected Map row was 73 bytes. The million-entry point made 1,089 individual
slot-record reads in total and one full slot-page read across the VM.
The page included neighboring object roots. These logical transfer counts do not measure
physical device reads or filesystem cache misses.

Explicit collection refused both seeds under the existing M6G1 geometry limit before
reading a Map row. The 4,097-row seed isolates the 4,096-row ceiling because it fits
under both the slot and chunk ceilings. The million-row seed also exceeds the slot limit.
Each refusal left a usable checkpoint. A later ordinary delivery used the same input
position and returned the same result and receipt as the earlier point.

The [M6G2 follow-up](../../m6/large-collection/README.md) subsequently completed the
million-entry native collection and separate notification with default host limits.
The [release vector](../../../../../spec/registries/native-combined-release-vector.md)
also requires verified artifact admission, retained child compartments and browser restart.
The [verified-child recovery run](../closure-recovery.md) covers short fuel and process
exits on either side of COMMIT on a closure-valued Map with a million distinct objects.
It keeps a child await suspended through recovery.
The [shared-child collection trial](../shared-child-collection.md) measures collection
and later points on the same large fixture and notification on a small native history.

## Reproduction

The [run archive](release-runs.tar.xz) contains the four release test logs, independent
Cargo build manifests and executable hashes. From the repository root, extract it into
a temporary directory and check the comparisons with the supplied script.

```sh
packet=rust/engine/targets/native/evidence/m7/combined
out=$(mktemp -d)
tar xf "$packet/release-runs.tar.xz" -C "$out"
python3 -B "$packet/compare.py" "$out" --million
```

To rebuild from both pinned engine revisions, use the Rust 1.91.1 toolchain, initialized
Moddable submodule and generated XSnap bundles. The runner uses the checked-in guest
fixture from this checkout. Copy the runner and checker to a disposable output directory.

```sh
repo=$(git rev-parse --show-toplevel)
cp "$packet/run.sh" "$packet/compare.py" "$out/"
IH_COMBINED_MILLION=1 bash "$out/run.sh" "$repo" both
```
