# Thixotrope Ironhorse worker

A process containing one Ironhorse machine and one SQLite heap store. It has no
XS runtime dependency. The host adapter and runnable two-guest-vat demo are in
[`packages/thixotrope`](../../packages/thixotrope/README.md#ironhorse-demos-and-ci-tests).

```
cargo build --release -p thixotrope-ironhorse-worker
thixotrope-ironhorse-worker heap.sqlite PROFILE_DIGEST ACTIVE_LEASE_PATH LIMITS_JSON boot.js worker-peer.js
```

The worker binary and bootstrap must match the stored image's engine profile.
The optional `heapMode` in the limits record selects the
[checkpoint policy](../engine/spec/nodes/checkpoint-policy.md).

- With no mode, a standalone worker commits a fresh bootstrap before reporting readiness.
  It can migrate an existing store and commits on an explicit close.
- With `create`, a supervised worker requires a new private file.
  Its booted state remains speculative until the first explicit checkpoint.
- With `resume`, the worker requires an existing compatible heap.
  The supervisor must fence the preceding writer and wait for its exit before launch.
  A surviving nonempty WAL may contain a complete commit that the last process never
  synced.
  Under SQLite's exclusive lock the worker syncs that WAL and then its directory
  before reporting readiness.
  Failure of either sync stops startup without selecting a journal position.
  The worker reads slot pages and chunk extents as needed through the same SQLite
  connection used to commit changes.
  It releases the lazy session before explicitly closing that connection.
  The [wake checks](../engine/spec/registries/worker-wake-vectors.md) compare reads,
  guest results, budget outcomes and durable state with standalone eager restore.

The `ready` record includes `features: ["deliver-v1"]`, the restored `token` and a
distinct reserved `nextToken`.
See [IH-RECOVERY-RESYNC-1](../engine/spec/nodes/worker-checkpoint-recovery.md)
for the connection between readiness and journal recovery.

Stdin and stdout carry NDJSON.
An eval request has `op: "eval"`, `source`, and an optional `budget` in computrons.
It executes the source and promise jobs, then collects and runs the complete finalizer cascade.
The reply is `op: "result"` with the engine's string rendering of the result.

A combined request has `op: "deliver"`, dispatch `source`, `budget`, and an optional
`drainBudget` (defaulting to the crank budget).
It performs the same dispatch, promise jobs, collection, and finalizer cascade, then executes
`JSON.stringify(thixotropeTakeOutbound())` with the separate drain budget.
Extraction runs after finalizer callbacks and their promise jobs, so their frames are included.
It does not collect a second time: the trusted bootstrap's outbox contains JSON-parsed frame data,
and extraction allocates only unregistered bridge temporaries.
The next crank can reclaim those temporaries.
The adapter uses this operation only when the ready record advertises `deliver-v1`.
Pinned older binaries retain their original two-evaluation delivery schedule.

A deferred store read failure ends the process without a reply to the failing request.
The supervisor can retry the journaled input once storage is available.
Deterministic VM halts produce `op: "fatal"` and exit without checkpointing the failed crank.
A result from `eval` or `deliver` leaves the live heap speculative.
An explicit `checkpoint` request must include the reserved token and a boolean `close`.
On success the reply names the committed token and a new reservation.
For a first publication the supervisor requests `close: true`.
The worker must close SQLite and verify that no WAL remains before replying.
Subsequent in-place checkpoints can keep the worker alive with `close: false`.
In supervised modes an ordinary `close` discards speculative changes.
Disconnect discards them in all modes.

The NDJSON interface is a **trusted supervisor interface**, not a guest-facing protocol.
Guests run in SES compartments supplied by the worker bootstrap.
Guest OCapN output stays in the heap queue until the combined operation extracts it.
The adapter then releases those frames to the comms hub.
The daemon acquires a kernel lease through `--lock-state STATE_DIRECTORY`.
The helper reports `locked`, waits for `prepare` after host compatibility checks,
reclaims abandoned incarnations under an exclusive worker lease, then reports
`ready` on stderr.
The helper flocks the supervisor file descriptor inherited on stdout; the parent
retains that descriptor until all workers stop, even if the helper dies.
The helper exits when stdin closes.
Each worker holds a shared lease on ACTIVE_LEASE_PATH until it exits.
The adapter passes the verified runtime profile digest into the SQLite signature.

The daemon transport owns journal replay, output sequencing and the checkpoint
metadata that associates a token with a journal cut.
It keeps both candidate records across an uncertain commit until the worker's
recovered token selects one.
See the [consumer protocol](../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md)
for the publication order and integration checks.
