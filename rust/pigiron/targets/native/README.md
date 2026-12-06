# Native integration workflow

Apply the [integration protocol](../../spec/registries/native-integration-protocol.md) alongside
the [generated Rust checks](../rust/README.md).
The first recipe covers one native SQLite layout 3 scenario on Script profile 47.
All other integrated requirements start unqualified.
This tooling consumes the pinned upstream workflow and lives in the PigIron repository.

## Everyday commands

Use Python 3.11+, the repository toolchain, and the [graph setup](../../README.md#inspect-the-graph).
For a source checkout of the workflow, record its checked-out revision in
`.specgraph/workflow/VERSION` if the bundle marker is absent.
Run the following from the repository root.

```sh
gate=rust/pigiron/targets/native/workflow.py
python3 "$gate" audit
python3 "$gate" status > /tmp/pigiron-requirements.json
python3 "$gate" impact WAKE-HIT-1
python3 "$gate" impact CLEANUP69-FUEL-1
python3 -m unittest discover -s rust/pigiron/targets/native -p 'test_*.py'
```

[Ownership](ownership.json) assigns exact production paths to behavior nodes.
Every Rust file under the engine, including nested tests in source modules, and the
browser and conformance JavaScript adapters must have owners.
Standalone tests, tooling, historical spec examples and build products are outside
that source inventory. The native observation separately hashes tests and tooling.
The status report lists every graph requirement, its unit status, explicit recipe
mapping, integration state and unverified citations discovered in source comments.
Citations are leads for review. Only a recipe assigns a specific executable witness.
Impact lists other files owned by the node and downstream nodes for review.

The [baseline](baseline.json) records pre-existing debt, required witnesses and the digest
of the [reviewed recipe](cold-map.json), including every individual mapping and claim.
Audit fails for lost locks, new unowned sources, changed mappings and unreviewed new debt.
Update the baseline only after reviewing the exact diff and corresponding evidence.
Never add a new missing lock to make a check pass.
A successful inventory check makes no qualification claim.

## Reproduce a historical observation

```sh
cargo fetch --locked --target "$(rustc -vV | sed -n 's/^host: //p')"
out=$(mktemp -d)
python3 "$gate" run "$out/map"
python3 "$gate" verify "$out/map"
python3 "$gate" status --observations "$out/map" > "$out/observed.json"
python3 "$gate" accept "$out/map"
```

The last command must currently fail.
The [CI job](../../../../.github/workflows/pigiron-protocol.yml) exercises the inventory,
negative controls, execution and verification. It has no authority to approve a release.
Run and verify on the same checkout and machine with the same built executables.
The runner checks the actual Cargo artifact, feature list, compiler and source digest,
the exact test invocation, log hashes, individual verdicts and both observed scales.
A changed input requires a new output directory and a new run.
The fingerprint conservatively includes unrelated graph and test changes.
Use a clean host with the pinned toolchain and no external Cargo overrides.

The bound Map witness samples the middle key in a fresh process at both scales.
It checks release of the selected marker, identity, logical and adapter work and fuel.
The second witness exercises rollback of a separate SQLite delivery.
First and last keys, randomized keys, misses, adverse scans, exact-budget retry
of this lookup and [pager qualification](../../tests/support/README.md#cold-bound-map-lookup-in-native-profile-47)
remain separate obligations.
A successful historical run is an observation with provisional scope.

## Before promotion

Run `python3 "$gate" packets "$out/roles"` to create matching contract copies and
a digest manifest. Deliver only one role directory to each fresh isolated environment.
Do not grant either environment access to the parent checkout, the other output or Git.
The command prepares inputs. The coordinator must enforce isolation externally.
If a necessary vector is missing, revise the approved packet selection and reissue both.
Freeze first submissions before revealing results. Preserve subsequent adverse checks separately.

Promotion needs current generated prerequisites, verified upstream inputs, the resolution
of blocking holes and independent witnesses. The historical recipe cannot be promoted.
Record the review under `reviews/cold-map/<inputs>/` relative to PigIron, where
`inputs` is the digest in the observation. Commit the exact observation, review and
role submissions before running acceptance. These are reviewer-owned evidence outside
the measured source inputs. Neither the runner nor a previous observation issues a ruling.

- `review.json` follows [the validation rules](admission.py) and
  [checked examples](test_admission.py). Use distinct role identities, SHA-256 packet
  and submission digests, and a separate verdict and named semantic mutations per claim.
- `implementer/submission.json` and `checks/submission.json` map the exact mapped
  implementation and executed test source paths respectively to SHA-256 file digests.
- `adversary/submission.json` indexes each requirement then mutation name.
  Keep the changed patch, exact witness, inputs digest, exit status and assertion output
  in fields `patch`, `witness`, `inputs`, `exit` and `stdout`.
- `adjudicator/submission.json` records the canonical observation digest as `observation`,
  the reviewed `requirements`, the adversary submission digest as `adversary` and `clean`.
  Canonical JSON uses Python sorted keys and compact separators as in `qualify.json_digest`.

The trust boundary is the independent review of the committed records.
The checker validates evidence consistency and reruns the unmodified configuration.
Human review must establish authorship, real isolation, relevance of each submitted
mutation and its failure, and the completeness of the claim.
Only the scoped output of acceptance records integration qualification.
