---
id: intrinsic-manifest-v30-exact-names
kind: hole
about: [INTRINSIC-OBJENUM-ID-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/original-mutation.json, gen/intrinsic-manifest-v30/check/adv-exact-inputs.rs, spec/holes/evidence/intrinsic-manifest-v30/fresh-faults.json, spec/holes/evidence/intrinsic-manifest-v30/fresh-classified-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/neighbors-proof-mutation.json, gen/intrinsic-manifest-v30/check/adv-literal-query-neighbors.rs]
---

# Exact lookup of intrinsic names

S07 accepted an ASCII space after a canonical name. S08 accepted an extra
`globalThis.` prefix. Both map an absent spelling to an existing identity.

## Resolution

The accepted check `intrinsic_rejects_decorated_names` checks the decorated spellings
against exact inventory membership.
It passed on the original and failed on each changed implementation.

F01 treated a backslash in `Object\entries` as the canonical dot separator.
The test `adv-literal-query-neighbors::intrinsic_lookup_matches_inventory_among_single_edits`
compares single-edit UTF-8 spellings with exact inventory membership and kills F01.
