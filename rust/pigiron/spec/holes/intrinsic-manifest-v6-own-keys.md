---
id: intrinsic-manifest-v6-own-keys
kind: hole
about: [INTRINSIC-V6-SHAPE-1]
class: check-gap
status: resolved
applied: [intrinsic-manifest-v6]
found-by: adversary-checks
evidence: [spec/holes/evidence/intrinsic-manifest-v6/before-port.json, spec/holes/evidence/intrinsic-manifest-v6/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v6/independent-verdicts.txt, spec/holes/evidence/intrinsic-manifest-v6/adv-exact-metadata-queries.rs]
---

# Exact own-key lookup

The contract compares own string keys by raw UTF-16 and own symbols by identity.
The original checks accepted V6S53, V6S54, V6S55, V6S57, V6S58, V6S62 and V6S77.
The mutants accepted altered code units or treated a symbol description as a string key.

## Resolution

The independent check passed on the original and failed on the relevant mutants.
The ported check passed on the original and killed the corresponding mutants in the full campaign.

- File `gen/intrinsic-manifest-v6/check/adv-exact-metadata-queries.rs`
- Cargo test `adv-exact-metadata-queries::own_string_lookup_rejects_non_exact_words_and_symbol_descriptions`
