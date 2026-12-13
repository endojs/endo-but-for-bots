# Measure writes to the worker state disk

Use the [measurement vectors](../../spec/registries/worker-device-write-vectors.md)
for the cases and checks.
Run `rust/engine/spec/specgraph impact IH-RECOVERY-HEAP-1` to see the production code,
benchmark and tests together.

## Reproduce

Follow the [Linux guest setup](virtual-power.md#prepare-the-guest-files).
Build the ordinary Linux ARM64 release worker and install workspace dependencies
as described in the [controller instructions](virtual-power.md#run-the-controller).
The write measurement uses a small counting script in place of the daemon boot bundles.
It needs no SQLite test probe.
Run from the repository root on Apple silicon.

```sh
PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
  python3 -B rust/engine/targets/native/virtual_power.py --suite writes --accel hvf \
  --kernel /Applications/Docker.app/Contents/Resources/linuxkit/kernel \
  --rootfs "$HOME/ironhorse-guest/rootfs" \
  --worker target/aarch64-unknown-linux-musl/release/thixotrope-ironhorse-worker
```

The [controller](virtual_power.py) boots a fresh guest for each protocol and payload
size in sequence.
Each guest has 2 GiB RAM and a new 2 GiB ext4 state disk.
The guest verifies the device number of the mount against the block device it samples.
The disk uses ordered data mode and disables access time updates.
The read-only boot image, temporary files and console output are outside that disk.

The [benchmark](../../../../packages/thixotrope/scripts/measure-ironhorse-checkpoints.mjs)
uses the durable transport, filesystem store and native worker.
The legacy control suppresses the incremental capability on the lock helper reply.
The two modes differ in restore strategy, publication and shutdown.
Their difference measures the complete protocols.
Neither mode includes a production hub, network, scheduler or other sessions.

Each sample starts and ends by flushing the filesystem and waiting for outstanding
I/O to drain.
The [Linux counters](https://docs.kernel.org/block/stat.html) measure writes completed
on the guest disk, including ext4 metadata and journal activity.
The recorded time excludes those measurement barriers.
The [checker](device_writes.py) verifies the case inventory, state and operation
counts and computes byte totals from the raw sector deltas.
No control is subtracted.
Elapsed time is informational.


## December 13, 2026 observations

The [raw observations](evidence/device-writes.json) contain 72 samples in 24 cases.
The controller records the guest configuration and the hashes of the release worker,
driver and checker.
Each active row gives total bytes written across five complete wake and sleep cycles.
Each dirty cycle includes one durable delivery.
The sparse edits touch five different interior bytes and retain their neighbors.
A fresh worker verified the stored values after each case.

| Retained payload | Work per wake | Legacy bytes | Incremental bytes |
| --- | --- | ---: | ---: |
| 16 MiB | None | 172,257,280 | 245,760 |
| 16 MiB | Increment counter | 172,994,560 | 2,211,840 |
| 16 MiB | Edit one byte | 172,920,832 | 2,138,112 |
| 100 MiB | None | 1,060,122,624 | 245,760 |
| 100 MiB | Increment counter | 1,060,851,712 | 2,207,744 |
| 100 MiB | Edit one byte | 1,060,802,560 | 2,134,016 |

For each active row the legacy protocol started ten workers, copied ten heaps and
hashed ten heaps.
The incremental protocol started five workers and copied and hashed no heaps.
With no delivery it made no checkpoint request or journal or metadata write.
Even so, each clean incremental cycle wrote 49,152 bytes at both sizes.
The block counters alone cannot identify the files behind those writes.

Both protocols recorded zero bytes during each 25-second observation with the worker
asleep or awake and receiving no input.
Each of these windows and each no-op control recorded one completed write request and
one flush with no sectors transferred.
Those observations leave the service's reported idle writes unexplained.

The [final-byte experiment](../../../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md#measuring-a-final-byte-edit)
measured the payload submitted to SQLite for a different edit.
That count excludes the other rows, WAL, host state and filesystem work included here.
This run measures a virtual block device with guest flushes enabled.
Physical media writes and the production service's write rate require separate measurements.

## Investigating the clean cycle

Use a separate diagnostic run to narrow down the remaining writes.
First repeat an unchanged transport cycle with the original measurement barriers.
Record the main file and SQLite sidecars before wake, at readiness and after sleep.
Do not flush at readiness in this comparison.
An intermediate flush can force temporary files to disk before SQLite removes them.

Repeat with the same native worker launched directly against the closed, published
fixture, using the same arguments and lease.
Verify its token, disconnect without a request, wait for exit and check the counters.
Include a no-operation control.
Use a fresh transport to verify the retained value after these observations.
A matching cost would locate the work below the transport.
Observing transient files alone cannot identify which blocks reached the disk.

### Exploratory results on December 13

A temporary variant of the counting benchmark made five transport cycles followed
by five direct worker cycles at each size.
The [observations](evidence/clean-wake-study.json) include the worker and diagnostic
script digests, raw counters, guest configuration and file observations.
The script was a local probe and is outside the regular `writes` suite.
For direct launches the probe reused the last clean launch's executable, arguments
and options, including the lease, and sent EOF on the worker's standard input after
checking its ready token.
It checked the exit status and the absence of extra replies.

| Retained payload | No-op bytes | Bytes per transport cycle | Bytes per direct cycle |
| --- | ---: | ---: | ---: |
| 16 MiB | 0 | 49,152 | 49,152 |
| 100 MiB | 0 | 49,152 | 49,152 |

All 20 cycles had the same sector delta.
The main database kept the same inode, size, allocated block count and modification time.
An empty WAL and a 32,768-byte shared memory file appeared at readiness and were
absent before wake and after shutdown.
Launching the worker alone reproduced the writes without a transport checkpoint.
The experiment does not apportion the bytes between SQLite sidecars, other files
and ext4 metadata or explain writes during periods without any wakes.
