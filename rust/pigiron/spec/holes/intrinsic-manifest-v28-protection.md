---
id: intrinsic-manifest-v28-protection
kind: hole
about: [INTRINSIC-JSON-GLOBALS-1, INTRINSIC-JSON-QUERY-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v28]
evidence: [spec/holes/evidence/intrinsic-manifest-v28/original-mutation.json, spec/holes/evidence/intrinsic-manifest-v28/semantic-mutants.json, gen/intrinsic-manifest-v28/check/checks.rs, gen/intrinsic-manifest-v28/mutation.json]
---

# Protected global names with one UTF-16 code unit

The original checks covered the inherited protected names and several near
misses for `JSON`.
A mutation that explicitly protected the guest name `A` survived.

## Resolution

Compare the protected-name predicate with v27 for all 65,536 single-code-unit
inputs, including isolated surrogates.
The materialized mutation fails the new check.
