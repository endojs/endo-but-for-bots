---
id: intrinsic-manifest-v30-survivor-rulings
kind: hole
about: [INTRINSIC-OBJENUM-GRAPH-1, INTRINSIC-OBJENUM-GLOBALS-1, INTRINSIC-OBJENUM-QUERY-1, INTRINSIC-OBJENUM-PROTECT-1, INTRINSIC-PROVIDER-STORAGE-1]
found-by: adversary-checks
class: decision
status: resolved
applied: [intrinsic-metadata-provider]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/original-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/semantic-faults.json, spec/registries/object-enumeration-qualification.md]
---

# Retained v29 records and the native provider storage bound

## Resolution

S10, S23, S24 and S25 alter cases absent from the fixed predecessor inventory.
It has no negative-zero data or static global, enumerable or configurable own row,
or writable data row with an undefined value.
S11 round-trips the original floating-point bits, preserving every bit pattern.
S15's missing-getter fallback is unobservable on the fixed accessor inventory,
which contains no setter-only row.
S41 searches for a legacy getter name absent from both Object and Function.prototype.

S49 retains distinct query spellings and S50 leaks an Object record on each lookup.
They preserve the standalone answers and violate the integrated provider storage bound.
The native candidate must qualify its provider and adapter against that bound,
including arbitrary warm misses. The standalone result does not discharge this check.
