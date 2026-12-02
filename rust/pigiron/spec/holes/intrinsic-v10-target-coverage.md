---
id: intrinsic-v10-target-coverage
kind: hole
class: check-gap
status: open
found-by: adversary-checks
about: [INTRINSIC-V10-SHAPE-1, INTRINSIC-V10-GLOBALS-1]
evidence: [spec/holes/evidence/intrinsic-manifest-v10/predecessor-inventory.json, spec/holes/evidence/intrinsic-manifest-v10/native-qualification.json, spec/holes/evidence/intrinsic-manifest-v10/before-port.json, spec/holes/evidence/intrinsic-manifest-v10/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v10/wasm-probe.rs, spec/holes/evidence/intrinsic-manifest-v10/run-wasm.cjs, spec/holes/evidence/intrinsic-manifest-v10/original-wasm.txt, spec/holes/evidence/intrinsic-manifest-v10/S50-wasm.txt, spec/holes/evidence/intrinsic-manifest-v10/S51-wasm.txt, spec/holes/evidence/intrinsic-manifest-v10/S52-wasm.txt, gen/intrinsic-manifest-v10/mutation.json]
---

# Three Wasm-only changes require a cross-target check

The default native mutation runner cannot distinguish S50, S51 and S52.
They compile different behavior on wasm32. S50 calls a clock service during
metadata access, S51 requests entropy, and S52 loses the canonical positive-zero
slot of Number.prototype. All three violate the manifest requirements.

## Resolution

Retain these three gaps in the native mutation ledger.
An independent WASI probe queries the canonical slot and refuses clock and entropy calls.
It passes against the original and detects each changed Wasm executable.
The unit's normal native checks remain the primary gate, with this cross-target evidence
covering the target-specific conditions. Automating this secondary probe in the default
mutation runner is tracked with the Rust target's wider configuration work.
