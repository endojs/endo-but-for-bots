# U1 native locked strict Test262 sweep

This run submits all 38,181 strict paths in the existing
[native verdict matrix](../verdicts.tsv.gz) to the unmodified native language
runner at Endo revision `c522c8f86e51f6acdd0bc1f2868f477cc4f8f726`.
It uses the release `endot-ih` executable with
`ironhorse-vm/consensus,ironhorse-vm/native-view-harden`, the built-in XS oracle,
and actual native lockdown selected by `-l`.
The runner assembles original Test262 harness sources before lockdown and runs the
subject separately.
It retains its own mode selection, feature skips, negative-test semantics,
async handling, and differences with its XS oracle.
The strict ledger selects only entries the executable labels strict.
The executable can also run another mode for the same path.

| Strict observation | Paths |
| --- | ---: |
| Pass | 33,455 |
| Fail | 305 |
| Skip | 4,362 |
| Strict record omitted by the runner | 59 |
| Total | 38,181 |

The 59 omitted strict records had separate file-level diagnostics.
The runner reported 27 oracle nonterminations, two Ironhorse case timeouts,
and 30 pre-skips.
There were 15 outer process timeouts and zero final missing sources or
unresolved process failures.
The [summary](summary.json) gives the area, inventory-kind, and diagnostic splits.

The [strict ledger](strict.tsv.gz) keeps each selected path, strict token and exact
reason, report batch, and separate file-level verdict and reason.
A file-level observation can exist without a strict token, including when the
runner identifies an oracle timeout while evaluating a test file.
Such rows retain their missing strict status and exact file-level diagnostic.
An outer batch timeout has its own state and the scheduler retries unresolved paths
at smaller batch sizes.
The [attempt ledger](batch-attempts.tsv) retains process status and elapsed time
for every batch attempt. The raw JSON, expectations, and process output stay in
the local run directory.

This is a differential conformance-runner measurement.
The D2 native delivery and mapped child runs use other execution boundaries and have
separate evidence packets.
The older paired strict matrix supplies the requested path roster.
Its helper variants and harness timing differ, so its totals are outside this comparison.

## Comparable prior runner

The prior [317-case native locked recheck](../strict-historical-gaps/README.md)
used the original Test262 harness before lockdown and the XS oracle.
The [joined subset table](matched-prior.tsv) compares only that prior report's
`native_locked` column and the current strict records.
The 317 subject bytes and all harness JS independently match the previous
run's published aggregate digests.

All 317 earlier native locked outcomes matched, including the original reason text.
The subset contains 35 passes, 174 failures, and 108 skips on both runs.

## Input and build identity

The source export is Test262 `380d42b73e4b386bdd4364655ca130b03c3ba735`.
The supplied tarball's SHA-256 is
`4aa140c0bde224ee34c2239c177acbcb0cb62bc77007c1355bc46f877fea5508`.
The [identity ledger](identity.tsv.gz) records SHA-256 and Git blob hashes from
the verified archive, compared against the actual disk SHA-256 of all 38,181
selected subjects and 44 harness files.
All matched.
The input roster SHA-256 is
`f904aa0157c4fddda65bc4364ce17a18b805c2b234a88c8943e804b25c418c55`.

The recorded build used Rust 1.91.1 on aarch64-apple-darwin with Moddable at
`23b4d6b0a65f35209d9118c4c13c6c9b3e68784d`.
The VM fingerprint recorded consensus, deterministic Math, and native view hardening.
The executable SHA-256 is
`b9e9f3938ecc00cbf0976bca7a178482e483f787e1c161b1ee9cb89174aad69d`.
The engine Cargo lockfile SHA-256 is
`6dd54255c825c714ea7854a65a8c672ec88ec60087b58a79ba8d499633a66b09`.

## Reproduce

In an Endo source checkout at the engine pin with its pinned Moddable submodule
and an offline Cargo cache, build the release runner:

```sh
cargo +1.91.1 build --offline --locked --release \
  --manifest-path rust/engine/Cargo.toml -p ironhorse-262 \
  --features ironhorse-vm/consensus,ironhorse-vm/native-view-harden --bin endot-ih
```

Set `packet` to the evidence directory, `corpus` to the extracted Test262 tree,
`corpus_tar` to its tarball, `runner` to the release executable, and `out` to the
directory for the run's checkpoints and reports.

```sh
mkdir -p "$out"
roster="$packet/../verdicts.tsv.gz"
prior="$packet/../strict-historical-gaps/comparison.tsv.gz"
python3 -B "$packet/identity.py" "$roster" "$corpus" "$corpus_tar" "$out/identity.tsv.gz"
python3 -B "$packet/sweep.py" "$roster" "$corpus" "$runner" "$out/batches" --workers 3
python3 -B "$packet/finalize.py" "$out/batches" "$out/strict.tsv.gz"
python3 -B "$packet/summarize.py" "$roster" "$out/strict.tsv.gz" "$out/identity.tsv.gz" \
  "$prior" "$out/batches" "$out"
```

The main scheduler allows three concurrent fresh processes, initially assigns
48 paths per process, and selects the runner's 10-second case bound and a
separate 100-second process bound.
The runner scales its case wall-clock allowance by mode count and may rerun
Ironhorse alone to attribute a timeout.
Use Python 3.11 or newer for the evidence scripts.
The recorded run also used a fourth process for later batches while the forward
queue handled the generated RegExp tests.
[The tail scheduler](tail_lane.py) uses the same options and a separate namespace
for the raw reports, and publishes completed checkpoints to the forward queue.
The completed batch checkpoints allow continuation in the same directory.
On the final staging batch the recorded run recovered six existing file-only
watchdog observations and submitted only the remaining 42 paths in two fresh
processes using the same bounds.
[The recovery helper](final_checkpoint.py) assembles this equivalent full ledger
from finished checkpoints and retained terminal file reports.
It can write a separate raw ledger for `finalize.py --strict-file` when exactly
one original batch is still in dispute or in flight.
The timeout decisions are wall-clock observations, and reason strings can contain
local paths and other host particulars.
