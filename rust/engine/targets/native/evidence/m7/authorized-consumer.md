# Verified child deliveries through Endo

A consumer can pass owned, already verified root Scripts and a mapped child catalog to
`Program::authorized_child_allocator_collection`, then call `DeliveryMachine::create_indexed`
or `resume_indexed` on the allocator publication store.
The machine uses its existing delivery journal to restore an earlier private input when a
later input fails.
The caller supplies the next input and decides when to publish.

## Two-entry Map

The seed installs a child closure, its lexical state and a suspended await.
Input A calls the closure through a Map lookup, changing the captured state and emitting
five bytes. Input B fulfills a Promise and drains its jobs.
A funded MemoryStore machine supplies the reference receipts and ordered output.
On SQLite, B fails one whole fuel unit below its measured price after doing private work.
The adapter restores A at its original allowance. The caller retries only B.

| Observation | Raw fuel | Whole units |
| --- | ---: | ---: |
| A, including the private replay | 8,114,305 per execution | 123 |
| B at the exact allowance | 7,001,301,560 | 106,831 |
| Last settled charge of one-short B | 7,001,138,000 | |
| Finish the continuation after reopen | 16,026,608 | 244 |
| Explicit logical collection in the weak-target fixture | 227,409,920 | 3,470 |
| Later notification and its jobs | 8,412,584 | 128 |
| Repeated notification after reopen | 0 | 0 |

A fault hook loses SQLite's successful publication reply. The machine refuses new inputs
until it reconciles the attempted publication.
Reopen recovers frontier 2 and all six effects with their original occurrence identities.
MemoryStore and SQLite then publish the same continuation at frontier 4, reattach, and
publish a guest probe that emits `[5, 5, 0, 7, 1]` at frontier 5.
The test compares publication revisions, input frontiers, consumer bytes, ordered batch
contents and occurrence ordinals. It also compares allocator manifests after excluding the
independent commit tokens, Map directories and small-state section hashes.
A second test exits the SQLite writer process immediately before or after commit.
A fresh process constructs the catalog and reopens the database. Before commit it observes
frontier 0 and an empty outbox, then replays A and B. After commit it observes frontier 2,
skips both inputs and recovers all six original occurrences.
Both recovery paths advance through frontier 4 and match the funded continuation receipts,
ordered bytes and normalized store metadata.
A separate history collects a dead target with zero callbacks. A later explicit notification
emits `[11, 7]` and `[111, 7]`. A repeated notification emits nothing.

The owned root and borrowed root are checked against the same raw, gross and one-short fuel
behavior. A mapped Script cannot become a trusted root by requesting ownership.
The ordinary Program retains its thread-sharing traits.
A changed child grant is rejected when reopening a history.
The [populated fulfillment test](authorized-consumer-scale.md) exercises guest object keys
at 1,024 and one million live values through the same adapter.
The [consumer vector](../../../../spec/registries/native-authorized-child-consumer.md) also
calls for explicit throw admission and execution on physically pruned histories.
The [existing pruning comparison](live-staged-recovery.md) exercises the underlying engine
and store directly.

## Rejected await and an admitted uncaught exception

A two-entry history kept the funded MemoryStore attached and closed and reopened SQLite
at each publication boundary.
The SQLite retry refused the reject input at 324 whole units, settled 21,160,248 raw,
restored the staged point and throw once each, then accepted the same input at 325 whole.
A deliberate call to an undefined function raised the guest exception after a root write.
Its queued jobs emitted `[31, 73]`, `[32, 73]` and `[33, 73]` in FIFO order.
The effect after the failed call was unreachable, and publication added no exception record.

The rejected child await emitted `[1]`, `[12]`, `[13]`, `[2]` and `[14]`.
Collection advanced the history without emitting output, notification emitted the child
callback and its queued job, and the repeated notification cost zero and emitted nothing.
After reopen, the continuation emitted `[3]`, `[15]`, `[4]` and the rejection reason `[22]`.
The guest probes confirmed the selected identity, cleared weak target and the earlier root write.
Both stores reached frontier 10 with matching ordered occurrences, receipts, Map directory,
allocator manifest fields other than pairing tokens and small-state hashes.

A separate control retained the general literal `throw 93;` refusal during profile-5
admission, both alone and in the original prethrow-write and FIFO-job source.
The [admission proposal](../../../../spec/registries/native-authorized-child-consumer.md#explicit-root-throw-admission)
records the distinction and remaining controls.

## Admission and replay capacity

The pilot admits up to 64 artifacts in total, including the mapped entries and the seed.
It charges their canonical wire lengths, mapped UTF-16 sources, and length-prefixed
entry names against the existing 262,144-byte artifact ceiling.
The adapter checks these limits even when the caller verified each root independently.
An invalid seed or the wrong create route leaves the SQLite file without a publication
schema. The wrong resume route leaves the existing database file byte-for-byte intact.

A script calling the mapped child consumes 7,346,760 gross raw units of guest work.
The measured replay reserve for that fixture is 485,242,359,611 host work units, including
481,477,263,360 for possible relinking under the catalog's conservative bound.
The exact capacity admits the input. One unit less refuses and retains the predecessor.
In a separate build, removing just the mapped relink term made the one-short check fail.
The guest still used the same 112 whole fuel units.
The reserve is a finite admission bound. It does not measure time spent relinking.

## Reproduce

Run from the repository root with the pinned native Rust toolchain.

```sh
RUST_MIN_STACK=33554432 cargo +1.91.1 test --locked --offline \
  --manifest-path rust/endo/Cargo.toml -p endo \
  --features native-delivery,publication-test-hooks \
  --test ironhorse_authorized_child_delivery --test native_aot_child_delivery -- --nocapture
RUST_MIN_STACK=33554432 cargo +1.91.1 test --locked --offline \
  --manifest-path rust/engine/Cargo.toml -p ironhorse-vm \
  --features consensus,native-view-harden --test native_owned_root
```
