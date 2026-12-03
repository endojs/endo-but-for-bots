# Native v19 manifest qualification

The frozen node and v18 lock match the repository objects identified in
`FROZEN-INPUTS.txt`. The paired library and original integration checks match
their independently frozen SHA-256 digests.

From the repository root, with the pinned SpecGraph workflow installed:

```sh
root=rust/pigiron
tool="$root/.specgraph/workflow/tools/specgraph.ts"
evidence="$root/spec/holes/evidence/intrinsic-manifest-v19"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
node "$tool" --root "$root" rust-inputs intrinsic-manifest-v19
node "$tool" --root "$root" check intrinsic-manifest-v19
node "$tool" --root "$root" mutate intrinsic-manifest-v19 --list
node "$tool" --root "$root" mutate intrinsic-manifest-v19 \
  --jobs 2 --rerun --extra "$evidence/semantic-mutants.json"
node "$tool" --root "$root" mutate intrinsic-manifest-v19 \
  --jobs 1 --rerun --only V19A15,V19A16 --extra "$evidence/semantic-mutants.json"
python3 "$evidence/run-native-cargo.py" "$root"
```

The serial retry records fresh verdicts for the two Rust trials that timed out
in the two-job run.
The final ledger is `gen/intrinsic-manifest-v19/mutation.json`, and the
equivalence rulings are in `classification.txt`.

The Cargo receipt reports the real compiler host, compiled targets and executions
from the standalone Cargo lock. Executable hashes describe the recorded run and
can differ by absolute build path or platform.

The standalone checks cover SCM-01, SCM-02 and the own-metadata queries in SCM-03.
The VM bridge, guest Get, profiled reference decoding, reopen, transfer and
compartment behavior still require the VM and registry evidence for SCM-03
through SCM-05.

The semantic inventory contains 24 original adversarial changes and one
coordinator supplement, V19A25. The original V19A22 used the absent
`String.prototype` scalar slot and therefore had no observable effect.
V19A25 uses the present `Boolean.prototype` slot and exercises the intended
erroneously added scalar payload.
