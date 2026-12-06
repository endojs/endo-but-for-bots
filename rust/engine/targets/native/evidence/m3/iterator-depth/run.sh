#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "${1:?usage: run.sh /path/to/endo}" && pwd -P)
evidence=$(cd "$(dirname "$0")" && pwd -P)
revision=3d7f47ad564d9cb07cbaa4dd61a853ded5c55b0a
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-m3-iterator-depth.XXXXXX")
printf 'Scratch workspace: %s\n' "$scratch"

git -C "$repo" archive "$revision" Cargo.toml Cargo.lock rust | tar -x -C "$scratch"
gzip -dc "$evidence/observer.patch.gz" | git -C "$scratch" apply -

# The primary checkout supplies read-only build prerequisites omitted by git
# archive. The probe neither builds nor modifies them in the checkout.
mkdir -p "$scratch/c"
ln -s "$repo/c/moddable" "$scratch/c/moddable"
for bundle in archive_text_endowments.js ses_boot.js worker_bootstrap.js daemon_bootstrap.js; do
  prerequisite="$repo/rust/endo/xsnap/src/$bundle"
  test -r "$prerequisite"
  ln -s "$prerequisite" "$scratch/rust/endo/xsnap/src/$bundle"
done
cd "$scratch"
CARGO_TARGET_DIR="$scratch/target" RUST_MIN_STACK=33554432 \
  cargo +1.91.1 test --offline --locked -p endo --features native-delivery \
  --test m3_iterator_depth_probe -- --nocapture 2>&1 | tee "$scratch/probe.log"
