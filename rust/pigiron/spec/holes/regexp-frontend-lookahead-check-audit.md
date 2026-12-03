---
id: regexp-frontend-lookahead-check-audit
kind: hole
about: [REFLOOK-UNCHECKED-1, REFLOOK-CONTROL-1, REFLOOK-LIMIT-1, REFLOOK-DECIMAL-1, REFLOOK-CLASS-1, REFLOOK-PATTERN-1, REFLOOK-NORMAL-1, REFLOOK-REFERENCE-1, REFLOOK-WORK-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [regexp-frontend-lookahead-v2]
evidence: [spec/holes/evidence/regexp-frontend-lookahead-v2/held-out-mutation.txt]
---

# Successor frontend grammar and work checks

The ten-check suite left observable gaps for unclosed-group reference handling,
zero significant digits, direct lookbehind quantification, scoped modifier syntax,
modifier depth quota, quantified empty groups, class ranges and unchecked capture
introducer stopping offsets.

## Resolution

Port the eleven held-out cases as
[adversarial checks](../../gen/regexp-frontend-lookahead-v2/check/adv-frontend-check-audit.rs).
The native public batch killed the twelve targeted edits, including two edits that
change the same equal-endpoint boundary.
