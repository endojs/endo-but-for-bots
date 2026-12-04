---
id: intrinsic-manifest-v30-literal-aliases
kind: hole
about: [INTRINSIC-OBJENUM-ID-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/second-original-mutation.json, gen/intrinsic-manifest-v30/check/adv-lookup-grammar.rs, spec/holes/evidence/intrinsic-manifest-v30/third-original-mutation.json, gen/intrinsic-manifest-v30/check/adv-metadata-boundaries.rs]
---

# Intrinsic lookup accepts the inventory spelling

R2S02 through R2S07 accepted unqualified members, source-language member syntax,
percent-delimited notation, or fullwidth spellings absent from the inventory.

## Resolution

The ported check `intrinsic_names_are_literals` derives the expected identity by
exact inventory membership for each spelling, including valid names.
The accepted checks passed on the original and failed on their corresponding faults.

R3S06 accepted a display spelling ending in `()` as a canonical intrinsic name.
The separate `intrinsic_names_are_not_expressions` check applies short Script
delimiters to inventory names and derives the expected lookup by exact membership.
