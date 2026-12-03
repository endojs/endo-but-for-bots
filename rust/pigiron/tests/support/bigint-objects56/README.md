# Primitive-only BigInt checkpoint

The native Rust profile 56 producer at `285b95317` compiled four strict scripts,
parked an async function with a BigInt captured across `await`, and published the
SQLite checkpoint on Darwin arm64 with Rust 1.91.1.
The SHA-256 of `profile56.sqlite` is
`58e0c24f8e52d90aacf3b3979944b91017b8bfabbbe465d25d15e17872313d1e`.

The producer rejected deliveries using `Object(oldInteger)` and `Number(oldInteger)`.
Each first enqueued a syscall, so any leaked output would change the final batch.
The successful replay consumed 660 credits and published one syscall with tag 56
and payload `[56, 1]`.
The retained test also checks the original logical point digests before and after replay
and exhausts the budget at 659 credits.

```sh
cargo test --locked -p pigiron --features native-sqlite --test bigint_objects56_retention
```
