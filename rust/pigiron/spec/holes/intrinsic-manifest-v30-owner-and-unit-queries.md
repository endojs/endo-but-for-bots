---
id: intrinsic-manifest-v30-owner-and-unit-queries
kind: hole
about: [INTRINSIC-OBJENUM-QUERY-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/second-original-mutation.json, gen/intrinsic-manifest-v30/check/adv-lookup-grammar.rs, spec/holes/evidence/intrinsic-manifest-v30/third-original-mutation.json, gen/intrinsic-manifest-v30/check/adv-metadata-boundaries.rs, spec/holes/evidence/intrinsic-manifest-v30/round36-faults.json, spec/holes/evidence/intrinsic-manifest-v30/round36-ported.txt, gen/intrinsic-manifest-v30/check/adv-token-spellings.rs, spec/holes/evidence/intrinsic-manifest-v30/round42-faults.json, spec/holes/evidence/intrinsic-manifest-v30/round42-followups.json, spec/holes/evidence/intrinsic-manifest-v30/round42-red.txt, gen/intrinsic-manifest-v30/check/adv-own-query-domain.rs]
---

# Descriptor lookup preserves every code unit and the owner

R2S29 truncated UTF-16 units. R2S34 discarded zero-width controls. R2S35 looked
up missing rows on indirect ancestors. These changes violate own-descriptor lookup.

## Resolution

The ported checks `own_string_compares_entire_utf16_units` and
`string_query_uses_only_the_given_owner` compare results with the specified
owner’s complete descriptor sequence. The ancestor traversal is bounded by the inventory.
The accepted checks passed on the original and failed on their corresponding faults.

R3S08 stripped leading ASCII space from own String property queries.
The separate `own_string_preserves_leading_ascii_whitespace` check exercises
whitespace preceding a real own key.

R36S11 stripped matching quotes from an own String key query.
The check `adv-token-spellings::own_string_does_not_unquote_key_spellings`
compares quoted inputs with the owner’s exact descriptor rows.

R42S38, R42S48 and R42S49 interpreted brackets, qualified paths and source escapes
inside exact property keys.
R42S42 reused the previous owner’s descriptor on a query for the same spelling.
The two `adv-own-query-domain` checks compare complete keys on each actual owner.
