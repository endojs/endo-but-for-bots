---
id: typed-array-set-manifest-queries
kind: hole
about: [INTRINSIC-TA-SET-ID-1, INTRINSIC-TA-SET-API-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v22]
evidence: [spec/holes/evidence/intrinsic-manifest-v22/frozen-inputs.json, spec/holes/evidence/intrinsic-manifest-v22/original-mutation.json, spec/holes/evidence/intrinsic-manifest-v22/semantic-mutants.json, gen/intrinsic-manifest-v22/check/adv-manifest-queries.rs, gen/intrinsic-manifest-v22/check/adv-global-recipe-order.rs, gen/intrinsic-manifest-v22/check/adv-own-string-whitespace.rs, gen/intrinsic-manifest-v22/check/adv-own-string-code-units.rs, gen/intrinsic-manifest-v22/check/adv-own-string-exact-keys.rs, gen/intrinsic-manifest-v22/mutation.json]
---

# Exact manifest queries and bootstrap order

Five semantic variants survived the first eight Rust checks for manifest v22.
They returned an inherited symbol on the new callable, changed the protected
status of `arguments`, accepted an incomplete own key, stripped whitespace
from canonical names, or reversed the initial global recipes.
The independent witnesses distinguish each variant from the generated manifest.

## Resolution

The five initial check gaps concern `INTRINSIC-TA-SET-ID-1` and
`INTRINSIC-TA-SET-API-1`.
The VM installs the global recipes sequentially.
A reversal changes the order observed by guests enumerating fresh globals,
including those of a child compartment.
`INTRINSIC-TA-SET-ID-1` requires preserving the v21 sequence of all 30 recipes,
including each recipe's flags and lifted value.

Two further variants survived the thirteen checks after those witnesses were added.
One trimmed the UTF-16 own-property key before lookup.
The other narrowed each UTF-16 unit to its low byte before comparing it with an ASCII key.
`INTRINSIC-TA-SET-API-1` requires an exact comparison, including on ill-formed input.
Separate checks distinguish both variants from the original implementation.

Two narrower versions still passed those checks.
One trimmed trailing ASCII whitespace and the other narrowed the UTF-16 key on
the new callable alone.
The [final matrix](../../gen/intrinsic-manifest-v22/check/adv-own-string-exact-keys.rs)
checks the exact `length`, `name` and `set` descriptors.
It probes spaces and nonbreaking spaces on both ends and changes every individual
code unit in turn to a non-ASCII unit or an unpaired surrogate with the same low byte.
Each variant fails a check on its promised observable behavior.
The manifest implementation required no change.

The final 16 checks passed in the isolated featureless Rust package.
Across 51 semantic mutants they rejected 47, including all nine original and
follow-up gaps.
Two mutations produced no valid verdict and their loadable alternatives were rejected.
Both remaining variants were equivalent on the specified inputs.
Fresh adjudication accepted the check-gap ruling and both equivalence rulings.
