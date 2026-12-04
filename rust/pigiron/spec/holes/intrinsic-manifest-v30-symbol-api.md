---
id: intrinsic-manifest-v30-symbol-api
kind: hole
about: [INTRINSIC-OBJENUM-QUERY-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [intrinsic-manifest-v30]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/third-original-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/third-faults.json, gen/intrinsic-manifest-v30/check/adv-metadata-boundaries.rs]
---

# Exact Symbol lookup and Rust reexport identity

R3S10 wrapped the symbol lookup function and admitted the absent qualified
`Symbol.name` form. R3S12 wrapped the symbol inventory without changing its
returned slice. A Rust function item has a distinct type even when a wrapper has
the same argument and result types.

## Resolution

Compare Symbol spellings against the predecessor and compare the function item
types of both functions across the crate boundary. The checks
`symbol_names_preserve_the_predecessor_grammar` and
`symbol_functions_preserve_the_original_rust_item_identities` pass on the original.
They expose the observable differences in the corresponding changed implementations.
