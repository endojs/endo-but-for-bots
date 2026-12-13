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
It needs about 5 GiB of temporary disk space and 1.5 GiB of guest RAM.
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

The controller writes progress to stderr and prints JSON only after every check passes.
The report includes SHA-256 digests for the staged worker, bundles and test fixtures.
A fresh run creates new filesystem identifiers, heap tokens and references.
Compare the decisions, sequences and counts across runs.
The controller copies closed seed disks to isolate cases.
Those test setup copies are outside the measured worker path.

## December 13, 2026 observations

The [run record](evidence/virtual-power.json) covers 21 boots including eight abrupt stops.
The host killed QEMU on the guest's boundary signal, then attached the same raw disk
to a fresh guest with an empty page cache.
The state disk was a 512 MiB journaled ext4 volume mounted with `data=ordered`.
The virtio block device used writeback caching with guest flush requests enabled.

- Before commit, recovery chose the predecessor at input position 2 and replayed.
  After the commit reply, it chose the successor at position 4.
  Both choices survived another interruption immediately after recording the decision.
- The unsynced promotion rename disappeared on remount.
  The previous record and matching intent survived, so recovery used the committed
  successor at position 4.
  The synced promotion survived the separate stop before journal trimming.
  Each case returned one increment on recovery and again on ordinary restart.
- The first destination line disappeared while the hub retained its queued copy.
  Recovery stopped again after syncing the header-only journal and before syncing
  its directory.
  On the next boot the source input and numbered batch matched the control byte for byte.
  The destination accepted sequences 3 through 5.
  Both guest reads returned one increment and exactly `sync`, `job`, `nested` in order.

The host and its caches remained powered.
The [open checks](../../spec/holes/worker-recovery-power-loss.md) include interruption
inside SQLite operations and physical device behavior.
