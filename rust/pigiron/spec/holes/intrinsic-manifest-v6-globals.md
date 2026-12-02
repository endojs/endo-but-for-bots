---
id: intrinsic-manifest-v6-globals
kind: hole
about: [INTRINSIC-V6-GLOBALS-1]
class: check-gap
status: resolved
applied: [intrinsic-manifest-v6]
found-by: adversary-checks
evidence: [spec/holes/evidence/intrinsic-manifest-v6/before-port.json, spec/holes/evidence/intrinsic-manifest-v6/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v6/independent-verdicts.txt, spec/holes/evidence/intrinsic-manifest-v6/adv-exact-metadata-queries.rs]
---

# Exact protected names and symbol lookup

The contract preserves the predecessor protected names and well-known symbols.
The original checks accepted V6S38, V6S39, V6S40, V6S41, V6S43, V6S44, V6S45, V6S46,
V6S48, V6S49 and V6S76.
The mutants changed lookup results through normalization or accepted alternate symbol spellings.

## Resolution

The independent check passed on the original and failed on the relevant mutants.
The ported check passed on the original and killed the corresponding mutants in the full campaign.

- File `gen/intrinsic-manifest-v6/check/adv-exact-metadata-queries.rs`
- Cargo test `adv-exact-metadata-queries::protected_name_and_symbol_variants_match_v5`

The initial wording covered the symbol identities and their order.
The adjudication review found that this left alternate lookup spellings unspecified.
The revised GLOBALS-1 requirement also fixes the result of `symbol(s)` to v5 for
every input string. The same independent probes cover that explicit compatibility rule.
