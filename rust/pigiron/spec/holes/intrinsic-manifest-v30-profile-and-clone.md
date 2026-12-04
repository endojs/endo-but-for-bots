---
id: intrinsic-manifest-v30-profile-and-clone
kind: hole
about: [INTRINSIC-OBJENUM-ID-1, INTRINSIC-OBJENUM-LIFT-1, INTRINSIC-OBJENUM-GRAPH-1, INTRINSIC-OBJENUM-METHOD-1, INTRINSIC-OBJENUM-GLOBALS-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/round36-faults.json, spec/holes/evidence/intrinsic-manifest-v30/round36-ported.txt, gen/intrinsic-manifest-v30/check/adv-profile-constant.rs, gen/intrinsic-manifest-v30/check/adv-clone-preserves-values.rs]
---

# Manifest constant and record clone semantics

R36S23 replaced the declared `const PROFILE` with an immutable static of the same value.
R36S24 cloned `Object.values` as `Object.entries`.
R36S25 cloned `CompartmentConstructor` as `CompartmentGlobal`.

## Resolution

The check `adv-profile-constant::profile_is_usable_as_a_rust_constant_pattern` uses the
declared constant in a pattern.
The suite passes on the original.
The official graph check on R36S23 fails while compiling this test target.
The direct Cargo diagnostic, E0532, identifies the static item in the constant pattern.

The check `adv-clone-preserves-values::manifest_records_clone_without_changing_values`
compares cloned IDs, records and values with the originals.
It passes on the original and fails on R36S24 and R36S25.
