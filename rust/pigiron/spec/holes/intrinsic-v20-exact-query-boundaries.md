---
id: intrinsic-v20-exact-query-boundaries
kind: hole
about: [INTRINSIC-STRCCA-API-1, INTRINSIC-STRCCA-ID-1]
found-by: adversary-checks
class: check-gap
status: open
---

# Exact own-key and canonical lookups in manifest v20

Four changes to the lookup behavior survived the six original standalone checks.
They admitted leading or trailing spaces in canonical names, trailing spaces in own string
keys, a leading space in protected names, or a symbol registry name as an own string key.
The exact-match and own-key requirements already distinguish these queries.
Independent checks passed on the generated manifest and failed on each modified implementation.
The [first mutation run](evidence/intrinsic-manifest-v20/query-spelling-baseline.txt)
records the outcomes for the [five tested changes](evidence/intrinsic-manifest-v20/query-spelling-mutants.json).

A separate 54-change run found 13 observable changes that also passed the original suite.
They widened canonical UTF-8 aliases, own UTF-16 keys, protected names and symbol names.
The additional checks exercise all retained owners, including boxed and callable intrinsics,
with case variants, unpaired surrogates, NUL, whitespace and symbol-name strings.
The [initial classifications](evidence/intrinsic-manifest-v20/initial-results.md)
explain each public observation and the three equivalent changes.

## Resolution

The two ported test files exercise both sets of distinguishing queries.
The [twelve-check mutation run](evidence/intrinsic-manifest-v20/twelve-check-mutation.txt)
preserves the intermediate evidence before the retained-domain review.
