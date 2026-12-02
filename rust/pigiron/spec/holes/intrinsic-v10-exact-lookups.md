---
id: intrinsic-v10-exact-lookups
kind: hole
class: check-gap
status: resolved
applied: [intrinsic-manifest-v10]
found-by: adversary-checks
about: [INTRINSIC-V10-ID-1, INTRINSIC-V10-SHAPE-1, INTRINSIC-V10-GLOBALS-1]
evidence: [spec/holes/evidence/intrinsic-manifest-v10/predecessor-symbol-contract.md, spec/holes/evidence/intrinsic-manifest-v10/predecessor-inventory.json, spec/holes/evidence/intrinsic-manifest-v10/native-qualification.json, spec/holes/evidence/intrinsic-manifest-v10/before-port.json, spec/holes/evidence/intrinsic-manifest-v10/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v10/outcomes.tsv, spec/holes/evidence/intrinsic-manifest-v10/adv-id-hash.rs, spec/holes/evidence/intrinsic-manifest-v10/adv-identity-inputs.rs, spec/holes/evidence/intrinsic-manifest-v10/adv-own-string-inputs.rs, spec/holes/evidence/intrinsic-manifest-v10/adv-protected-inputs.rs, spec/holes/evidence/intrinsic-manifest-v10/adv-symbol-inputs.rs, gen/intrinsic-manifest-v10/mutation.json]
---

# Exact lookup names and equal identity hashes

Thirteen semantic mutations produced observable differences under the closed v10 contract
and passed the original nine native checks.
The public lookup witnesses cover stray whitespace, case folding, namespace aliases,
and a leading unpaired surrogate. A separate check hashes copies of an equal intrinsic
identity at different addresses. Each witness passes on the original table and fails on
its corresponding mutation. The outcome table identifies the distinguishing inputs.

## Resolution

The five ported checks run beside the nine blind tests. All 14 native checks pass.
Each of the 13 lookup and hash mutations now fails a public assertion.
Of 54 semantic mutations, 41 were killed, four returned no valid verdict and six
are classified as equivalent in the mutation ledger. The three Wasm-only mutations
are recorded in [the target coverage hole](intrinsic-v10-target-coverage.md).
