#!/usr/bin/env bash
# Run the checked-in fuzz seed corpus through each arm's engine side with
# debug assertions and overflow checks armed, and fail on any panic
# (tests/corpus_panic_floor.rs). The release profile, which the libFuzzer
# lane builds, leaves debug assertions off; this is the lane that holds them.
#
# The ordinary `cargo test -p ironhorse-fuzz` already runs the same test
# under the dev profile. This script runs it alone and pins both settings, so
# a later change to the workspace's dev profile cannot quietly disarm it.
set -euo pipefail

cd "$(dirname "$0")/../.."

export CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=true
export CARGO_PROFILE_DEV_OVERFLOW_CHECKS=true
# The arms spawn their own threads of the engine's contract stack; this
# covers the harness thread as the oracle-linked CI step does.
export RUST_MIN_STACK="${RUST_MIN_STACK:-33554432}"

exec cargo test --locked -p ironhorse-fuzz --test corpus_panic_floor "$@"
