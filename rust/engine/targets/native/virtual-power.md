# Reproduce the virtual power tests on Apple silicon

The guest uses QEMU 11.1.2 with HVF, the ARM64 LinuxKit 7.0.14 kernel from
Docker Desktop 4.100.0 (246961), Ubuntu Base 24.04.5 with glibc 2.39,
Node.js 22.23.4, and Debian's static BusyBox 1.35.0.
The controller requires Python 3.11 or newer and Homebrew e2fsprogs (tested with 1.47.4).
It gives the guest a read-only system disk on `/dev/vdb`, a writable trial
disk on `/dev/vda`, and loopback-only networking.
This LinuxKit build has external initramfs support disabled.

The [test vectors](../../spec/registries/worker-virtual-power-vectors.md) define the
expected records at each interruption.
This is a separate test from `specgraph worker-check`.
It needs about 6 GiB of temporary disk space and 1.5 GiB of guest RAM.
The host creates all writable images in a private temporary directory and removes
them when the test exits.
Only run the guest init script as PID 1 in this VM.

## Prepare the guest files

Use a new directory outside the checkout and pass its `rootfs` subdirectory to `--rootfs`.
The Ubuntu archive provides the shell, mount tools, dynamic loader, and shared libraries.

```sh
(
  set -eu
  guest_dir="$HOME/ironhorse-guest"
  mkdir -m 700 "$guest_dir"
  cd "$guest_dir"

  ubuntu=ubuntu-base-24.04.5-base-arm64.tar.gz
  node=node-v22.23.4-linux-arm64
  busybox='busybox-static_1.35.0-4+deb12u1+b1_arm64.deb'
  kernel=/Applications/Docker.app/Contents/Resources/linuxkit/kernel

  curl -fSLO "https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/$ubuntu"
  curl -fSLO "https://nodejs.org/dist/v22.23.4/$node.tar.xz"
  curl -fSLO "https://deb.debian.org/debian/pool/main/b/busybox/$busybox"

  shasum -a 256 -c <<SUMS
a91d5a93010193712d346d761372b7c9db6dfcf093893161c64ca107f05914f2  $ubuntu
6287aa46b6c375d816e63ae66d024fbbfd70404825aabdfdf898a970871d2f4b  $node.tar.xz
732c9135564fc71337e0e05fb4da4d11e6c28c1834bce3e405e575afef2a52f5  $busybox
4789bdd6b4ef934b5ece2d828b3b682dca74da399aabdbffa0b726a68bec3c52  $kernel
SUMS

  mkdir rootfs
  bsdtar -xf "$ubuntu" --no-same-owner -C rootfs
  mkdir -p rootfs/opt/node/bin rootfs/usr/local/bin
  mkdir -p rootfs/app rootfs/dev rootfs/proc rootfs/state rootfs/sys rootfs/tmp
  bsdtar -xf "$node.tar.xz" --no-same-owner --strip-components 1 \
    -C rootfs/opt/node "$node/bin/node"
  ar -p "$busybox" data.tar.xz > busybox-data.tar.xz
  bsdtar -xOf busybox-data.tar.xz ./bin/busybox > rootfs/usr/local/bin/busybox
  chmod 755 rootfs/usr/local/bin/busybox
)
```

## Run the controller

Build the Linux ARM64 worker from this checkout with Rust 1.91.1, the
`aarch64-unknown-linux-musl` target and a matching C compiler for bundled SQLite.
The measured cross-build used Zig 0.15.2 (`zig cc -target aarch64-linux-musl` and
`zig ar`) and Rust's `rust-lld` linker with `-C linker-flavor=ld.lld`.
On a configured builder, run from the repository root.

```sh
cargo build --locked --release -p thixotrope-ironhorse-worker --target aarch64-unknown-linux-musl
```

Pass the resulting `target/aarch64-unknown-linux-musl/release/thixotrope-ironhorse-worker`
to the controller.
On the Mac, install the workspace dependencies and build both bundles at the same revision.
Run the following commands from the repository root.
The controller stages `/init` and `/app` in a copy of the guest tree and creates fresh raw images.
The guest init mounts ext4 at `/state` and tmpfs at `/tmp`, and brings up loopback with BusyBox.

```sh
corepack yarn install --immutable
corepack yarn workspace @endo/thixotrope build:ironhorse-bundles
PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
  python3 -B rust/engine/targets/native/virtual_power.py --accel hvf \
  --kernel /Applications/Docker.app/Contents/Resources/linuxkit/kernel \
  --rootfs "$HOME/ironhorse-guest/rootfs" \
  --worker target/aarch64-unknown-linux-musl/release/thixotrope-ironhorse-worker
```

The controller writes progress to stderr.
A completed journal trial prints JSON even when the checker rejects the observations.
Check the exit status and the report's `invalid` field before using the results.
The report includes SHA-256 digests for the staged worker, bundles and test fixtures.
A fresh run creates new filesystem identifiers, heap tokens and references.
Compare the decisions, sequences and counts across runs.
The controller copies closed seed disks to isolate cases.
Those test setup copies are outside the measured worker path.

## Private journal transitions

The [four interruption cases](../../spec/registries/worker-virtual-power-vectors.md#interrupt-the-private-heaps-journal-changes)
exercise the [private publication experiment](device-writes.md#first-publication-with-the-release-worker).
Production continues to use WAL throughout.
Build a separate ARM64 Linux executable in a temporary directory using the
cross toolchain above.
Set `CC_ARM64` to the path of its C compiler or compiler wrapper and
`SQLITE_INCLUDE` to the bundled SQLite header directory.
Apply the candidate and the stage hooks only.
All reservations here use the worker's ordinary token source.

```sh
set -eu
d=$(mktemp -d)
e="$PWD/rust/engine/targets/native/experiments"
w=thixotrope-ironhorse-worker
target=aarch64-unknown-linux-musl
git archive HEAD Cargo.toml Cargo.lock rust-toolchain.toml rust | tar -xf - -C "$d"
"$CC_ARM64" -std=c11 -O2 -Wall -Wextra -Werror -I "$SQLITE_INCLUDE" \
  -c "$e/publication-power.c" -o "$d/probe.o"
(
  cd "$d"
  git apply "$e/first-publication.patch"
  git apply "$e/publication-cuts.patch"
  cargo rustc --locked --release --target "$target" --target-dir "$d/target" \
    -p "$w" --bin "$w" -- -C "link-arg=$d/probe.o"
)
PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
  python3 -B rust/engine/targets/native/virtual_power.py --suite publication --accel hvf \
  --kernel /Applications/Docker.app/Contents/Resources/linuxkit/kernel \
  --rootfs "$HOME/ironhorse-guest/rootfs" \
  --worker "$d/target/$target/release/$w" > "$d/publication.json"
```

The [probe](experiments/publication-power.c) checks the SQLite header on the
main file selected for the first closing checkpoint.
It waits for a successful write of the new mode's version bytes during the
matching stage.
In particular, the seed WAL fold can write page one with the **old** versions.
That write cannot trigger the DELETE interruption.
For the post-sync cuts the probe must also observe a successful main file sync.
The worker stops inside the VFS method before SQLite can continue.
The daemon checks the PID, boundary and stopped process state.
The host then terminates the guest.

The [recorded run](evidence/virtual-power-publication.json) used 13 boots.
One prepared the closed seed and each copy used three boots for interruption,
recovery and another ordinary restart.

| Header change | Interruption | Replayed on recovery | Replayed on restart | Counts on both reads |
| --- | --- | ---: | ---: | --- |
| WAL to DELETE | Before sync | 6 | 0 | 1, 1 |
| WAL to DELETE | After sync | 6 | 0 | 1, 1 |
| DELETE to WAL | Before sync | 6 | 0 | 1, 1 |
| DELETE to WAL | After sync | 6 | 0 | 1, 1 |

All four interruptions left the same complete journal digest, with no
published heap or pending snapshot for the owner.
The [checker](power_oracle.py) compares that journal at remount and startup
and verifies publication of a fresh heap followed by direct resume.
The consumer therefore had enough input to repeat the work in every case.
The test does not determine which private pages survived or establish the
behavior of physical storage on power loss.

Recheck the saved guest records without building the worker or running QEMU.

```sh
python3 -B -m unittest discover -s rust/engine/targets/native -p test_first_publication.py
```

## Background writeback

Run the ordinary release command again with `--suite writeback`.
Use the same worker binary and a fresh guest disk for each workload.
The [survivor cases](../../spec/registries/worker-virtual-power-vectors.md#background-writeback-before-interruption)
use ten boots, including two waits of at least 45 seconds.
They leave the daemon stopped before the first heap directory sync and before
the first destination append can be synced or accepted.

The guest checks the daemon's stopped state in `/proc` before and after each wait.
It compares application state across the wait and records the kernel settings.
Only the test driver reads and hashes snapshot files here.
The controller kills the VM after the wait without requesting a flush.
The second interruption during journal recovery still happens immediately.
The check fails if the required heap or journal line disappears.
This is stricter than the ordinary suite, which accepts either outcome at these cuts.

The report contains the boot records used to check both recoveries.
To rerun the checks on the saved report without a guest, run from the repository root.

```sh
python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_writeback_evidence.py'
```

### December 13 survivor observations

The [recorded writeback trial](evidence/virtual-power-writeback.json) used the same
release worker and guest driver as the immediate controls below.
The kernel reported 30 seconds for dirty page expiration and 5 seconds between
writeback checks.
The following results describe what survived each fresh mount.
They do not identify the kernel operation that wrote the data.

| Boundary before sync | Immediate stop | Time stopped before VM loss | Delayed stop |
| --- | --- | ---: | --- |
| First heap rename | File absent | 45,047 ms | Matching file SHA-256 |
| First destination append | Header only | 45,045 ms | Matching journal SHA-256 and complete line |

The daemon ignored the surviving unpublished heap, booted fresh and replayed all six
inputs, including the increment at index 4.
It published a different heap and resumed that checkpoint without replay.
Both reads returned one.
This checks whether the orphan affected recovery.
It leaves reclamation of that file unmeasured.

The hub still owned the first queued frame when the destination journal remounted
with the same complete line.
The next interruption came after syncing that file and before syncing its directory.
The second remount preserved the same journal and queue.
The destination accepted sequences 3 through 5, and both reads returned one increment
and exactly the three markers `sync`, `job`, `nested` in order.

## Short destination appends

Run the ordinary release command with `--suite short-append`.
The [short append vectors](../../spec/registries/worker-virtual-power-vectors.md#short-destination-appends)
use ten boots, including four abrupt stops, and two 45-second waits.
The control and both trials start from independent copies of the same closed seed.
The test fixture shortens the first destination append and reports an error before
sync or acceptance.
This models two specific short writes.
It leaves the production journal and recovery implementation unchanged.

The daemon stops again immediately after syncing the replacement file and renaming
it over the recorder journal, before syncing the directory.
The checker derives the possible file images from the original absolute base
and the control's ordered marker bytes and sequence numbers.
It checks the raw journal digest separately from the parsed entries.
The [offline check](test_writeback_evidence.py) rechecks both trials using the
[recorded observations](evidence/virtual-power-short-append.json).

### December 13 repair observations

The first remount retained the short write in both trials.
Here are the lengths in bytes of the images whose SHA-256 digests matched the observations.
They include the 11-byte header at absolute position 2.

| Omitted ending | First remount | After repair rename | Second remount | After recovery |
| --- | ---: | ---: | ---: | ---: |
| Newline | 119 | 120 | 119 | 342 |
| Closing brace and newline | 118 | 11 | 118 | 342 |

Neither repair rename survived the second interruption.
In the first trial the complete object retained its sequence and recovery restored
the missing delimiter.
In the other trial the incomplete object contributed no sequence and the hub
retried its queued copy.
In both trials the complete recovered journal matched the uninterrupted control.
The destination accepted sequences 3 through 5 in order.
Both the recovery read and the following restart returned one increment and exactly
`sync`, `job`, `nested`.
The immediate suite accepts either the old image or the exact replacement.

## Survival of a repaired journal

Repeat the ordinary release command with `--suite repair-writeback`.
The [additional trial](../../spec/registries/worker-virtual-power-vectors.md#survival-of-a-repaired-journal)
keeps the immediate suite independent.
It makes ten boots from its own closed seed, including a control and four
abrupt stops.
The [guest](../../../../packages/thixotrope/test/ironhorse/virtual-power.mjs)
waits for background writeback at both the short append and the repair rename.
At the latter boundary the [daemon fixture](../../../../packages/thixotrope/test/ironhorse/process-daemon.mjs)
checks that the replacement has been synced and closed.
It stops after the rename succeeds and before control returns to the production
[atomic write](../../../../packages/thixotrope/src/platform/node/sync-files.js)
for the directory sync.
The observer checks the stopped process and unchanged state at both ends of each
wait without requesting a flush.

The [recorded guest](evidence/virtual-power-repair-writeback.json) used an ext4
state volume with ordered data and guest flushes enabled.
The dirty expiry and writeback intervals were 30 and 5 seconds.
Each remount observation preceded daemon startup.
The saved immediate and delayed runs have matching worker, bundle, kernel,
controller, guest driver, daemon fixture and checker hashes.
Their root images and test state were created independently.
The offline comparison requires both rename outcomes in this recorded pair.
A fresh immediate run can still legitimately find either image.

| Omitted ending | First wait | First remount bytes | Repair wait | Second remount bytes | Recovered bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Newline | 45,017 ms | 119 | 45,041 ms | 120 | 342 |
| Closing brace and newline | 45,034 ms | 118 | 45,038 ms | 11 | 342 |

Both replacements survived.
In the first case the complete marker was already present with its delimiter.
In the second only the header at position 2 remained.
The checker matched each digest to the independently reconstructed bytes,
including the terminal newline.
The durable queue still included the first marker.
Both recovered journals matched their control with sequences 3 through 5 in
order, and both reads returned a count of one and the same three markers.
The ordinary restart made no further source dispatch.

Use `rust/engine/spec/specgraph trace IH-RECOVERY-INPUT-1` for the production
operations and `IH-RECOVERY-EFFECT-1` for the matching replay and queue checks.
Recheck the recorded trials without starting a VM.

```sh
python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_writeback_evidence.py'
```

The delayed trial requires the replacement on both remounts after repair.
Finding the old image would leave this particular test unmet even if recovery
worked correctly.
Neither the observed waits nor the two outcomes guarantee persistence of an
unsynced rename on another machine.
The fixture injects short appends and interrupts the guest while the host
remains powered.

## Run the SQLite probe separately

The [probe builder](../../../thixotrope-ironhorse-worker/tests/sqlite-fault/build.py)
links the test VFS into a separate executable with its own temporary Cargo target.
Use the same Cargo cross environment as for the ordinary build.
Set `CC_aarch64_unknown_linux_musl` to the compiler executable for that target.
For the recorded run this was a wrapper calling `zig cc -target aarch64-linux-musl`.
The wrapper removed the redundant Rust-style target argument from the C build.
The archiver wrapper ran `zig ar`.
The following commands locate the SQLite header bundled with the locked dependency
and build the test executable.

```sh
(
  target=aarch64-unknown-linux-musl
  set -- "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/libsqlite3-sys-0.28.0/sqlite3
  test "$#" -eq 1 && test -f "$1/sqlite3.h" || exit 1
  sqlite_include=$1
  python3 -B rust/thixotrope-ironhorse-worker/tests/sqlite-fault/build.py \
    --target "$target" --cc "$CC_aarch64_unknown_linux_musl" \
    --sqlite-include "$sqlite_include" --output target/worker-sqlite-probe
)
```

Run the controller with that executable for every boot of the probe suite.

```sh
PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
  python3 -B rust/engine/targets/native/virtual_power.py --accel hvf --suite sqlite \
  --kernel /Applications/Docker.app/Contents/Resources/linuxkit/kernel \
  --rootfs "$HOME/ironhorse-guest/rootfs" --worker target/worker-sqlite-probe
```

Only the selected owner's checkpoint request arms the probe.
The [test VFS](../../../thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c)
identifies the WAL commit frame from the header, salts and completed payload.
For both folds it also observes the subsequent WAL sync and SQLite checkpoint notification.
It records the boundary on guest tmpfs and stops the writer before returning to SQLite.
The daemon checks the trace and the stopped state of that worker PID before reporting
the boundary to the external controller.
The [checker](power_oracle.py) verifies the trace against the expected phase,
then checks recovery from the original disk on a fresh guest.
The ordinary worker and the probe must never alternate on one state disk.

## Repeat after checking the WAL name on reopen

The December 13 rerun exercised the [early directory check](../../spec/registries/worker-storage-fault-vectors.md#wal-creation-on-reopen)
with the same LinuxKit ext4 configuration described below.
The ordinary release worker had SHA-256
`fd228c3b55c81d3ddc0b44064611afc69badf26ca1dd13de20f20bb00271db47`.
The SQLite test worker had SHA-256
`ca8ce7e52175b285f89e252840b91e9384006e8b55446ccc47c5ae7458f6ba59`.
The archived reports linked below describe the earlier runs.
Rebuild both workers and rerun these suites for a new binary or boot bundle.

| Suite | Boots | Abrupt stops | Observed recovery |
| --- | ---: | ---: | --- |
| `ordinary` | 25 | 9 | The lost initial rename needed six inputs, the prepared intent needed two, and the committed heap needed none. |
| `sqlite` | 17 | 6 | Before WAL sync the old cut needed two inputs. After sync and during the published fold the new cut needed none. |
| `flush` | 9 | 4 | The interrupted wait selected the predecessor. The released control selected the successor. |
| `partial-fold` | 4 | 1 | The mixed page and intact WAL recovered the published cut of six without replay. |

Each counter check returned one on two successive reads after interruption.
The final restart replayed no inputs.
The host retained power during every trial.

## Repeat with the batched text decoder

The earlier guest interruption reports used the boot bundle with SHA-256
`56a9be7ae9a6b119ff43e5960eee325c9a6c8cac4f7ade2ab495c1ed32c58a82`.
After the [inbound text decoder change](../../../../packages/thixotrope/designs/ironhorse-incremental-checkpoints.md#inbound-text-delivery),
all four suites passed on fresh LinuxKit ext4 state with boot SHA-256
`2832dd3dc3f1cb731432725580298540c21a6f9c0c852b8ade61ea3f287bb3b4`.
The peer SHA-256 remained `8b125af6c464254944a965311cae763c4f5d933513005b70c69f07b4d3f573dd`.
The Linux worker and SQLite probe also matched their earlier digests.

Rebuild the boot bundles and use the ordinary worker for `ordinary` and the SQLite
probe for `sqlite`, `partial-fold` and `flush`, with a separate output for each suite.
Run them serially using the same LinuxKit kernel and root filesystem.
The rerun used `--accel hvf --timeout 150` in each invocation.

| Suite | Boots | Abrupt stops | Observed recovery |
| --- | ---: | ---: | --- |
| `ordinary` | 25 | 9 | The lost first rename replayed six inputs, the prepared intent replayed two, and the committed heap replayed none. The destination received sequences 3 through 5 in order. |
| `sqlite` | 17 | 6 | The old cut replayed two inputs before WAL sync. The new cut after sync and after the published fold replayed none. |
| `partial-fold` | 4 | 1 | The mixed main page and intact WAL recovered the published cut of six without replay. |
| `flush` | 9 | 4 | The interrupted flush selected the predecessor and replayed two inputs. The released control selected the successor without replay. |

The counter results, replay counts and destination ordering matched the earlier controls.
The counter returned one on both recovery reads and the final restart replayed no inputs.
These runs check guest interruption with the new boot identity on fresh state.

## December 13, 2026 observations

The [ordinary release](evidence/virtual-power.json) ran 25 boots with nine abrupt stops.
The [SQLite probe](evidence/virtual-power-sqlite.json) ran 17 boots with six abrupt stops.
The host killed QEMU on the guest's boundary signal, then attached the same raw disk
to a fresh guest with an empty page cache.
The state disk was a 512 MiB journaled ext4 volume mounted with `data=ordered`.
The virtio block device used writeback caching with guest flush requests enabled.

The guest compared each counter replay with the exact sequence of encoded inputs
read from the journal before daemon startup.
The controller independently checked the replay length against the selected cut.
Every counter case returned one increment twice and replayed zero inputs on the final boot.

| Interruption | Selected heap on recovery | Inputs replayed |
| --- | --- | ---: |
| First fold after writing one 4,096-byte main page | Fresh | 6 |
| First heap rename before directory sync | Fresh | 6 |
| Before the WAL commit frame sync | Predecessor at 2 | 2 |
| After successful WAL sync, before returning to SQLite | Successor at 4 | 0 |
| First main page write after journal trimming | Successor at 6 | 0 |

The [published fold](../../spec/registries/worker-virtual-power-vectors.md#fold-after-journal-trimming)
uses a separate seed that reads the counter at zero before shutting down.
The extra read puts its starting cut at 4.
The journal captured before the checkpoint contained the increment at index 4
and ended at 6.
By the interruption, the consumer had published the successor and removed both entries.
The outbound base and hub watermark were 8 and the hub delivery position was 6.

The probe saw the commit sync, a second WAL sync for the fold, SQLite's checkpoint
notification and a 4,096-byte main file write at offset zero.
It stopped before the main file sync.
On remount the journal still started and ended at 6.
The worker reported the exact reserved successor token at the original reference.
The counter was one there and after a second ordinary restart, with no input replay
on either boot.
The first page write may have remained in the lost kernel cache.
This run cannot establish which part of that page reached the disk.

In the immediate test the first renamed file disappeared on remount.
Both first-publication cases retained the entire journal, including the increment at index 4.
They booted without a heap reference, published a fresh checkpoint and resumed it directly.
The [delayed test](#background-writeback) covers the surviving file.

The pre-sync result differs from the
[same-host worker exit](../../spec/registries/worker-storage-fault-vectors.md#writer-exit-before-wal-sync),
where the host kernel retained the unsynced bytes.
Before sync either intact record is admissible.
The post-sync case requires the successor.
Both sync cases interrupted recovery again immediately after recording the selection.

- After saving the intent before requesting commit, recovery chose the predecessor
  at position 2 and replayed two inputs.
  After the commit reply, it chose the successor at position 4.
  Both choices survived another interruption immediately after recording the decision.
- The unsynced promotion rename disappeared on remount.
  The previous record and matching intent survived, so recovery used the committed
  successor at position 4.
  The synced promotion survived the separate stop before journal trimming.
- The first destination line disappeared while the hub retained its queued copy.
  Recovery stopped again after syncing the header-only journal and before syncing
  its directory.
  On the next boot the source input and numbered batch matched the control byte for byte.
  The destination accepted sequences 3 through 5.
  Both guest reads returned one increment and exactly `sync`, `job`, `nested` in order.

The host and its caches remained powered.
The [open checks](../../spec/holes/worker-recovery-power-loss.md) include
physical power loss.

## Partial main page after trimming

Build the Linux SQLite probe above and use the same binary throughout this suite.

```sh
PATH="/opt/homebrew/opt/e2fsprogs/sbin:$PATH" \
  python3 -B rust/engine/targets/native/virtual_power.py --accel hvf --suite partial-fold \
  --kernel /Applications/Docker.app/Contents/Resources/linuxkit/kernel \
  --rootfs "$HOME/ironhorse-guest/rootfs" --worker target/worker-sqlite-probe
```

The [recorded run](evidence/virtual-power-partial-fold.json) starts with the same
published counter as the whole-page trial.
The interrupted daemon had already published the successor at cut 6 and trimmed
the two inputs, including the increment at index 4.
After the WAL commit sync, the fold WAL sync and SQLite's checkpoint notification,
the test VFS allowed ten complete page writes.
It then wrote the first 1,024 bytes of page 880 at file offset 3,600,384.
It flushed that prefix explicitly before stopping inside the write call.
The test flush is distinct from the sync SQLite would request after copying all pages.

The guest read the predecessor before starting the daemon.
The last committed frame for page 880 began at WAL offset 41,232.
Of the 4,096 bytes on the page, six in the prefix and 303 in the suffix
differed between the two versions.
The [offline check](power_oracle.py) reconstructs the page with the new prefix
and the old suffix and compares its digest with the cut and first remount.
The controller supplied only the page offset and size to the recovery guest.
Before starting the daemon, that guest read the same mixed page and the same WAL.
Both restarts resumed at the expected token for that boot and returned one without replay.
The injected write establishes recovery for this specific file state.
A physical power interruption may leave different bytes on storage.

Run the saved evidence and rejection checks without QEMU from the repository root.

```sh
PYTHONPATH=rust/engine/targets/native python3 -B -m unittest \
  test_writeback_evidence.WritebackEvidenceTest.test_recorded_partial_fold \
  test_power_oracle.PartialFoldTest
```

## Pending WAL flush

Run the [pending flush vectors](../../spec/registries/worker-virtual-power-vectors.md#wal-sync-with-a-pending-virtual-device-flush)
using the probe built above.
This suite depends on the LinuxKit ARM64 syscall ABI, ext4 journal and block
tracepoints, tracefs, the `jbd2_log_wait_commit` kprobe and QEMU's blkdebug driver.

```sh
PATH="$(brew --prefix e2fsprogs)/sbin:$PATH" \
  python3 -B rust/engine/targets/native/virtual_power.py --accel hvf --suite flush \
  --kernel /Applications/Docker.app/Contents/Resources/linuxkit/kernel \
  --rootfs "$HOME/ironhorse-guest/rootfs" --worker target/worker-sqlite-probe
```

The controller makes two copies of the same closed seed.
On each copy the probe stops the writer after the full commit frame has been written.
The daemon remains stopped before promotion.
The [controller](virtual_power.py) arms a tagged `flush_to_os` breakpoint on the
state volume through [QEMU's monitor](flush_gate.py).
The [guest](../../../../packages/thixotrope/test/ironhorse/flush-witness.mjs)
starts tracing and resumes the writer into SQLite's native sync.
It waits for guest submission before the controller waits for QEMU to confirm
the breakpoint.
Only then does the guest capture the blocked thread's syscall, WAL descriptor,
kernel stack and trace while the device request remains suspended.

The [offline check](flush_witness.py) follows the sync from the writer's thread and
WAL inode through its ext4 journal wait.
The transaction ID must match the commit on that device.
The committing thread must queue the only write requesting a preflush.
A kernel worker can issue the resulting device flush.
The trace must show the request with no completion, journal end or sync return.
A different kernel or filesystem can change this path and requires its own evidence.

The [December 13 run](evidence/virtual-power-flush.json) used nine boots and four abrupt stops.
For each trial the second stop came after recording the recovery decision and before
trimming the journal.

| First stop | Selected position | Replayed inputs on two reads | Counter on two reads |
| --- | --- | --- | --- |
| Release the request and observe successful native sync before returning to SQLite | 4 (successor) | 0, 0 | 1, 1 |
| Kill the VM with the request held | 2 (predecessor) | 2, 0 | 1, 1 |

Either intact checkpoint is admissible during an interrupted sync.
The observed rollback does not imply every device loses the same bytes.
The host, its cache and its disk remained powered.
Recheck both traces and the selected journal suffixes without starting QEMU.

```sh
python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_flush_witness.py'
```
