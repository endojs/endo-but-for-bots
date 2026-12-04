---
id: intrinsic-manifest-v29-amended-protection
kind: hole
about: [INTRINSIC-PROXY-GLOBALS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v29]
evidence: [spec/holes/evidence/intrinsic-manifest-v29-amended/initial-mutation-classified.json, spec/holes/evidence/intrinsic-manifest-v29-amended/retained-baseline-mutation-classified.json, gen/intrinsic-manifest-v29/check/adv-amended-query-boundaries.rs, spec/holes/evidence/intrinsic-manifest-v29-amended/final-mutation.json]
---

# Exact amended manifest protection

The amended suite accepted additional protected names and malformed Proxy spellings.
The survivors include non-global Object methods, whitespace and format characters,
embedded NULs, unmatched surrogates and the one-unit name `A`.
GLOBALS-1 protects the exact v28 set plus the exact UTF-16 spelling of `Proxy`.

Surviving mutations were `P249S054`, `P249S055`, `P249S056`, `P249S057`, `P249S058`,
`P249S059`, `P249S060`, `P249S061`, `P249S062`, `P249S063`, `P249S064`, `P249S065`, `P249S066`,
`P249S067`, `P249S068`, `P249S069`, `P249S070`, `P249S071`, `P249S072`, `P249S073`, `P249S074`,
`P249S076`, `P249S110`.

## Resolution

Compare protection to v28 on targeted near misses and every single UTF-16 code unit.
The ported check is
`adv-amended-query-boundaries::protection_matches_frozen_delta_on_near_misses`.
The final mutation record shows that this check kills all listed mutants.
