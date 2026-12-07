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
A fresh process constructs the catalog and reopens the database.
After the writer exits before commit, recovery observes frontier 0 and an empty outbox,
replays A and B, and submits the replacement publication with a fresh attempt ID.
After the writer exits past commit, recovery observes frontier 2 and the original attempt ID,
skips both inputs and recovers all six original occurrences.
Both recovery paths advance through frontier 4 and match the funded continuation receipts,
ordered bytes and normalized store metadata.
A separate history collects a dead target with zero callbacks. A later explicit notification
emits `[11, 7]` and `[111, 7]`. A repeated notification emits nothing.

The owned root and borrowed root are checked against the same raw, gross and one-short fuel
behavior. A mapped Script cannot become a trusted root by requesting ownership.
The ordinary Program retains its thread-sharing traits.
A changed child grant is rejected when reopening a history.
The [populated tests](authorized-consumer-scale.md) exercise fulfillment and rejection
with guest object keys at 1,024 and one million live values through the same adapter.
The [public-adapter pruning test](authorized-consumer-pruning.md) compares the populated
fulfillment and rejection paths with and without pruning two retired rows.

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

## Explicit terminal root throw

The [offline producer](../../../../ironhorse-runtime/src/bin/ih_aot_rooted_compile.rs)
accepts `ih_aot_rooted_compile --combined-root-throw INPUT.utf16le OUTPUT.aot`
for the profile-6 trial.
Both `throw 93;` and the source with a prethrow write and FIFO jobs produced
version-1 envelopes with profile ID 6.
The same inputs returned `Malformed` under `--combined-driver` without creating an artifact.
The existing option still produced a profile-5 artifact for an ordinary Script.
The new option refused a throw with trailing guest statements without creating an artifact.
The [VM controls](../../../../ironhorse-vm/tests/native_explicit_root_throw.rs)
also checked operand count, instruction boundaries, footer bytes, active handlers,
nested entries, metadata reconstruction, profile mismatch and missing root authority.
The [admission packet](../../../../spec/registries/native-explicit-root-throw.md)
records the frozen compiler output and refusal cases.

The [public witness](../../../../../endo/tests/ironhorse_authorized_child_delivery/explicit_root_throw.rs)
uses the same strict UTF-16 compiler and envelope routines.
It verifies the new artifact within the shared cold budget and authorizes it as an owned
root before handing it to the unchanged adapter.
The remaining roots and mapped catalog use profile 5.
The warm MemoryStore machine supplies reference receipts.
SQLite reopens at the committed seed, refuses the explicit throw one whole unit short
and replays the staged point input before retrying the throw.
The later one-short reject also replays the throw at its original allowance and checks
its receipt and staged output.

| Input | Exact raw / whole fuel | One-short last settled raw |
| --- | ---: | ---: |
| Explicit root throw | 16,630,672 / 253 | 16,467,112 |
| Rejected await | 21,323,808 / 325 | 21,160,248 |

Both exact retries leave zero remaining fuel.
At frontier 3, the group contains nine ordered records.
The three throw jobs emit `[31, 73]`, `[32, 73]` and `[33, 73]`.
The throw contributes no separate exception effect.
At frontier 6, the resumed rejection reason is `[22]`, the selected child cell has
advanced to 4 and the later root probe reads the earlier write of `[73]`.
The warm and reopened histories agree on receipts, publication proofs, ordered occurrences
and normalized store state.

A separate fresh-history test in the same build checks both directions of the mismatch.
Opening SQLite with the other Program's persisted profile produces a signature mismatch.
Passing the wrong Program after opening SQLite with the correct store profile produces an
unsupported-open-mode error at the adapter.
Each refusal leaves the database file byte-for-byte intact.
Reopening with the matching Program recovers the original publication.
Historical builds still require their pinned executable because the source fingerprint
forms part of the persisted profile.
The [two-executable test](explicit-root-reader/README.md) built each revision independently.
Each reader advanced its own SQLite history to frontier 2 and refused the other history.
Both refusals preserved the closed database digest and sidecar inventory.

## Admission and replay capacity

The pilot admits up to 64 artifacts in total, including the mapped entries and the seed.
It charges their canonical wire lengths, mapped UTF-16 sources, and length-prefixed
entry names against the existing 262,144-byte artifact ceiling.
The adapter checks these limits even when the caller verified each root independently.
An invalid seed or the wrong create route leaves the SQLite file without a publication
schema. The wrong resume route leaves the existing database file byte-for-byte intact.
Profile 6 uses the same artifact ceilings as profile 5, including 131,072 code bytes,
32,768 symbol bytes, and 4,096 UTF-16 source units.
The shared cold verification budget caps aggregate verification work at 1,048,576
work units and per-verification scratch at 8,388,608 bytes.
The delivery defaults allow 256 inputs, a 1 MiB journal, 4,096 output records,
128 MiB of output bytes and 2,251,799,813,685,248 host recovery work units per group.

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
  --features consensus,native-view-harden --test native_owned_root \
  --test native_explicit_root_throw
```

The [populated pruning matrix](authorized-consumer-pruning.md) covers the same terminal
throw at 1,024 and one million distinct values, including both sides of pruning.
The compiler still requires the single-`RETURN` trailer.
Broader throw control flow and a supported release tuple remain open.
