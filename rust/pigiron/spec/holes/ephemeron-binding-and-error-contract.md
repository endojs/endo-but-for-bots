---
id: ephemeron-binding-and-error-contract
kind: hole
about: [EPHMARK-EPOCH-1, EPHMARK-RETRY-1, EPHMARK-BUDGET-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [ephemeron-mark]
evidence: [spec/holes/evidence/ephemeron-mark/binding-and-error-faults.json, spec/holes/evidence/ephemeron-mark/binding-and-error-checks.txt, gen/ephemeron-mark/check/adv-full-width-boundaries.rs, gen/ephemeron-mark/check/adv-error-contract.rs]
---

# Complete snapshot bindings and unconstrained adapter errors

Legacy sentinel handling could accept a mismatched source or scratch binding or
bypass both comparisons when the expected snapshot matched a sentinel.
The preceding suite also missed changes requiring adapter errors to implement
`Debug` or to have a `'static` lifetime.

## Resolution

- `adv-full-width-boundaries::boundary_bindings_are_never_wildcards` covers all
  27 expected, source, and scratch combinations drawn from the zero, patterned,
  and all-ones snapshots.
  The oracle requires both equalities, and verifies progress, charged work, and
  adapter calls for every combination.
  This catches Z01 through Z03 and Z11 through Z13.
- `adv-error-contract::source_error_can_borrow_and_need_not_implement_debug`
  exercises a borrowed adapter error without `Debug`.
  It checks that the original borrowed value is returned and that the failed
  binding read is charged.
  This catches Z04 and Z05 at compilation.
- `adv-error-contract::source_error_preserves_the_original_non_clone_value`
  verifies that the original owned adapter error and its allocation survive the
  call and that the failed binding read is charged.
