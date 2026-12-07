# Mapped admission of the strict weak built-in roster

At engine revision `cca8a51768aeb9c6d8cde40de10d1fe97fd2554b`, the combined
context-1 catalog admitted 85 of the 302 strict Script subjects and the rooted
context-1 catalog admitted 24.
Every rooted admission was also a combined admission.

| Built-in | Verified subjects | Combined admitted | Rooted admitted |
| --- | ---: | ---: | ---: |
| WeakMap | 141 | 42 | 10 |
| WeakSet | 85 | 16 | 6 |
| WeakRef | 29 | 11 | 6 |
| FinalizationRegistry | 47 | 16 | 2 |
| Total | 302 | 85 | 24 |

All 604 producer attempts passed strict Script compilation and reached derivation
of profile metadata.
The refusals occurred before envelope creation, during profile-specific metadata derivation.
The combined producer refused 133 as `Incompatible` and 84 as `Malformed`.
The rooted producer refused 276 as `Incompatible` and two as `Malformed`.
No subject exceeded 2,912 UTF-16 code units.
Every artifact emitted by a producer passed that profile's verifier and the real
V2 catalog loader, using the default cold verification budget and an exact
context-1 source binding.
Each attempt used its own singleton catalog.
A catalog's aggregate admission budget also covers other packets in a production
cold open, and the catalog has a 64-artifact cap.

[subjects.tsv](subjects.tsv) records the source blob, UTF-16 length, outcome and
diagnostic for both profiles per subject, together with each emitted artifact's SHA-256
and byte length.
The probe verifies the producers' binding records against the exact source and
independently computed envelope hashes.
It installs no child grants and asserts that the catalog exposes no authorized lookup.

## Harness and execution

Zero subjects were executed in this mapped sweep.
The standalone D2 comparison assembled a trusted setup from `sta.js`, `assert.js`
and each subject's declared includes, with separators and a final `void 0;`.
It ran that setup as trusted code before lockdown and delivered the subject separately.
This probe also tried the same assembled setup as a single context-1 artifact.
A preloaded trusted harness in a mapped child's environment was outside this sweep.
The unmodified setup for the 226 subjects with no includes is 5,679 UTF-16
code units, above the stock producer and mapped source limit of 4,096.
The 18 subjects with verified includes also exceeded the limit when their exact
setup strings were submitted to the producers.
The available copy of `propertyHelper.js`, used by the other 58 subjects, differed
from the pinned blob.
Their pinned setup necessarily contains the same verified base and so also exceeds the limit.
[Harness input identities](harness-blobs.tsv) and
[setup attempts](harness-mapped.tsv) retain the observed match and refusal statuses.
The subject-only results establish admission of an artifact with a source binding.
Linkage, runtime behavior, receipts and persistence were outside this sweep.

## Reproduce

Use the archived [standalone D2 roster](../strict-weak-builtins/runs.tar.xz)
with SHA-256 `32fbc751d20c47ff49cf84287d7f832465239246c46a35e754ecd531de5291ca`.
The roster identifies its Test262 pin as `be13516fb6441b950ba8a3df97eb34062c186972`.
All subject bytes from the available `test262-380d42b73e4b386bdd4364655ca130b03c3ba735`
export independently matched the roster's Git blob hashes before transcoding.
That input export came from a gzip archive with
SHA-256 `4aa140c0bde224ee34c2239c177acbcb0cb62bc77007c1355bc46f877fea5508`.
A checkout of the actual pin can also reproduce the subject table and provide the
exact `propertyHelper.js` bytes for the final setup check.

The recorded build used Rust 1.91.1 on aarch64-apple-darwin.
Run the following from an Endo clone with an offline Cargo cache.
Set `packet` and `corpus` to absolute paths for this evidence packet and the Test262
source tree.

```sh
scratch=$(mktemp -d)
git archive cca8a51768aeb9c6d8cde40de10d1fe97fd2554b rust/engine rust/endo/xsnap |
  tar -x -C "$scratch"
cd "$scratch/rust/engine"
mkdir -p ironhorse-runtime/examples
cp "$packet/mapped_catalog_probe.rs" ironhorse-runtime/examples/
cargo +1.91.1 build --release --offline --locked -p ironhorse-runtime \
  --bin ih_aot_rooted_compile --example mapped_catalog_probe
python3 "$packet/measure.py" targets/native/evidence/strict-weak-builtins/runs.tar.xz \
  "$corpus" target/release/ih_aot_rooted_compile target/release/examples/mapped_catalog_probe \
  "$scratch/results"
cmp "$packet/subjects.tsv" "$scratch/results/subjects.tsv"
```
