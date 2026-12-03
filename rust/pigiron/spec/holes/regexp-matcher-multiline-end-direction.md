---
id: regexp-matcher-multiline-end-direction
kind: hole
about: [REMATCH-ASSERT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-matcher]
---

# Multiline End reads the successor

`adv-rm-end-read-predecessor` inspected the preceding character and passed the original suite.
See the [initial mutation results](evidence/regexp-matcher/initial-mutation.txt).

## Resolution

`multiline_end_looks_only_at_its_successor` checks interior boundaries with a line break on either side.
The [retained checks](../../gen/regexp-matcher/check/adv-public.rs) run in native Rust qualification.
