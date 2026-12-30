---
id: worker-publication
kind: decision
status: decided
affects: [IH-RECOVERY-BOOT-1, IH-RECOVERY-OPEN-1, IH-RECOVERY-INPUT-1, IH-RECOVERY-EFFECT-1, IH-RECOVERY-HEAP-1, IH-RECOVERY-EDGES-1, IH-RECOVERY-RESERVE-1, IH-RECOVERY-CUT-1, IH-RECOVERY-REPLAY-1, IH-RECOVERY-INTENT-1, IH-RECOVERY-STORAGE-1, IH-RECOVERY-FOLD-1, IH-RECOVERY-COPY-1, IH-RECOVERY-RESYNC-1, IH-RECOVERY-WAKE-1, IH-RECOVERY-FAULT-1]
sources: [ironhorse-baseline]
---

# The committed heap token selects the consumer's recovery record

## Decision

Keep the current journal and hub protocol outside the VM.
The live worker reserves one random store token without exposing it to guest code.
On first publication, close and sync the private heap and install its stable name
durably before publishing the initial reference.
For an in-place checkpoint, a durable intent makes both possible recovery records
available before SQLite selects one.
The commit includes allocator and collection changes and the complete manifest.
A page's scalar values can change without changing the set of pages it references.
Compare the canonical target bytes within the transaction that checks the predecessor.
Reuse the reverse rows only when the index is maintained or has been rebuilt on open.
The [edge checks](../registries/worker-device-write-vectors.md#page-references)
cover the index epoch, query answers and actual row changes.
In the live path, require the matching checkpoint reply before promotion.
If that reply was lost, a fresh owner's ready reply with the recovered token
can confirm the same outcome.
A stale reply, file timestamp or bare epoch cannot decide which record survived.
After writer exit a new process can read a complete transaction from kernel caches
before the transaction has reached storage.
On supervised resume disable automatic and close-time folds before reading the database.
Acquire exclusive ownership, verify the opened WAL and sync its contents if nonempty.
Always check the sync of the parent directory, even if the WAL is new and empty.
The pinned SQLite Unix VFS can report a successful file sync despite a failed directory sync.
A large commit can trigger a fold before its reply, overwriting the predecessor.
Waiting for that reply to establish the WAL name would leave a gap.
Only after the checks succeed may the connection enable folding, maintain the schema
or report a token to the consumer.
On failure leave both files intact and keep all recovery records and journal entries.
The [fault checks](../registries/worker-storage-fault-vectors.md#wal-creation-on-reopen)
exercise the open sequence and failed cleanup paths.
The checked name remains valid for this connection while the WAL stays in place.
First publication has its own close, file sync, rename, and directory sync sequence.
After journal trimming, recovery must preserve the published token and guest contents at the
stable reference and resume at the same cut, outbound base, and hub delivery watermark.
Recovery cannot depend on replaying a removed input.
The [interrupted fold](../registries/worker-virtual-power-vectors.md#fold-after-journal-trimming)
checks the last connection's close after publication.
The [partial-page check](../registries/worker-virtual-power-vectors.md#incomplete-main-page-after-trimming)
checks a surviving page with bytes from both versions and an intact committed WAL.
A consumer can defer checkpoints across deliveries because it retains durable inputs and
uses deterministic replay with the hub's durable duplicate suppression.
Tests compare the entire replayed batch before the hub discards duplicates.
A matching sequence number alone cannot detect different bytes from a replay.
The destination must own the frame durably before the hub releases its queued copy.
After an ambiguous append the live writer can still recover its acknowledged prefix.
A new writer instead makes the complete surviving records durable before using them
to suppress a retry.
An unreadable deferred heap row ends the worker without a guest result.
The consumer retains the input for another attempt after storage recovery.

Select exclusive locking before the first database read, including the application ID.
[SQLite can then keep the WAL index in memory](https://www.sqlite.org/wal.html#use_of_wal_without_shared_memory)
for the lifetime of the single connection.
Check ownership of the file before changing its persistent configuration or schema.
Retain the explicit write lock, full synchronization and WAL recovery on this path.
Never discard a surviving sidecar to make an open appear clean.

A pinned older worker can instead publish an immutable copy of the main database.
Its successful exit can leave changes in a separate WAL after a failed fold.
The [copy check](../registries/worker-storage-fault-vectors.md#older-single-file-snapshots)
therefore belongs in the host that decides which files to copy.

This is a checkpoint optimization for that consumer.
It does not provide a general per-turn durable outbox or an atomic cross-store commit.

## SQLite space for changing array lengths

Keep the canonical array payload and section digest in their existing columns.
An optional trailing zero-filled column can absorb a small change to the length
of the array payload without resizing the entire SQLite record.
The [workload](../registries/worker-device-write-vectors.md#array-record-capacity)
changes the queue length while a large array remains at a stable offset.
Equal-sized records let this SQLite build skip unchanged overflow pages.
An insert before the large array can still move those bytes.
The [workspace comparison](../registries/worker-device-write-vectors.md#interpreting-array-shifts-in-application-traffic)
measures displaced unchanged bytes independently of aligned overflow page reuse.
The recorded workspace edit stayed below the reserve band.
The worker still encodes and hashes the section when it changes.

Apply this only to the Arrays section from 1 MiB up to the next SQLite record
header width change.
The BLOB serial type is `12 + 2 × length`.
It fits four varint bytes for lengths from 1 MiB through 134,217,721 bytes.
Start with 4 KiB of spare space, one default SQLite page and less than 0.4%
of the smallest qualifying payload.
Allow 2 to 6 KiB remaining so the spare length always uses a two-byte serial
type and the initial capacity accommodates 2 KiB of growth or shrinkage.
This comfortably covers the observed 72-byte swing between zero and three frames.
Recenter the allowance when the change exceeds the window and release the
spare bytes if the payload leaves the size range.

Add the column only on a qualifying write, including a first publication.
The prior build names the columns it reads and writes.
Default the new column to an empty BLOB and derive any reusable capacity
from the current row, including after an earlier writer changed its length.
Keep the spare bytes outside all logical lengths, digests and exports.
The addition does not change snapshot semantics or require a heap conversion.

## Alternatives

Immutable full copies preserve the old record but charge for unchanged bytes.
Writing the same file without a durable intent risks replaying an already absorbed input.
A transport with different output guarantees may need a durable private batch and its own
publication and acknowledgment protocol.

## Verification boundary

The [effect replay check](../holes/worker-effect-replay.md) compares the numbered
batch before hub filtering and verifies the destination journal across repeated restarts.
The [journal checks](../registries/worker-journal-append-vectors.md) cover returned
append errors and surviving tails separately from an interruption after acceptance.
The [storage fault gap](../holes/worker-recovery-power-loss.md) tracks the assumptions
behind the SQLite and metadata commits.
