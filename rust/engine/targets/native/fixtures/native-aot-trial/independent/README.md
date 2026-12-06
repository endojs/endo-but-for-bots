# M5 literal artifact admission vectors

The prior inputs were the following M5 draft specifications and the hand-authored literal
fixture. The case author inspected only these inputs. The cases were authored without a
candidate binary, source, test code, or previous candidate observations.

- `spec/registries/native-aot-trial-packet.md`
- `spec/registries/native-code-restart-harness.md`
- `spec/registries/native-code-restart-vectors.md`
- `spec/nodes/native-verified-artifact.md`
- `targets/native/fixtures/native-aot-trial/literal-wire.json`

`specification.sha256` records the inputs relative to the draft Rust engine directory.
The byte-for-byte copy of the literal fixture is included.
Its digest and signed-opcode wire layout were checked when generating the manifest.
The fixture digest matches source `1;` in context 2 under the specified source digest.
Python's `surrogatepass` preserves code units in exact source lookup cases.
Expected verdicts and integer results are fixed in `vectors/manifest.json`.
The manifest and byte files can be regenerated deterministically with `python3 -B cases.py`.
`shasum -a 256 -c SHA256SUMS` checks the frozen corpus, scripts and documentation.

## Process protocol

The prose harness names operations and leaves command-line syntax open.
For this independent first-slice suite the executable must implement these commands.

```text
admit ARTIFACT_PATH
map ARTIFACT_PATH BINDING_SHA256 BINDING_CONTEXT BINDING_ENTRY BINDING_SOURCE_UTF16LE_HEX GRANT_TARGETS REQUEST_CONTEXT REQUEST_ENTRY REQUEST_TARGET REQUEST_SOURCE_UTF16LE_HEX
```

`admit` selects an explicit trusted-file entry 0 in the literal test harness.
It verifies the artifact before exposing a result.
For `map`, the four binding fields and separate grant list simulate trusted host input.
The request has its own context, entry, target and exact source.
Numeric arguments are decimal.
Sources are sequence-preserving UTF-16LE hex, including any isolated surrogate.
Grants list decimal target identities separated by commas.
An empty argument is an empty grant list.
Four separate `-` arguments represent a missing binding.
This host-only control plane exercises mapping and grant checks without creating a durable store.

Every completed protocol verdict returns exit status 0 and exactly one JSON object line on stdout.
Success exposes `{"verdict":"ok","executed":true,"result":1}` for the pinned literal.
Direct success also provides `canonical_sha256`, the digest of the canonical round-trip bytes.
Other successful integer inputs must return their actual signed results.
Refusal exposes `{"verdict":"malformed","executed":false}` with no result or canonical digest.
The other refusal classes are `incompatible`, `limit`, and `authority`.
Additional scalar observation fields are permitted.
Unrecognized version, tag identifying a distinct format, profile, goal and feature requirements are
classified as incompatible by this protocol.
A preflight size or count breach classifies as limit before inspecting the oversized payload.
The process protocol adds these normalizations to the prose contract.

Run the suite with `python3 -B run.py /absolute/path/to/loader`.
Repeat `--case ID` to select a subset.
The runner verifies the materialized bytes and gives each case its own working directory with
only its input artifact. It rejects a modified input, added files in that directory, nonzero
exit, timeout, malformed JSON, a wrong verdict or type, or a result on a refusal.
Record the candidate binary hash and preserve the first run output before investigating failures.

## Coverage

- The published literal and four signed-byte variants distinguish execution from a constant result.
- Exact envelope extents, reserved and compatibility fields, symbol canonicality, metadata
  shape and unwitnessed rows, and opcode and operand failures distinguish structural checks.
- Immediate resource overages exercise byte, count and per-entry preflight paths.
  At-limit versus one-over lookup uses both ASCII and non-BMP input.
  Cap comparisons here do not establish exact scratch or verifier work accounting.
- Exact source association, grant and target are independent controls.
  The digest-substitution case has changed valid bytecode with the original trusted binding.
  The source-header mismatch case has matching artifact identity but a different context digest.
  Both must refuse. The second target has separate negative and positive grant cases.

The named verdict and `executed` flag report the loader boundary.
This subprocess suite observes results, artifact preservation and final directory contents.
Guest effect chronology, transient writes and internal resource usage require separate observers.
The signed constant body cannot establish nested lexical scope, branch joins, suspension,
cache behavior, cold open, reader compatibility, dependency exclusion, or durable effects.
The first follow-on corpus needs frozen independently reviewed expanded bytes, a transfer-rule
manifest, explicit event/check-site observations and real process-restart fixtures.
