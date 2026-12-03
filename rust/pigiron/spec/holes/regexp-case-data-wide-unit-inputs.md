---
id: regexp-case-data-wide-unit-inputs
kind: hole
about: [RECASE-UNIT-1, RECASE-VARIANTS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-case-data]
---

# Out-of-domain units with mapped low bits

The full-domain oracle covered every valid UTF-16 unit, and the original checks exercised
out-of-domain inputs whose low 16 bits had singleton mappings.
Two changes narrowed an out-of-domain input before canonical or reverse lookup and
survived the [original native checks](evidence/regexp-case-data/initial-mutation.txt).

## Resolution

The [native check](../../gen/regexp-case-data/check/adv-outside-units.rs) verifies that a
wide input remains its own canonical representative and sole variant when its low 16 bits
belong to a populated mapping. It covers ASCII, Greek and extended Latin examples.
Both changes fail that check. The [complete replay](evidence/regexp-case-data/final-mutation.txt)
records a failing behavioral verdict for each of 44 semantic changes with zero invalid runs.
The [native Cargo receipt](evidence/regexp-case-data/native-cargo-receipt.json) records the
Rust compiler, empty features, original lockfile and exact reviewed matcher dependency.
