---
id: intrinsic-manifest-v30-legacy-protection
kind: hole
about: [INTRINSIC-OBJENUM-PROTECT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/second-original-mutation.json, gen/intrinsic-manifest-v30/check/adv-lookup-grammar.rs, spec/holes/evidence/intrinsic-manifest-v30/third-original-mutation.json, gen/intrinsic-manifest-v30/check/adv-metadata-boundaries.rs]
---

# Protected spelling includes legacy non-recipe names

R2S37 reconstructed the protected-name predicate from global recipes and lost
`eval` and `Function`. R2S39 through R2S41 accepted altered spellings.

## Resolution

The ported checks `protection_preserves_predecessor_non_recipe_names` and
`protection_preserves_literal_utf16_spelling` use the predecessor predicate as their oracle.
The accepted checks passed on the original and failed on their corresponding faults.

R3S09 stripped a leading tab from the protected-name input.
The separate `protection_preserves_ascii_whitespace` check compares decorated
spellings with the predecessor predicate.
