---
id: intrinsic-v17-exact-query-boundaries
kind: hole
class: check-gap
status: resolved
applied: [intrinsic-manifest-v17]
found-by: adversary-checks
about: [INTRINSIC-V17-ID-1, INTRINSIC-V17-SHAPE-1]
evidence: [spec/holes/evidence/intrinsic-manifest-v17/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v17/isolated-cargo.tsv, spec/holes/evidence/intrinsic-manifest-v17/isolated-cargo-provenance.txt, spec/holes/evidence/intrinsic-manifest-v17/adv-exact-query.rs, spec/holes/evidence/intrinsic-manifest-v17/adv-exact-case.rs, spec/holes/evidence/intrinsic-manifest-v17/review.md]
---

# Exact v17 identity and property lookup boundaries

Two semantic mutations passed the four original checks.
Trimming whitespace from the UTF-8 identity query admitted decorated names.
Stripping a leading BOM from a UTF-16 property query admitted decorated keys.
An isolated Rust 1.91.1 Cargo run verified that both mutations survived and that the original
implementation passed the new witness.
A fresh review then confirmed that all five checks allowed a semantic mutation that
accepted ASCII case variants of own property keys.

## Resolution

The closed v17 contract specifies exact UTF-8 identity and exact UTF-16 string key lookup
under INTRINSIC-V17-ID-1 and INTRINSIC-V17-SHAPE-1.
The ported `adv-exact-query::identity_and_property_queries_preserve_boundary_code_units` checks
canonical names and own keys across the merged inventory, including added and inherited
identities, and rejects the specified boundary variants.
It fails both mutations by returning the designated false behavioral verdict.
The separate `adv-exact-case::method_name_property_is_case_sensitive` witness verifies
that the native method has the own key `name` and rejects `Name`, which kills the
case-folding mutation.
