# Populated SQLite writer recovery

Items 4 and 5 of the [authorized child consumer vector](../../../../spec/registries/native-authorized-child-consumer.md)
require recovery on either side of publication commit at the populated geometries.
The witness uses clean copies of one public-adapter SQLite preparation at each of
1,024 and 1,000,000 live values.
Independent writer processes stage the existing object-key, guest throw and rejected-await
group, including the late one-short refusal and exact retry.
A production publication hook terminates each process immediately before or after
commit.
The first subsequent open occurs in a fresh recovery process.

Before commit, recovery must identify the original frontier, heap token, revision,
transaction and empty outbox, then replay and publish under a fresh attempt ID.
After commit, recovery must immediately expose the advanced frontier and the whole
ordered batch under the original attempt ID, with occurrence identities bound to the
committed heap, without redelivering the group.
The independently funded MemoryStore history supplies receipt and logical store state
oracles.
Both recovery arms continue through collection, notification, repeated notification
and a cold guest point read, using the existing bounds on storage reads.
An exhaustive SQLite population audit outside the cold path verifies the ordered
object-key and value-reference inventory.

The [writer test](../../../../../endo/tests/ironhorse_authorized_child_delivery/scale/writer.rs)
uses exit codes 81 and 82 to identify the production precommit and postcommit cuts.
Both recovery processes exit successfully.
The precommit retry replays two inputs and 30,861,466 guest raw units.
The exact rejected settlement spends 21,323,808 raw and 325 whole units, with zero
remaining.
The private prefix reconstruction spends 2,031,777,636,775 separate recovery units.
The two recovery arms match the funded control's ordered output, continuation receipts,
Map digest, allocator inventory and checkpoint section hashes.

After the recovered group, logical collection advances the frontier without adding
effects.
Notification spends 8,412,584 raw and 128 whole units and emits the finalizer and its
job in order.
Repeated notification costs zero and adds no effects.
The reopened point read spends 28,550,089 raw and 435 whole units, verifies the
selected closure and write before the throw, and finishes the rejected continuation.
| Live values | Predecessor frontier | Group frontier | Final frontier | Collection raw / whole | SQLite seed bytes | Cold slot pages |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 17 | 20 | 24 | 428,605,440 / 6,540 | 663,552 | 2 |
| 1,000,000 | 15,626 | 15,629 | 15,633 | 196,835,278,848 / 3,003,468 | 212,082,688 | 1 |

Both crash cuts at each size read one indexed key and one Map row and transfer
3,437 slot records and four chunk extents.
The cold counts cover adapter attachment, guest probing and publication after SQLite
open.
They measure logical transfers, while SQLite connection validation, physical I/O and
the exhaustive population audit sit outside that interval.
Under Rust 1.91.1, the compact debug test passed in 2.62 seconds and the million-value
release test passed in 37.36 seconds.
Both runs used admitted profile
`009f686fce371caf93d4094c83233df1a3d2406429ef797bb989d13aea389134`.

## Reproduce

The 1,024-value test is part of the regular integration test binary.
Run the million-value test explicitly in release mode from the repository root.

```sh
cargo test --offline --locked --manifest-path rust/endo/Cargo.toml -p endo \
  --features native-delivery,publication-test-hooks \
  --test ironhorse_authorized_child_delivery \
  scale::writer::public_authorized_child_writer_exit_preserves_1024_live_values \
  -- --exact --nocapture
cargo test --release --offline --locked --manifest-path rust/endo/Cargo.toml -p endo \
  --features native-delivery,publication-test-hooks \
  --test ironhorse_authorized_child_delivery \
  scale::writer::public_authorized_child_writer_exit_preserves_million_live_values \
  -- --exact --ignored --nocapture
```
