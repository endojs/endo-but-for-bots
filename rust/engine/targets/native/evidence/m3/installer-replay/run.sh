#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "${1:?usage: run.sh /path/to/endo /path/to/trace.log}" && pwd -P)
trace=${2:?usage: run.sh /path/to/endo /path/to/trace.log}
trace=$(cd "$(dirname "$trace")" && pwd -P)/$(basename "$trace")
evidence=$(cd "$(dirname "$0")" && pwd -P)
revision=6fa2c6fc06c0983657ef15bdde51e68f9fbe4bd2
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-installer-replay.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
git -C "$repo" archive "$revision" Cargo.toml Cargo.lock rust | tar -x -C "$scratch"

mkdir -p "$scratch/c"
ln -s "$repo/c/moddable" "$scratch/c/moddable"
for bundle in archive_text_endowments.js ses_boot.js worker_bootstrap.js daemon_bootstrap.js; do
  prerequisite="$repo/rust/endo/xsnap/src/$bundle"
  test -r "$prerequisite"
  ln -s "$prerequisite" "$scratch/rust/endo/xsnap/src/$bundle"
done

cd "$scratch"
git apply rust/engine/targets/native/evidence/m3/iterator-pending-install/instrumentation.patch
python3 -B "$evidence/instrument.py"
cp "$evidence/probe.rs" rust/endo/tests/installer_replay_probe.rs

RUST_MIN_STACK=33554432 cargo +1.91.1 test --offline --locked -p endo \
  --features native-delivery --test installer_replay_probe -- --nocapture >"$trace" 2>&1
