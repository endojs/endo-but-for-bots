---
id: regexp-matcher-terminal-surrogate
kind: hole
about: [REMATCH-UTF16-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-matcher]
---

# A surrogate pair can end the subject

`adv-rm-utf16-split-last-pair` split a final high-low pair in Unicode mode and passed the original suite.
See the [initial mutation results](evidence/regexp-matcher/initial-mutation.txt).

## Resolution

`final_high_low_pair_is_combined` verifies the final boundary and character match without a trailing unit.
The [retained checks](../../gen/regexp-matcher/check/adv-public.rs) run in native Rust qualification.
