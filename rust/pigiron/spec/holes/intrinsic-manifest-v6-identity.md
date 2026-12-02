---
id: intrinsic-manifest-v6-identity
kind: hole
about: [INTRINSIC-V6-ID-1]
class: check-gap
status: resolved
applied: [intrinsic-manifest-v6]
found-by: adversary-checks
evidence: [spec/holes/evidence/intrinsic-manifest-v6/before-port.json, spec/holes/evidence/intrinsic-manifest-v6/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v6/independent-verdicts.txt, spec/holes/evidence/intrinsic-manifest-v6/adv-exact-metadata-queries.rs]
---

# Exact intrinsic-name lookup

The contract resolves intrinsic names by exact UTF-8 bytes.
The original checks accepted V6S03, V6S05, V6S06, V6S07, V6S08, V6S09 and V6S15.
Each mutant admitted a noncanonical spelling through altered byte admission.

## Resolution

The independent check passed on the original and failed on the relevant mutants.
The ported check passed on the original and killed the corresponding mutants in the full campaign.

- File `gen/intrinsic-manifest-v6/check/adv-exact-metadata-queries.rs`
- Cargo test `adv-exact-metadata-queries::intrinsic_names_reject_byte_variants`
