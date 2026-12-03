---
id: intrinsic-v20-retained-query-domains
kind: hole
about: [INTRINSIC-STRCCA-API-1, INTRINSIC-STRCCA-ID-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v20]
---

# Exact query domains for retained owners, symbols and protected names

The first twelve checks admitted a protected-name predicate derived only from initial
global recipes. Such a predicate loses the reserved names `eval` and `Function`.
A separate [five-change review](evidence/intrinsic-manifest-v20/second-round-gaps.txt)
found a prototype-chain fallback, confusion between canonical and protected names, and a
qualified symbol spelling. Under INTRINSIC-STRCCA-API-1, F20-04 distinguishes a leading BOM
in a retained UTF-16 own-key query, and F20-05 distinguishes a trailing NUL in the retained
UTF-8 canonical name query for String. The v19 public queries and v20's single new identity distinguish all six changes.

## Resolution

The additional native checks compare every retained owner across the predecessor's public
name and symbol domains. They exercise the two reservations explicitly and keep the new
method's inherited prototype properties separate from its own keys.

The [native test receipt](evidence/intrinsic-manifest-v20/native-graph-check.txt) records
24 passing checks. All six second-round changes were killed in the
[final mutation run](evidence/intrinsic-manifest-v20/final-mutation.txt).
The [frozen inputs](evidence/intrinsic-manifest-v20/frozen-inputs.json) identify the v19
contract and dependency lock, the generated Rust code, and the checked integration tests.
