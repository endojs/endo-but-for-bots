---
id: intrinsic-v11-exact-lookups
kind: hole
about: [INTRINSIC-V11-ID-1, INTRINSIC-V11-SHAPE-1, INTRINSIC-V11-GLOBALS-1]
class: check-gap
status: resolved
found-by: adversary-checks
applied: [intrinsic-manifest-v11]
evidence: [spec/holes/evidence/intrinsic-manifest-v11/before-port.json, spec/holes/evidence/intrinsic-manifest-v11/semantic-mutants.json, spec/holes/evidence/intrinsic-manifest-v11/adv-exact-query.rs, spec/holes/evidence/intrinsic-manifest-v11/witness-results.tsv, spec/holes/evidence/intrinsic-manifest-v11/witness-runs.json, spec/holes/evidence/intrinsic-manifest-v11/native-qualification.json, spec/holes/evidence/intrinsic-manifest-v11/predecessor-inventory.json, gen/intrinsic-manifest-v11/mutation.json]
---

# Exact Set intrinsic, property and symbol names

Eleven mutations accepted alternate spellings that the seven original native checks missed.
They trim whitespace, discard a leading NUL or trailing BOM, narrow UTF-16 to the low
byte, or fold a fullwidth spelling. The asserted cases cover both newly introduced names
and names inherited from the preceding manifest.

## Resolution

Five public-query checks distinguish the eleven mutations and pass on the original
generation. The witness table records each failing assertion, including both effects
of S41 on descriptor and protected-name lookup.

Mutation S16 fixes the writable flag of every lifted own data descriptor to false.
The predecessor contract freezes these properties. The native observer enumerated all
152 predecessor identities, finding 439 non-writable data descriptors and 14 accessors.
S16 preserves every promised result on this predecessor. The predecessor inventory
records the observer, its dependency lock and the exact native Cargo command.
