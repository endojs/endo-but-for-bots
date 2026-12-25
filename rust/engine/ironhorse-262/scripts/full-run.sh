#!/usr/bin/env bash
# full-run.sh — the one-command, bounded, resumable, parallel full-test262
# sweep of the Ironhorse engine, oracle-locked to XS (maintainer request,
# designs/ironhorse-test262-convergence.md). It runs the authoritative test262 scope
# against Ironhorse and emits both a stable machine-readable `report.json` and a
# self-contained static `report.html` (drop-in for kriscendobot gh-pages).
#
# Design of the run (why it is shaped this way):
#   * BOUNDED PROCESS LIFETIME. The XS oracle retains process RSS across the tens of
#     thousands of machine create/destroy cycles a whole-tree run makes, so the
#     tree is partitioned into case-count-capped batches and EACH batch is its own
#     `endot-ih` process — every batch frees the oracle's RSS on exit, and
#     a watchdog prevents an unmetered oracle call from holding a worker forever.
#   * RESUMABLE. Each batch writes one JSON file; an interrupted run leaves the
#     completed files on disk and a re-run (same command) skips them.
#   * DETERMINISTIC. Discovery, batching, and aggregation are sorted; case
#     ordering and totals are stable for the same corpus + engine.
#
# Usage:
#   full-run.sh [--test262-dir DIR] [--subtree PREFIX] [--staging] [--output DIR]
#               [--jobs N] [--oracle on|off] [--no-fetch]
#               [--expectations-dir DIR | --update-expectations-dir DIR]
#               [--known-failures FILE] [--exceptions FILE] [--grade normal|strict]
#               [--update-known-failures FILE]
#
#   --test262-dir DIR  an existing test262 checkout (a root with test/ and
#                      harness/). Default: clone tc39/test262 at the pinned
#                      revision (TEST262_REVISION) into <output>/test262-src.
#   --subtree PREFIX   restrict the sweep to a subtree, e.g. built-ins/Proxy.
#                      Default: the whole test/ tree, less staging/.
#   --staging          sweep test262's staging/ tree alone, the scope the
#                      whole tree excludes and scores apart: its own shards
#                      and manifest (expectations/staging/) and its own
#                      known-failures list (expectations/known-failures-staging.txt).
#                      Its spec grade is informational: reported, never a
#                      failing sweep (designs/ironhorse-test262-grading-discipline.md,
#                      rollout step 3). With --subtree, PREFIX is under staging/.
#   --output DIR       output directory. Default:
#                      rust/engine/target/test262-report
#   --jobs N           batch parallelism. Default: min(nproc/2, 8). This bounds
#                      peak memory (concurrent oracle processes).
#   --oracle on|off    gate on the XS oracle (default on).
#   --case-timeout N   wall-clock seconds for each mode of a case, 1..3600
#                      (default 60).
#                      The batch watchdog remains an independent outer bound.
#   --no-fetch         do not clone; require --test262-dir.
#   --expectations-dir DIR  gate every batch against committed shards + manifest.
#                          With --subtree, the discovered batches must be a
#                          subset of the manifest, each with its shard.
#   --update-expectations-dir DIR  generate shards in a new output directory;
#                          write its manifest only after a complete sweep.
#                          Refused with --subtree: a baseline is whole-tree.
#   --known-failures FILE, --exceptions FILE, --grade normal|strict
#                      grade every batch on the spec grade (Iron Horse alone,
#                      designs/ironhorse-test262-grading-discipline.md) against
#                      the whole-tree records; a batch that misses the grade
#                      fails the sweep, as a ratchet drift does. The grade's
#                      totals and failing rows go to <output>/grade-summary.txt.
#   --update-known-failures FILE  write the sweep's spec-grade misses (less
#                      exception rows) as one sorted list, only after a
#                      complete sweep; a panic or interrupted row refuses it.
#
# NOTE: an indicative run at 14f26d0a6 on a 32-vCPU host with jobs=16 and the
# XS oracle enabled took 16m30s; later watchdog/quarantine changes and slower runners
# lower parallelism take longer. Publishing its output is a
# separate, deliberate act (a gh-pages commit); ordinary CI must not run it.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
crate_directory=$(cd "$here/.." && pwd)
repo_root=$(cd "$crate_directory" && git rev-parse --show-toplevel)
engine_directory="$repo_root/rust/engine"

# shellcheck source=/dev/null
source "$crate_directory/TEST262_REVISION"
# Re-affirm the sourced pins (validates the revision file and makes the
# assignment visible to static analysis).
TEST262_REPO="${TEST262_REPO:?TEST262_REVISION must define TEST262_REPO}"
TEST262_SHA="${TEST262_SHA:?TEST262_REVISION must define TEST262_SHA}"

test262_dir=""
subtree=""
staging=""
output="$engine_directory/target/test262-report"
jobs=""
oracle="on"
case_timeout=60
allow_fetch="yes"
expectations_dir=""
update_expectations_dir=""
known_failures_file=""
exceptions_file=""
grade_mode=""
update_known_failures_file=""

while [ $# -gt 0 ]; do
  case "$1" in
    --test262-dir) test262_dir="$2"; shift 2 ;;
    --subtree) subtree="$2"; shift 2 ;;
    --staging) staging="yes"; shift ;;
    --output) output="$2"; shift 2 ;;
    --jobs) jobs="$2"; shift 2 ;;
    --oracle) oracle="$2"; shift 2 ;;
    --case-timeout) case_timeout="${2:-}"; [ "$#" -ge 2 ] || { echo "full-run: --case-timeout needs seconds (1..3600)" >&2; exit 2; }; shift 2 ;;
    --no-fetch) allow_fetch="no"; shift ;;
    --expectations-dir) expectations_dir="$2"; shift 2 ;;
    --update-expectations-dir) update_expectations_dir="$2"; shift 2 ;;
    --known-failures) known_failures_file="$2"; shift 2 ;;
    --exceptions) exceptions_file="$2"; shift 2 ;;
    --grade) grade_mode="$2"; shift 2 ;;
    --update-known-failures) update_known_failures_file="$2"; shift 2 ;;
    -h|--help) sed -n '2,/^set -euo pipefail$/{ /^set -euo pipefail$/d; p; }' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) echo "full-run.sh: unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [ -z "$jobs" ]; then
  processor_count=$(nproc 2>/dev/null || sysctl -n hw.logicalcpu 2>/dev/null || echo 4)
  jobs=$(( processor_count / 2 )); [ "$jobs" -lt 1 ] && jobs=1; [ "$jobs" -gt 8 ] && jobs=8
fi
case "$jobs" in
  ''|*[!0-9]*) echo "full-run: --jobs needs a positive integer" >&2; exit 2 ;;
esac
if [ "$jobs" -eq 0 ]; then
  echo "full-run: --jobs needs a positive integer" >&2; exit 2
fi
if [ "$jobs" -gt 64 ]; then
  echo "full-run: --jobs must not exceed 64" >&2; exit 2
fi
case "$case_timeout" in
  ''|*[!0-9]*) echo "full-run: --case-timeout needs seconds (1..3600)" >&2; exit 2 ;;
esac
# Reject oversized decimal text before shell arithmetic can overflow.
if [ "${#case_timeout}" -gt 4 ]; then
  echo "full-run: --case-timeout needs seconds (1..3600)" >&2; exit 2
fi
case_timeout=$((10#$case_timeout))
if [ "$case_timeout" -lt 1 ] || [ "$case_timeout" -gt 3600 ]; then
  echo "full-run: --case-timeout needs seconds (1..3600)" >&2; exit 2
fi
if [ "$oracle" != "on" ] && [ "$oracle" != "off" ]; then
  echo "full-run: --oracle must be on or off" >&2; exit 2
fi

# Staging is its own scope: the whole tree never discovers it, and a staging
# sweep discovers nothing else.
case "$subtree" in
  staging|staging/*)
    if [ -z "$staging" ]; then
      echo "full-run: staging is scored apart; sweep it with --staging" >&2; exit 2
    fi
    ;;
  '')
    ;;
  *)
    if [ -n "$staging" ]; then
      echo "full-run: --staging takes a --subtree under staging/" >&2; exit 2
    fi
    ;;
esac
if [ -n "$expectations_dir" ] && [ -n "$update_expectations_dir" ]; then
  echo "full-run: choose either comparison or generation of expectation shards" >&2; exit 2
fi
if [ -n "$expectations_dir" ] && [ ! -f "$expectations_dir/manifest.txt" ]; then
  echo "full-run: expectation directory needs a committed manifest.txt" >&2; exit 2
fi
if [ -n "$update_expectations_dir" ] && [ -n "$subtree" ]; then
  echo "full-run: a subtree sweep cannot generate expectation shards; generate the whole tree" >&2; exit 2
fi
# A subtree gated against the whole-tree shards checks only the batches it
# discovers; the manifest still lists the rest, for the whole-tree gate.
expectations_mode=""
if [ -n "$expectations_dir" ]; then
  expectations_mode="whole"; [ -n "$subtree" ] && expectations_mode="subset"
fi
if [ -n "$update_expectations_dir" ]; then
  if [ -f "$update_expectations_dir/manifest.txt" ]; then
    echo "full-run: generate into a new directory, then review the complete baseline diff" >&2; exit 2
  fi
  mkdir -p "$update_expectations_dir"
fi
case "$grade_mode" in
  ''|normal|strict) ;;
  *) echo "full-run: --grade must be normal or strict" >&2; exit 2 ;;
esac
for record in "$known_failures_file" "$exceptions_file"; do
  if [ -n "$record" ] && [ ! -f "$record" ]; then
    echo "full-run: grade record not found: $record" >&2; exit 2
  fi
done
grading=""
if [ -n "$known_failures_file$exceptions_file$grade_mode$update_known_failures_file" ]; then
  grading="yes"
fi
# shellcheck source=expectation-shards.sh
source "$here/expectation-shards.sh"

mkdir -p "$output"
results="$output/results"
mkdir -p "$results"

echo "full-run: building the runner + report binaries (release)..." >&2
cargo build --locked --release --manifest-path "$engine_directory/Cargo.toml" \
  -p ironhorse-262 --bin endot-ih --bin ironhorse-262-report >&2
target_directory=${CARGO_TARGET_DIR:-$engine_directory/target}
target_triple_directory=""
[ -n "${CARGO_BUILD_TARGET:-}" ] && target_triple_directory="${CARGO_BUILD_TARGET}/"
xst_binary="$target_directory/${target_triple_directory}release/endot-ih"
report_binary="$target_directory/${target_triple_directory}release/ironhorse-262-report"

# The partition cap is single-sourced from the report binary (the same Rust
# `BATCH_CASE_LIMIT` discovery chunks on), so `--batch-size` and discovery can
# never drift out of agreement — raising/lowering the cap moves both at once.
batch_size=$("$report_binary" batch-size)
case "$batch_size" in
  ''|*[!0-9]*) echo "full-run: report binary returned a non-numeric batch-size: '$batch_size'" >&2; exit 2 ;;
esac

# Resolve or vendor the authoritative test262 corpus at the pinned SHA.
vendored="no"
if [ -z "$test262_dir" ]; then
  if [ "$allow_fetch" = "no" ]; then
    echo "full-run: --no-fetch given but no --test262-dir" >&2; exit 2
  fi
  vendored="yes"
  test262_dir="$output/test262-src"
  if [ ! -f "$test262_dir/harness/sta.js" ]; then
    echo "full-run: vendoring $TEST262_REPO @ $TEST262_SHA into $test262_dir" >&2
    mkdir -p "$test262_dir"
    git -C "$test262_dir" init -q
    corpus_top=$(git -C "$test262_dir" rev-parse --show-toplevel)
    if [ "$(cd "$corpus_top" && pwd -P)" != "$(cd "$test262_dir" && pwd -P)" ]; then
      echo "full-run: refusing to modify an enclosing repository while vendoring test262" >&2
      exit 2
    fi
    git -C "$test262_dir" remote add origin "$TEST262_REPO" 2>/dev/null || \
      git -C "$test262_dir" remote set-url origin "$TEST262_REPO"
    git -C "$test262_dir" fetch --depth 1 -q origin "$TEST262_SHA"
    git -C "$test262_dir" checkout -q "$TEST262_SHA"
  fi
fi
if [ ! -f "$test262_dir/harness/sta.js" ]; then
  echo "full-run: no test262 harness under $test262_dir" >&2; exit 2
fi
test_root="$test262_dir/test"

# Verify the corpus identity before using or publishing it.
# A published conformance report must state exactly which corpus produced it and
# must never assert an identity it did not verify. `git rev-parse HEAD` alone can
# ascend into an ENCLOSING repository (e.g. when --test262-dir points into a
# checkout that is not itself a git top-level), so we only trust a SHA when the
# repository top-level IS the corpus dir. A vendored checkout is additionally
# required to match the configured pin exactly and to be clean; a mismatch/dirty
# vendored tree is fatal (it would publish old work under a new pin). A
# unverifiable user-supplied directory is rejected.
canonical_path() { (cd "$1" 2>/dev/null && pwd -P) || printf '%s' "$1"; }
corpus_top=$(git -C "$test262_dir" rev-parse --show-toplevel 2>/dev/null || echo "")
if [ -n "$corpus_top" ] && [ "$(canonical_path "$corpus_top")" = "$(canonical_path "$test262_dir")" ]; then
  test262_sha=$(git -C "$test262_dir" rev-parse HEAD 2>/dev/null || echo unknown)
  corpus_dirty="no"
  [ -n "$(git -C "$test262_dir" status --porcelain 2>/dev/null)" ] && corpus_dirty="yes"
else
  # Not a git top-level at the corpus dir (a plain export, or an enclosing repo
  # we refuse to ascend into): the identity is unverifiable.
  test262_sha="unknown"
  corpus_dirty="unknown"
fi
if [ "$vendored" = "yes" ]; then
  if [ "$test262_sha" != "$TEST262_SHA" ]; then
    echo "full-run: vendored corpus HEAD ($test262_sha) does not match the configured pin ($TEST262_SHA); refusing to publish" >&2
    exit 2
  fi
  if [ "$corpus_dirty" = "yes" ]; then
    echo "full-run: vendored corpus at $test262_dir is dirty; refusing to publish an unverifiable identity" >&2
    exit 2
  fi
elif [ "$corpus_dirty" != "no" ] || [ "$test262_sha" = "unknown" ]; then
  echo "full-run: --test262-dir must be a clean git top-level so resume has a unique corpus identity" >&2
  exit 2
fi
if [ "$test262_sha" = "$TEST262_SHA" ]; then
  test262_ref="tc39/test262@${test262_sha:0:12}"
  corpus_verified=true
else
  # A clean, caller-supplied checkout is reproducible, but it is not evidence
  # that the corpus came from tc39 or is the configured corpus revision.
  test262_ref="unverified-corpus@${test262_sha:0:12}"
  corpus_verified=false
fi

# Record provenance once; the report re-emits it verbatim.
if ! git -C "$repo_root" diff --quiet HEAD -- rust/engine c/moddable; then
  echo "full-run: the engine or oracle tree is dirty; commit it before running a resumable sweep" >&2
  exit 2
fi
# The endo/Ironhorse *commit* under test — a resolvable HEAD commit, not the
# `HEAD:rust` subtree tree object (which no reader can resolve as a commit). The
# dirty-check above guarantees the rust engine tree matches this commit.
endo_sha=$(git -C "$repo_root" rev-parse HEAD)
moddable_sha=$(git -C "$repo_root/c/moddable" rev-parse HEAD)
moddable_pin=$(git -C "$repo_root" rev-parse HEAD:c/moddable)
if [ "$moddable_sha" != "$moddable_pin" ] || [ -n "$(git -C "$repo_root/c/moddable" status --porcelain)" ]; then
  echo "full-run: c/moddable must be clean and checked out at the recorded gitlink" >&2
  exit 2
fi
started_at=$(date -u +%Y-%m-%dT%H:%M:%SZ)
host="redacted"
oracle_flag=""; [ "$oracle" = "off" ] && oracle_flag="--no-oracle"
ses_mode="none"
scope="whole-corpus"; [ -n "$subtree" ] && scope="subtree=$subtree"
if [ -n "$staging" ]; then
  scope="staging"; [ -n "$subtree" ] && scope="staging subtree=$subtree"
fi
config="oracle=$oracle max-cases-per-batch=$batch_size jobs=$jobs case-timeout=$case_timeout subtree=${subtree:-<all>}"
[ -n "$staging" ] && config="$config staging=apart"
[ -n "$expectations_mode" ] && config="$config expectations=$expectations_mode"
command_line="full-run.sh --subtree ${subtree:-<all>}${staging:+ --staging} --jobs $jobs --oracle $oracle --case-timeout $case_timeout"

# The run identity every batch is stamped with: the fingerprint of the
# result-affecting inputs. Reusing a results dir after ANY of these changes
# re-runs the affected batches rather than retaining stale/foreign results
# across runs.
# The XS oracle's source pin (moddable_sha) is part of the identity: it is the
# gate that decides every case's verdict, so bumping c/moddable must re-run the
# affected batches rather than retain results scored against the old oracle.
run_id="test262=$test262_sha;endo=$endo_sha;oracle=$oracle;moddable=$moddable_sha;ses=$ses_mode;cap=$batch_size;case-timeout=$case_timeout;scope=${subtree:-<all>}"
[ -z "$staging" ] || run_id="$run_id;staging"
if [ -n "$expectations_dir" ]; then
  expectations_digest=$(expectation_shards_digest "$expectations_dir")
  run_id="$run_id;expectations=$expectations_digest"
elif [ -n "$update_expectations_dir" ]; then
  run_id="$run_id;expectations=generate:$(canonical_path "$update_expectations_dir")"
fi
# A batch graded against other records must not be resumed as this grade.
if [ -n "$grading" ]; then
  grade_digest=$(cat "${known_failures_file:-/dev/null}" "${exceptions_file:-/dev/null}" | git hash-object --stdin)
  run_id="$run_id;grade=${grade_mode:-normal}:$grade_digest"
  [ -z "$update_known_failures_file" ] || run_id="$run_id;update-known-failures"
fi

provenance="$output/provenance.json"

# Discover and plan the resumable run.
discover_arguments=(--test262-dir "$test262_dir")
[ -n "$subtree" ] && discover_arguments+=(--subtree "$subtree")
[ -n "$staging" ] && discover_arguments+=(--staging)

discovery_file="$output/discovery.txt"
pending_file="$output/pending.txt"
if ! "$report_binary" discover "${discover_arguments[@]}" > "$discovery_file"; then
  echo "full-run: batch discovery failed" >&2; exit 2
fi
if [ -n "$expectations_dir" ]; then
  validate_expectation_shards "$expectations_dir" "$discovery_file" "$report_binary" "$expectations_mode" || exit 2
fi
if ! "$report_binary" plan --results "$results" --run-id "$run_id" "${discover_arguments[@]}" > "$pending_file"; then
  echo "full-run: resume planning failed" >&2; exit 2
fi
all_batches=()
while IFS= read -r batch; do
  [ -n "$batch" ] && all_batches[${#all_batches[@]}]="$batch"
done < "$discovery_file"
pending=()
while IFS= read -r batch; do
  [ -n "$batch" ] && pending[${#pending[@]}]="$batch"
done < "$pending_file"
# Reject a zero-batch discovery: an empty plan would otherwise sail through the
# completeness gate and publish an authoritative-looking "0 cases" report
# A real corpus/subtree always discovers batches.
if [ "${#all_batches[@]}" -eq 0 ]; then
  echo "full-run: discovery found ZERO batches under ${subtree:-the whole tree} — nothing to run; check --test262-dir/--subtree" >&2
  exit 2
fi
echo "full-run: ${#all_batches[@]} batches total, ${#pending[@]} pending (resume-aware), jobs=$jobs" >&2

# Run the pending batches, one oracle process each, with bounded parallelism.
# Each batch writes to a .part file first and is atomically renamed on success,
# so a killed process never leaves a partial file that resume mistakes for done.
# Per-batch stdout/stderr + exit status are captured to a log, so a failed/hung batch is
# diagnosable after the fact instead of vanishing.
logs="$output/logs"
# `run_id` is deliberately descriptive and can exceed NAME_MAX for a deep
# subtree.  Resume-state directory names need only be stable, not readable.
if command -v sha256sum >/dev/null 2>&1; then
  run_key=$(printf '%s' "$run_id" | sha256sum | awk '{print $1}')
else
  run_key=$(printf '%s' "$run_id" | shasum -a 256 | awk '{print $1}')
fi
attempts="$output/attempts/$run_key"
quarantines="$output/quarantines/$run_key"
ratchets="$output/ratchets/$run_key"
known_parts="$output/known-failures/$run_key"
mkdir -p "$logs" "$attempts" "$quarantines" "$ratchets" "$known_parts"
# The per-batch attempt cap. Quarantine (below) fires once a batch has failed
# this many times. The cap counts attempts ACROSS invocations (persisted in
# `$attempts/<batch>`) AND is retried in-process within one invocation, so the
# quarantine path is reachable from a single sweep run — the CI dispatch runs
# this script once (see scripts/README.md, "CI").
BATCH_ATTEMPT_LIMIT=3
export BATCH_ATTEMPT_LIMIT

run_one_batch() {
  batch="$1"
  directory=${batch%@@*}
  batch_index=${batch##*@@}
  filename=$("$report_binary" batch-filename "$batch")
  basename=${filename%.json}
  final="$results/$filename"
  part="$results/$basename.part"
  log="$logs/$basename.log"
  attempt_file="$attempts/$basename"
  attempt=0
  [ -f "$attempt_file" ] && read -r attempt < "$attempt_file" || true
  case "$attempt" in ''|*[!0-9]*) attempt=0 ;; esac
  expected_count=$("$report_binary" batch-count --test262-dir "$test262_dir" --batch "$batch")
  expectation_arguments=()
  expectation_part=""
  expectation_final=""
  grade_arguments=()
  known_part=""
  known_final=""
  if [ -n "$grading" ]; then
    [ -n "$update_known_failures_file" ] || grade_arguments=(--grade "${grade_mode:-normal}")
    # Staging's grade is informational: reported, never a failing batch.
    [ -z "$staging" ] || grade_arguments+=(--grade-informational)
    [ -z "$known_failures_file" ] || grade_arguments+=(--known-failures "$known_failures_file")
    [ -z "$exceptions_file" ] || grade_arguments+=(--exceptions "$exceptions_file")
    if [ -n "$update_known_failures_file" ]; then
      known_final="$known_parts/$basename.txt"
      known_part="$known_final.part"
      grade_arguments+=(--update-known-failures "$known_part")
    fi
  fi
  if [ -n "$expectations_dir" ]; then
    expectation_arguments=(--strict-skip-reasons --expectations "$(expectation_shard_name "$expectations_dir" "$batch" "$report_binary")")
  elif [ -n "$update_expectations_dir" ]; then
    expectation_final=$(expectation_shard_name "$update_expectations_dir" "$batch" "$report_binary")
    expectation_part="$expectation_final.part"
    expectation_arguments=(--update-expectations "$expectation_part")
  fi
  status=0
  # Retry the batch in-process up to the cap so ONE invocation can reach the
  # quarantine path rather than leaving a permanently-pending batch that fails
  # the completeness gate. `attempt` accumulates across invocations, so a batch
  # already at the cap on entry skips straight to quarantine.
  while [ "$attempt" -lt "$BATCH_ATTEMPT_LIMIT" ]; do
    attempt=$((attempt + 1))
    printf '%s\n' "$attempt" > "$attempt_file"
    rm -f "$part"
    [ -z "$expectation_part" ] || rm -f "$expectation_part"
    status=0
    "$xst_binary" --direct-only --batch-size "$batch_size" --batch-index "$((10#$batch_index))" \
      $oracle_flag --case-timeout "$case_timeout" --run-id "$run_id" --json "$part" --test262-dir "$test262_dir" \
      "${expectation_arguments[@]}" "${grade_arguments[@]}" "$test_root/$directory" >"$log" 2>&1 &
    worker=$!
    (
      # timer starts EMPTY, never 0: a TERM that lands after the trap is installed
      # but before the first `sleep &` must not run `kill "$timer"` with an unset
      # target — `kill 0` (or `kill ""` -> the group) would TERM the whole sweep's
      # process group (full-run.sh, xargs, every sibling worker). The guard makes
      # the handler a no-op until a real timer PID exists.
      timer=""
      trap '[ -n "$timer" ] && kill "$timer" 2>/dev/null; exit 0' TERM INT
      # 900s default: with the oracle's 64Ki value stack the generated
      # RegExp/property-escapes batches actually execute (each case builds a
      # ~1.1M-code-point subject and runs three regexes on BOTH engines,
      # ~4-8s/case, ~100 cases/batch), so 180s quarantined ~400 real
      # verdicts as worker-failed:status-143. The bound still catches an
      # unmetered hang — one case cannot hold a worker past the batch cap.
      sleep "${IRONHORSE_262_BATCH_TIMEOUT:-900}" & timer=$!
      wait "$timer" || exit 0
      kill -TERM "$worker" 2>/dev/null || exit 0
      sleep "${IRONHORSE_262_KILL_GRACE:-30}" & timer=$!
      wait "$timer" || exit 0
      kill -KILL "$worker" 2>/dev/null || true
    ) &
    watchdog=$!
    wait "$worker" || status=$?
    kill "$watchdog" 2>/dev/null || true
    wait "$watchdog" 2>/dev/null || true
    echo "exit-status: $status (attempt $attempt/$BATCH_ATTEMPT_LIMIT)" >> "$log"
    # The resume marker is validated by the SAME parser that consumes it and
    # bound to the run identity: only a complete, correctly-stamped batch is
    # promoted.
    if "$report_binary" validate --batch "$part" --run-id "$run_id" \
        --expected-count "$expected_count" >>"$log" 2>&1; then
      # A valid JSON report is independent of the ratchet exit status. Keep
      # mismatch evidence and finish the report, but do not turn exit 1/2 into
      # a successful expectation gate merely by promoting that JSON.
      if [ -n "$expectations_dir" ] || { [ -n "$grading" ] && [ -z "$update_known_failures_file" ]; }; then
        if [ "$status" -ne 0 ]; then
          printf 'exit-status:%s\n' "$status" > "$ratchets/$basename"
        else
          rm -f "$ratchets/$basename"
        fi
      fi
      if [ -n "$update_expectations_dir" ]; then
        # Exit 1 may be an ordinary observed failure being recorded. An
        # interrupted/erroring worker must not promote a partial baseline.
        if [ "$status" -gt 1 ] || [ ! -f "$expectation_part" ]; then
          rm -f "$part" "$expectation_part"
          continue
        fi
        mv -f "$expectation_part" "$expectation_final"
      fi
      if [ -n "$known_part" ]; then
        # As for a baseline: exit 1 is an ordinary graded miss; anything else,
        # or a refused (panic) row, leaves no list part to promote.
        if [ "$status" -gt 1 ] || [ ! -f "$known_part" ]; then
          rm -f "$part" "$known_part"
          continue
        fi
        mv -f "$known_part" "$known_final"
      fi
      mv -f "$part" "$final"
      return 0
    fi
    rm -f "$part"
  done
  # Attempts exhausted: quarantine so one bad batch never blocks publication
  # forever. Promote ONLY if the quarantine record itself validates (the guard
  # is load-bearing, not decorative).
  reason="quarantine:worker-failed-after-${attempt}-attempts:status-${status}"
  "$report_binary" quarantine --test262-dir "$test262_dir" --batch "$batch" \
    --run-id "$run_id" --reason "$reason" --json "$part" >>"$log" 2>&1
  if "$report_binary" validate --batch "$part" --run-id "$run_id" \
      --expected-count "$expected_count" >>"$log" 2>&1; then
    mv -f "$part" "$final"
    printf '%s\n' "$reason" > "$quarantines/$basename"
  else
    rm -f "$part"
  fi
}
export -f run_one_batch expectation_shard_name
export staging xst_binary report_binary results test262_dir test_root oracle_flag case_timeout batch_size run_id logs attempts quarantines ratchets expectations_dir update_expectations_dir grading grade_mode known_failures_file exceptions_file update_known_failures_file known_parts
export GARDEN_TEST262_TIP="$test262_sha"

if [ "${#pending[@]}" -gt 0 ]; then
  printf '%s\n' "${pending[@]}" | xargs -P "$jobs" -I{} bash -c 'run_one_batch "$@"' _ {} || true
fi

# Completeness gate: a run is publishable only when every discovered batch has
# a valid result. This also catches killed/truncated workers and stale files.
if ! "$report_binary" plan --results "$results" --run-id "$run_id" "${discover_arguments[@]}" > "$pending_file"; then
  echo "full-run: post-sweep completeness check failed" >&2; exit 2
fi
remaining=0
while IFS= read -r batch; do
  [ -n "$batch" ] && remaining=$((remaining + 1))
done < "$pending_file"
if [ "$remaining" -ne 0 ]; then
  if [ "$expectations_mode" = subset ]; then
    echo "full-run: incomplete sweep: $remaining batch(es) of subtree $subtree remain pending (gated against a subset of the expectation manifest); re-run to resume" >&2
  else
    echo "full-run: incomplete sweep: $remaining batch(es) remain pending; re-run to resume" >&2
  fi
  exit 1
fi

finished_at=$(date -u +%Y-%m-%dT%H:%M:%SZ)
completion="complete"
if find "$quarantines" -type f -print -quit | grep -q .; then
  completion="incomplete"
fi

cat > "$provenance" <<EOF
{
  "runner": $("$report_binary" json-string "endot-ih"),
  "test262_sha": $("$report_binary" json-string "$test262_sha"),
  "test262_ref": $("$report_binary" json-string "$test262_ref"),
  "endo_sha": $("$report_binary" json-string "$endo_sha"),
  "oracle": $("$report_binary" json-string "moddable submodule @ ${moddable_sha:0:12}"),
  "command": $("$report_binary" json-string "$command_line"),
  "config": $("$report_binary" json-string "$config"),
  "scope": $("$report_binary" json-string "$scope"),
  "oracle_mode": $("$report_binary" json-string "$oracle"),
  "corpus_verified": $corpus_verified,
  "ses_mode": $("$report_binary" json-string "$ses_mode"),
  "completion": $("$report_binary" json-string "$completion"),
  "run_id": $("$report_binary" json-string "$run_id"),
  "started_at": $("$report_binary" json-string "$started_at"),
  "finished_at": $("$report_binary" json-string "$finished_at"),
  "host": $("$report_binary" json-string "$host")
}
EOF

# Aggregate to stable JSON and static HTML.
# Aggregate EXACTLY the discovered plan, bound to the run identity in the
# provenance — never a directory glob — so a stale/foreign batch cannot leak in.
# `discovery.txt` is the verified plan (every one of its
# batches passed the completeness gate above).
expected_total=0
for batch in "${all_batches[@]}"; do
  count=$("$report_binary" batch-count --test262-dir "$test262_dir" --batch "$batch")
  expected_total=$((expected_total + count))
done
"$report_binary" aggregate --results "$results" --provenance "$provenance" \
  --plan "$discovery_file" --expected-total "$expected_total" \
  --json "$output/report.json" --html "$output/report.html"

if [ -n "$update_expectations_dir" ]; then
  if [ "$completion" != "complete" ]; then
    echo "full-run: incomplete sweep cannot generate a baseline manifest" >&2; exit 1
  fi
  cp "$discovery_file" "$update_expectations_dir/manifest.txt"
  if ! validate_expectation_shards "$update_expectations_dir" "$discovery_file" "$report_binary"; then
    rm -f "$update_expectations_dir/manifest.txt"
    exit 1
  fi
fi
if [ -n "$grading" ]; then
  # The spec grade over the sweep: each batch log's final grade: section,
  # summed, with every failing row. Per-batch logs keep the detail.
  grade_summary="$output/grade-summary.txt"
  while IFS= read -r batch; do
    [ -n "$batch" ] || continue
    batch_file=$("$report_binary" batch-filename "$batch")
    cat "$logs/${batch_file%.json}.log" 2>/dev/null || true
  done < "$discovery_file" | awk -v mode="${grade_mode:-normal}" -v staging="$staging" '
    function add(table, key, text,    n, i, parts, kv) {
      n = split(text, parts, /, /)
      for (i = 1; i <= n; i++) { split(parts[i], kv, /: /); table[key, kv[1]] += kv[2] }
    }
    function counts(key) {
      return sprintf("{PASS: %d, FAIL: %d, XFAIL: %d, XPASS: %d, EXCEPTION: %d, EXCLUDED: %d}",
        sum[key, "PASS"], sum[key, "FAIL"], sum[key, "XFAIL"], sum[key, "XPASS"],
        sum[key, "EXCEPTION"], sum[key, "EXCLUDED"])
    }
    /^  total: \{/ { line = $0; sub(/^  total: \{/, "", line); sub(/\}$/, "", line); add(sum, " total", line) }
    /^  proposals: \{/ { line = $0; sub(/^  proposals: \{/, "", line); sub(/\}$/, "", line); add(sum, " proposals", line) }
    /^  trees:$/ { in_trees = 1; next }
    in_trees && !/^    "[^"]*": \{/ { in_trees = 0 }
    in_trees {
      line = $0; sub(/^    "/, "", line); tree = line; sub(/".*/, "", tree)
      sub(/^[^{]*\{/, "", line); sub(/\}$/, "", line); add(sum, tree, line); trees[tree] = 1
    }
    /^    - ".*": (FAIL|XPASS|XFAIL)$/ { failing[++count] = $0 }
    END {
      if (staging == "yes") {
        printf "grade: %s (informational: staging is scored apart and never fails the sweep)\n", mode
      } else {
        printf "grade: %s\n", mode
      }
      printf "  total: %s\n", counts(" total")
      printf "  trees:\n"
      ntrees = 0
      for (t in trees) names[++ntrees] = t
      for (i = 2; i <= ntrees; i++) { v = names[i]; for (j = i - 1; j >= 1 && names[j] > v; j--) names[j + 1] = names[j]; names[j + 1] = v }
      for (i = 1; i <= ntrees; i++) printf "    \"%s\": %s\n", names[i], counts(names[i])
      printf "  proposals: %s\n", counts(" proposals")
      printf "  failing: # %d\n", count
      for (i = 1; i <= count; i++) print failing[i]
    }' > "$grade_summary"
  sed -n '1,2p' "$grade_summary" >&2
fi
if [ -n "$update_known_failures_file" ]; then
  if [ "$completion" != "complete" ]; then
    echo "full-run: incomplete sweep cannot write a known-failures list" >&2; exit 1
  fi
  missing_parts=0
  while IFS= read -r batch; do
    [ -n "$batch" ] || continue
    batch_file=$("$report_binary" batch-filename "$batch")
    [ -f "$known_parts/${batch_file%.json}.txt" ] || missing_parts=$((missing_parts + 1))
  done < "$discovery_file"
  if [ "$missing_parts" -ne 0 ]; then
    echo "full-run: $missing_parts batch(es) wrote no known-failures part; refusing a partial list" >&2; exit 1
  fi
  {
    printf '# The spec grade'"'"'s known failures: exact case:mode IDs, shrink-only\n'
    printf '# (designs/ironhorse-test262-grading-discipline.md). Generated by\n'
    printf '# full-run.sh --update-known-failures at test262 %s.\n' "$test262_sha"
    find "$known_parts" -name '*.txt' -exec cat {} + | grep -v '^#' | LC_ALL=C sort -u
  } > "$update_known_failures_file"
  echo "full-run: wrote $(grep -vc '^#' "$update_known_failures_file") known failure(s) to $update_known_failures_file" >&2
fi
if [ -n "$expectations_dir" ] || [ -n "$grading" ]; then
  if [ "$completion" != "complete" ] || find "$ratchets" -type f -print -quit | grep -q .; then
    echo "full-run: expectation gate (${expectations_mode:-off}) or grade gate failed; inspect per-batch logs and ratchets" >&2; exit 1
  fi
fi

echo "full-run: done." >&2
echo "  report.json: $output/report.json" >&2
echo "  report.html: $output/report.html" >&2
