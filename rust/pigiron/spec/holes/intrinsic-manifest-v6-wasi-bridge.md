---
id: intrinsic-manifest-v6-wasi-bridge
kind: hole
about: [INTRINSIC-V6-HOST-1]
class: check-gap
status: resolved
applied: [intrinsic-manifest-v6]
found-by: adversary-checks
evidence: [spec/holes/evidence/intrinsic-manifest-v6/before-port.json, spec/holes/evidence/intrinsic-manifest-v6/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v6/independent-verdicts.txt, spec/holes/evidence/intrinsic-manifest-v6/adv-wasi-identity-bridge.rs, spec/holes/evidence/intrinsic-manifest-v6/browser-original.jsonl, spec/holes/evidence/intrinsic-manifest-v6/browser-V6S73.jsonl]
---

# WASI identity projection without entropy

The original linked Wasm probe did not call the predecessor identity bridge.
The link omitted the unused projection, so V6S73 passed the original suite.
Calling the bridge makes V6S73 link an import of `wasi_snapshot_preview1.random_get`.
The ported command checks both directions of the bridge before returning its result.

## Resolution

The independent check passed on the original and failed on the relevant mutants.
The ported check passed on the original and killed the corresponding mutants in the full campaign.

- File `gen/intrinsic-manifest-v6/check/adv-wasi-identity-bridge.rs`
- Cargo test `adv-wasi-identity-bridge::linked_wasi_identity_projection_requires_no_entropy`

The [original browser run](evidence/intrinsic-manifest-v6/browser-original.jsonl)
executed the same linked bridge command in Chrome, and the
[mutated browser run](evidence/intrinsic-manifest-v6/browser-V6S73.jsonl)
failed to instantiate because the browser host has no entropy import.
The [replay script](evidence/intrinsic-manifest-v6/run-browser-bridge.sh) rebuilds and runs the check.
