---
id: intrinsic-v20-exact-query-boundaries
kind: hole
about: [INTRINSIC-STRCCA-API-1, INTRINSIC-STRCCA-ID-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v20]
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

The [third review](evidence/intrinsic-manifest-v20/third-round-gaps.txt) distinguishes
four additional changes. Truncation of a UTF-16 code unit can admit a different same-length
key or protected name; case folding can create aliases for retained canonical names
and reserved protected names. The independent query variants cover substitution as well
as prefixes and suffixes across the predecessor catalogue.

The [fourth review](evidence/intrinsic-manifest-v20/fourth-round-gaps.txt) added
compatibility-width, bracketed member syntax, repeated dot, join-control and protected-name
policy cases. Exact lookup rejects these aliases in the predecessor and successor.

## Resolution

The independent native checks cover the distinguishing queries from all four reviews.
The [twelve-check mutation run](evidence/intrinsic-manifest-v20/twelve-check-mutation.txt)
preserves the intermediate evidence before the retained-domain review.

The [final run](evidence/intrinsic-manifest-v20/final-mutation.txt) killed 74 of 80 changes.
Three catalogue changes yielded invalid runs. Three changes were observationally equivalent
under the [frozen predecessor](evidence/intrinsic-manifest-v20/frozen-inputs.json).
The final independent review compared the exact-match implementation and every public
lookup domain with the predecessor. It found no remaining contract or check gap.
