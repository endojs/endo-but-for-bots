# Grouped rollback under native SQLite

**PigIron preserved the earlier staged delivery.
IronHorse rewound to the last published checkpoint.**
Both reached the same value after the consumer replayed the necessary inputs.

The [driver](rollback/main.rs) uses strict scripts with the same state changes and a finite
5,000-iteration loop.
It links the pinned engines in the [comparison](../pigiron/COMPARISON.md#revisions-and-evidence)
against one bundled SQLite 3.45.0, with Rust 1.91.1 in release mode on macOS arm64.
It uses PigIron profile 69 on SQLite layout 6 and IronHorse's Endo `PersistentMachine`
with `checkpoint_every = 10`, `consensus` and `store-integrity`.
These are different embedding contracts.
The two runs of the driver on December 6 produced the same observations.

1. Publish `globalThis.n = 7`.
   In a new group A assigns 41 and B adds one, then runs the loop.
   On PigIron both scripts also emit the updated value as a byte before any loop.
2. The control funds both deliveries and publishes.
   Reopening each database gives 42.
3. In the failure arm, B exhausts its own engine's allowance.
   PigIron uses 1,000 credits and IronHorse uses a 5,000-computron per-crank ceiling.
   The prior published head or epoch remains unchanged in both.
4. PigIron retries B in the same group with 1,000,000 credits.
   After publication and reopening, reconciliation reports committed, the input frontier is
   three including setup, and the entire ordered batch is `[41, 42]`.
   A fresh delivery reads back 42.
5. IronHorse reads 7 immediately after the abort.
   The driver closes and reopens with a 5,000,000-computron allowance, resubmits A and B,
   closes, reopens and reads 42.

A consumer can retain and privately replay the successful prefix on the IronHorse path.
The cost grows with the work in that prefix.
The test demonstrates recovery of a scalar.
It does not exercise external delivery, crash during commit, a process kill, or a matched
IronHorse outbox.
PigIron checks reconciliation even though the test process knows commit succeeded.
The failed attempt has no surviving duplicate output.
The driver does not instrument the exact instruction at which exhaustion occurred.

From the repository root, supply a checkout of IronHorse at `017ebfbe424f`.
Cargo needs the dependencies cached for offline use.

```sh
python3 rust/engine-trials/rollback/run.py ../endo-hardener-index-keys
```
