---
id: regexp-matcher-capture-clear-range
kind: hole
about: [REMATCH-CAPTURE-1, REMATCH-REPEAT-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-matcher]
---

# Capture clearing stays inside the repeated child

`adv-rm-clear-includes-left` cleared a capture belonging to an earlier sibling and passed the original suite.
See the [initial mutation results](evidence/regexp-matcher/initial-mutation.txt).

## Resolution

`repeat_clears_only_its_child_subtree` verifies the earlier capture and its span after a second iteration.
The [retained checks](../../gen/regexp-matcher/check/adv-public.rs) run in native Rust qualification.
