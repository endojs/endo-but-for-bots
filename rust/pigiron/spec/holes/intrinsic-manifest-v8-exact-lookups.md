---
id: intrinsic-manifest-v8-exact-lookups
kind: hole
about: [INTRINSIC-V8-ID-1, INTRINSIC-V8-SHAPE-1, INTRINSIC-V8-GLOBALS-1]
class: check-gap
status: resolved
applied: [intrinsic-manifest-v8]
found-by: adversary-checks
evidence: [spec/holes/evidence/intrinsic-manifest-v8/before-port.json, spec/holes/evidence/intrinsic-manifest-v8/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v8/independent-verdicts.txt, gen/intrinsic-manifest-v8/check/adv-exact-array-queries.rs, gen/intrinsic-manifest-v8/mutation.json]
---

# Exact Array intrinsic and property lookups

The contract accepts the listed intrinsic and symbol names exactly, compares own
string keys by UTF-16 code units, and preserves the predecessor's protected names.
The initial suite accepted six variants that removed percent delimiters or whitespace,
or compared a well-known symbol name without matching its case.

## Resolution

The independent native checks passed on the published API and rejected each affected
variant when its public lookup was altered.
Three ported integration tests now cover the affected queries.

- `adv-exact-array-queries::intrinsic_lookup_rejects_display_and_whitespace_aliases`
  covers A18M10 and A18M11.
- `adv-exact-array-queries::own_lookup_keeps_full_exact_key_on_the_selected_object`
  covers A18M16 and also confirms own lookup stops at the selected object.
- `adv-exact-array-queries::exact_symbol_and_protected_name_lookup_preserve_whitespace`
  covers A18M12, A18M13 and A18M18.
