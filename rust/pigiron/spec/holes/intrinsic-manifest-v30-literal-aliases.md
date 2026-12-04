---
id: intrinsic-manifest-v30-literal-aliases
kind: hole
about: [INTRINSIC-OBJENUM-ID-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/second-original-mutation.json, gen/intrinsic-manifest-v30/check/adv-lookup-grammar.rs, spec/holes/evidence/intrinsic-manifest-v30/third-original-mutation.json, gen/intrinsic-manifest-v30/check/adv-metadata-boundaries.rs, spec/holes/evidence/intrinsic-manifest-v30/source-syntax-faults.json, spec/holes/evidence/intrinsic-manifest-v30/source-syntax-classified-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/ported-source-mutation.txt, gen/intrinsic-manifest-v30/check/adv-source-syntax.rs, spec/holes/evidence/intrinsic-manifest-v30/round36-faults.json, spec/holes/evidence/intrinsic-manifest-v30/round36-ported.txt, gen/intrinsic-manifest-v30/check/adv-token-spellings.rs]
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

R33S02 decoded source-language Unicode escapes in intrinsic names.
The check `adv-source-syntax::intrinsic_lookup_rejects_source_escapes` replaces
letters with their four-digit and braced escape spellings and verifies a miss.

R36S02, R36S03, R36S05 and R36S07 through R36S10 normalized wrapped names,
expression suffixes or altered path separators.
The check `adv-token-spellings::intrinsic_names_preserve_token_and_path_spelling`
compares these spellings by exact inventory membership.
