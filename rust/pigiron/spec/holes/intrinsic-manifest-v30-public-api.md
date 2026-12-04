---
id: intrinsic-manifest-v30-public-api
kind: hole
about: [INTRINSIC-OBJENUM-GLOBALS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/public-api-faults.json, spec/holes/evidence/intrinsic-manifest-v30/public-api-classified-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/public-api-runtime-green.txt, spec/holes/evidence/intrinsic-manifest-v30/public-api-runtime-red.txt, gen/intrinsic-manifest-v30/check/adv-public-api.rs]
---

# Public Rust trait and signature coverage

R29S08 removes required trait implementations from the revision-local `Global` type
while preserving the fields and values observed by the recipe checks.
The v30 Contract's Public declarations require `Global` to implement
`Clone`, `Copy`, `Debug`, `Eq` and `PartialEq`.

## Resolution

`check/adv-public-api.rs` runs
`adv-public-api::public_api_preserves_types_traits_and_signatures`.
It checks the trait bounds of public types, the public function signatures and the
Rust identities of shared reexports.
The check passes on the original and reports an assertion failure on R29S08.

The [opaque ID check](./intrinsic-manifest-v30-opaque-id.md) separately verifies
the visibility of the revision-local `Id` with a downstream compilation probe.
