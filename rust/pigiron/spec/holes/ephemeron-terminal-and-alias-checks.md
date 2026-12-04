---
id: ephemeron-terminal-and-alias-checks
kind: hole
about: [EPHMARK-COMPLETE-1, EPHMARK-ACTIVATE-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [ephemeron-mark]
evidence: [spec/holes/evidence/ephemeron-mark/conditional-faults.json, gen/ephemeron-mark/check/adv-terminal-and-alias.rs, spec/holes/evidence/ephemeron-mark/terminal-alias-checks.txt, spec/holes/evidence/ephemeron-mark/featureless-check.txt]
---

# Completion and guard aliases preserve the exact scratch-store effects

With an empty pending queue, S24 installed completion and attempted to remove an
unrelated queue entry.
S45 skipped probing a distinct key when the value happened to equal the selected owner.
The original checks missed the extra edit and charge in S24 and the suppressed store
error in S45.

## Resolution

The test `empty_selection_installs_completion_without_index_edit` checks the complete
update and its charge.
The test `selected_guard_as_value_does_not_shortcut_other_guard` checks the exact
key probe and propagates its error before any installation.
Each test passed on the original implementation and failed on the corresponding mutant.
