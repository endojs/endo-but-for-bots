# Full-test262 Ironhorse conformance sweep

The one-command, bounded, resumable sweep that runs the **complete authoritative
TC39 test262 corpus** against the Ironhorse engine (oracle-locked to XS) and
emits a stable machine-readable `report.json` plus a self-contained static
  `report.html` (drop-in for kriscendobot gh-pages). Maintainer request:
[garden issue 51](https://github.com/kriscendobot/garden/issues/51#issuecomment-5224315524).

**Axes this sweep does not exercise.** Every run this automation produces is a
non-hardened run: `ses_mode` is `none`, so no `lockdown()` / `Compartment` cases
run and the SES (Hardened JavaScript) axis is **not** measured — the report's
lede discloses this where it makes its headline claim, not only in a provenance
row. Script cases execute every sloppy/strict variant selected by their Test262
flags; the report separately counts any strict variant omitted by explicit
policy.

## One command

```sh
rust/engine/ironhorse-262/scripts/full-run.sh                 # whole tree, pinned test262
rust/engine/ironhorse-262/scripts/full-run.sh --subtree built-ins/Proxy   # one subtree
rust/engine/ironhorse-262/scripts/full-run.sh --test262-dir /path/to/test262 --jobs 8
```

Outputs land in `rust/engine/target/test262-report/` by default:

- `report.json` — the stable, sorted, machine-readable report: provenance,
  totals by outcome and by category, and every case record (path, features,
  outcome, reason, category).
- `report.html` — an accessible, self-contained static report (no external
  assets): provenance header, category totals, breakdowns by subtree and by
  feature, the named Ironhorse failures, and the most-frequent unsupported
  reasons with sample case identifiers.
- `provenance.json` — the run provenance (test262 SHA, endo/Ironhorse SHA,
  oracle build, command, config, timestamps, host).
- `results/` — one JSON file per case-count-capped batch, the resume state.

`report.{json,html}` are the publishable artifact; everything else the run
writes under the output dir — `results/`, `logs/` (per-batch stdout/stderr +
exit status), `attempts/`, `quarantines/`, the vendored `test262-src/`,
`discovery.txt`, and `pending.txt` — is scratch/resume state under the
gitignored `rust/engine/target/`.

## Why it is shaped this way

- **Bounded worker lifetime.** The XS oracle retains process RSS across the tens of
  thousands of machine create/destroy cycles a whole-tree run makes. The tree is
  partitioned into batches of at most **100 cases** and each batch is its **own
  `endot-ih` process**, so the oracle's RSS is freed on every batch exit.
  Each batch gets a wall-clock watchdog, so an unmetered oracle call cannot
  hold a worker forever. `--jobs` bounds the number of concurrent oracle
  processes; the script does not claim a per-process memory ceiling.
  Full sweeps use `--case-timeout 60` by default; this can be set to 1–3600
  seconds, but cannot be disabled.
  The bound applies to each mode a case runs, so a default sloppy-and-strict
  case gets twice it.
  Generated RegExp subjects and other heavy cases can legitimately exceed the
  standalone `endot-ih` CLI's unchanged 10-second default on shared CI runners.
  A timeout still triggers bounded Ironhorse-only attribution, and retains the
  exact `ironhorse-hang` failure or `oracle-nontermination` skip reason.
  Attribution can consume one additional per-case bound; the batch watchdog
  remains an independent outer limit.
  The selected case bound appears in report provenance and resume identity,
  so changing it reruns cached batches.
  Regenerate expectations from actual runs at the selected bound; do not edit
  timeout reasons or classify a slow run as success without a verdict.
- **Resumable, and bound to a run identity.** Each batch writes one JSON file
  atomically (`.part` then rename) and is **stamped with a run identity** - the
  fingerprint of the result-affecting inputs (test262 SHA, engine SHA, oracle
  mode, SES mode, batch cap, case timeout, scope). An interrupted run leaves the completed
  files on disk; re-running the same command runs only what is missing. Reusing
  an output directory after **any** of those inputs changes re-runs the affected
  batches rather than silently retaining a stale/foreign result, and aggregation
  reads **exactly the discovered plan** (never a directory glob), so a leftover
  batch from a different run can never leak into the report. This last property
  is a guarantee of `full-run.sh`, which always passes `--plan` and `--run-id`;
  the library's legacy `aggregate` and `pending_batches` entry points remain
  unbound, while the `aggregate` CLI always requires an exact `--plan`.
- **Single-sourced partition cap.** The at-most-N-cases-per-batch cap lives in
  one place (the Rust `BATCH_CASE_LIMIT`); the orchestrator reads it back with
  `ironhorse-262-report batch-size` and passes it as `--batch-size`, so discovery
  and execution cannot drift.
- **Verified corpus identity.** A corpus must be a clean git top-level.
  The sweep refuses an unverified or dirty corpus rather than collapsing
  distinct inputs into one resume identity.
- **Deterministic results.** Discovery, batching, and aggregation are sorted,
  so case ordering and totals are stable for the same corpus + engine;
  provenance timestamps intentionally differ between runs.
- **Honest coverage.** Discovery walks the authoritative `test/**` case trees,
  including `annexB/` and `intl402/`. It excludes non-authoritative `staging/`,
  which `--staging` sweeps and grades apart, and harness support files, all
  named in the report lede. Synchronous single-file
  module cases run; loader-dependent module shapes surface as named gaps. An
  unsupported language feature surfaces as a named `unsupported` gap, never
  hidden. The report distinguishes a genuine **Ironhorse failure** (a
  bar-forbidden divergence) and an **unsupported** language gap from an
  **infrastructure** non-result (oracle/harness), the split the maintainer asked
  the report to make explicit.

## The pieces

| Piece | What it does |
| --- | --- |
| `endot-ih --direct-only --batch-size N --batch-index I --json FILE <directory>` | runs one bounded directory batch through the full oracle differential, writing per-case JSON |
| `ironhorse-262-report discover` | lists every case-count-capped batch under the tree |
| `ironhorse-262-report plan` | lists the batches not yet completed (resume plan) |
| `ironhorse-262-report validate` | verifies schema, run identity, and expected case count |
| `ironhorse-262-report batch-size` | prints the single-source partition cap |
| `ironhorse-262-report aggregate` | merges per-batch JSON into `report.json` + `report.html` |
| `scripts/full-run.sh` | the orchestrator that ties them together |
| `TEST262_REVISION` | the pinned authoritative tc39/test262 SHA the sweep vendors |
| `scripts/profiles.py` | fetches, builds and grades the supplemental profiles, other engines' own suites, apart from test262 ([`profiles/README.md`](../profiles/README.md)) |

## CI

`.github/workflows/ironhorse-full-test262.yml` is an **explicitly invokable**
(`workflow_dispatch`) path — never on the PR/push matrix.
An indicative run at `14f26d0a6` on a 32-vCPU host with `--jobs 16` and the XS
oracle enabled took 16m30s. It predates the watchdog/quarantine changes; runner
speed and lower parallelism increase that wall clock.
It defaults to a bounded subtree (`built-ins/Proxy`) so a manual run is quick;
pass `full` to sweep the whole tree.
It uploads
`report.json`/`report.html`/`provenance.json` as a build artifact; publishing to
gh-pages is a separate, deliberate step.

**Whole-tree resume is a manual restore.**
The workflow also uploads the
**validated resume state** (`results/`), retry/quarantine state, and the
**per-batch diagnostics** (`logs/`) as a second artifact
(`ironhorse-test262-resume-state`), even on
failure. To continue a timed-out run, download that artifact, unpack it under a
local `--output`, and re-run `full-run.sh` with the same inputs — each batch is
bound to its run identity, so only work matching this corpus/engine/oracle/scope
is reused. Cross-dispatch automatic resume is deliberately **not** attempted:
GitHub Actions cache keys are immutable and cannot accumulate partial state
across dispatches. The whole-tree sweep is bounded (a zero-batch discovery is a
hard error, never a published "0 cases" report).
Each worker has a 180-second wall-clock bound.
A failing batch is retried in-process up to three attempts (the count also
accumulates across resumes), so the quarantine path is reachable from a single
sweep invocation — the CI dispatch runs the script once. After the cap the batch
is quarantined as infrastructure and the report marks completion as `incomplete`
instead of blocking publication forever; completion is derived from the
aggregated case records (a `quarantine:` reason), not a side marker file.

### Committed expectation shards

The nightly full-tree run uses `--expectations-dir` to score every case/mode
against the committed `expectations/whole-tree` directory.
The directory contains the exact discovery manifest and a text list per batch.
A changed manifest or shard inventory fails before workers run; a new or changed
failure, failure-to-skip transition, or strict skip-reason change fails after the
report is assembled.
The per-batch ratchet exit status is retained even when the JSON report is valid.
Quarantines remain useful reporting evidence, but always fail an expectation gate.

Use `--update-expectations-dir` with a new destination to produce a reviewable
replacement baseline.
Generation retains each completed batch's list for resume, but writes the manifest
only after all batches complete without quarantine.
Do not generate and compare in the same invocation.
A baseline is always the whole tree: `--update-expectations-dir` with
`--subtree` is refused before the build.
Baseline content participates in comparison resume identity, preventing old report
files from bypassing an updated expectation list.

With `--subtree`, `--expectations-dir` runs in subset mode: every discovered
batch must be listed in the manifest and have its shard, and the batches outside
the subtree are left to the whole-tree gate.
The provenance `config` records `expectations=subset` (or `expectations=whole`).
The `test-ironhorse-language-gate` pull-request job uses it to gate `language/`
against the whole-tree shards on every pull request that touches the engine:

```sh
bash rust/engine/ironhorse-262/scripts/full-run.sh \
  --test262-dir "$GITHUB_WORKSPACE/test262-src" --subtree language --jobs "$(nproc)" \
  --expectations-dir rust/engine/ironhorse-262/expectations/whole-tree \
  --output "$RUNNER_TEMP/language-gate"
```

### The spec grade

The nightly run also passes `--known-failures`, `--exceptions` and
`--grade normal` with `../expectations/known-failures.txt` and
`exceptions.tsv`: every batch is graded on Iron Horse alone, a new miss
(`FAIL`) or a fixed but still listed row (`XPASS`) fails the sweep as a
ratchet drift does, and `grade-summary.txt` sums the batches' grade
sections. Before the sweep, `known-failures-ratchet.sh --base HEAD^` fails
the night if the list grew. Regenerate the list after a fix with
`--update-known-failures FILE` on a complete sweep; the records' digest is
part of the resume identity.

### Staging, scored apart

`full-run.sh --staging` sweeps test262's `staging/` tree alone, the one
tree the whole-tree discovery leaves out, so no case is graded twice. It has
its own shards and manifest, `../expectations/staging/`, and its own
known-failures list, `../expectations/known-failures-staging.txt`; the
whole-tree records are untouched. Its spec grade is informational until
parity with XS closes: the runner reports
it under `--grade-informational` and a `FAIL` or `XPASS` never fails the
sweep, though an observation drift or an incomplete sweep still does. The
nightly runs it after the whole tree in a `continue-on-error` step, and the
step summary shows its grade as its own tree. `--subtree` with `--staging`
takes a prefix under `staging/`; a `staging/` prefix without `--staging` is
refused.

Each grade section also counts `proposals:`, the cases that declare a
feature `features.txt` lists as an unfinished proposal. A case in both
staging and a proposal counts once, under staging, as jillclimb counts it.

```sh
bash rust/engine/ironhorse-262/scripts/full-run.sh --staging \
  --expectations-dir rust/engine/ironhorse-262/expectations/staging \
  --known-failures rust/engine/ironhorse-262/expectations/known-failures-staging.txt \
  --exceptions rust/engine/ironhorse-262/expectations/exceptions.tsv \
  --grade normal
```
