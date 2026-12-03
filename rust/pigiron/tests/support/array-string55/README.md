# Profile 55 Array string replay fixture

The native profile 55 producer at `e5a6f37de` compiled both scripts, ran
`setup.js.txt`, and committed the parked state with Rust 1.91.1 on Darwin arm64.
The working tree also contained changes to offline checkpoint inspection.
The guest and its pending work used the profile 55 runtime.
The SHA-256 of `profile55.sqlite` is
`e50dbda10bda462bc7b86e64efc00f62e0e298e8950861ccb690c3210c76bad0`.

The producer ran `replay.js.txt` on a copy of the checkpoint and consumed 140
credits to publish a single call with tag 55 and payload bytes 7 and 8.
The native retention test opens a separate copy in each test run.
At 139 credits it verifies rollback to the parked logical digest.
At 140 credits it checks the original outbox, schedule and committed logical digest.

```sh
cargo test --locked -p pigiron --features native-sqlite --test array_string55_retention
```
