# Profile 58 consumer checkpoint

The native Rust adapter at `f1abb6e4618170222ffa49979fabb6a02d698479` created
`profile58-consumer.sqlite` before the successor BigInt operators were implemented.
The producer ran `consumerNativeExport` with the `bigint-comparisons` fixture
and a fresh SQLite destination.
It left two distinct boxed integers, coercion hooks, a suspended async call and its
live resolver pin in the published pending checkpoint.

| Evidence | SHA-256 |
| --- | --- |
| SQLite file | `bf9efd4ac0554c87177b3cbee11dd5f449d76f9ab7fc0779bc25e562b21a5d78` |
| Pending logical points | `219c6c6f4b2ce8c9ea7e83170bb67799b3a284d1aaefde81436b2d4de7789b9b` |
| Retired logical points | `f382abc4939dd6b4fc00be3c34b4bf69418e68958cb407418735b75b0dee9646` |

The [retention test](../../bigint_comparisons_checkpoint.rs) reopens a private copy,
checks the predecessor's unsupported operator outcomes and replays the live pin.
A grant of 2,069 credits exhausts the delivery. At 2,070 it retires the pin and
publishes a single output containing byte 42.
