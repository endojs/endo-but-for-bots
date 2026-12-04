---
id: intrinsic-manifest-v29-protection
kind: hole
about: [INTRINSIC-PROXY-GLOBALS-1, INTRINSIC-PROXY-QUERY-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v29]
evidence: [spec/holes/evidence/intrinsic-manifest-v29/original-mutation.json, spec/holes/evidence/intrinsic-manifest-v29/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v29/baseline-adv-queries.rs, spec/holes/evidence/intrinsic-manifest-v29/baseline-mutation.json]
---

# Protected names outside the recipe inventory

The original suite accepted mutants that additionally protected `constructor` or `revocable`.
INTRINSIC-PROXY-GLOBALS-1 protects exactly the v28 names plus `Proxy`.

## Resolution

Compare protection against v28 for every one-unit UTF-16 spelling and compare against
v28 plus the exact `Proxy` spelling for every own property name and global name and
their code-unit insertion variants.
The `adv-queries::adversary_protection_uses_global_names_and_exact_units` check passes against
the v29 leaf.
The final mutation report records the rejection of `PROXY-protected-extra`,
`PROXY-protected-revocable`.
