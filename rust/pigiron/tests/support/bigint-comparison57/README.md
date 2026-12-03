# Profile 57 consumer comparison checkpoint

The native Rust producer at `e529f1936` emitted this `57+consumer-invoke-1` checkpoint
on Darwin arm64 with Rust 1.91.1, before profile 58 was implemented.
The SHA-256 of `profile57-consumer.sqlite` is
`f66776056e59b337f2a6ba693089dbedf1fc3eb70d39c4c0da47aaa22b80b1c8`.

The producer parked an async function holding a BigInt wrapper and an extracted canonical
method across `await`. The historical replay checks object identity, primitive and boxed
BigInt equality, and String ordering. It consumes 832 credits and emits tag 57 with
payload `[57, 1]`. At 831 credits the delivery exhausts its grant.
The profile 57 VM rejects mixed BigInt/Number and BigInt/String equality and ordering.
It also rejects BigInt/BigInt ordering.
Each rejected delivery first stages a syscall and a wrapper identity reassignment.
The replay witness and final checkpoint digest check that neither mutation survives.

The independently hashed native point records have these digests.

| State | SHA-256 |
| --- | --- |
| Parked | `78b3ec16d3aba79d4c9916b314da6eb523a0be57de497a620e5ce8d62fae17a3` |
| Settled | `368c200a2c23c23d850cccb3cd55288baa14bd76ff3999f3ae0f63d619fa8d9f` |

Generate at the producer revision with an unused destination.

```sh
PIGIRON_BIGINT57_SEED=/absolute/unused/profile57-consumer.sqlite \
  cargo test --locked -p pigiron --features native-sqlite \
  --test bigint_comparison57_retention seed_comparison_checkpoint -- --ignored --nocapture
```

Replay the checked-in fixture.

```sh
cargo test --locked -p pigiron --features native-sqlite --test bigint_comparison57_retention
```
