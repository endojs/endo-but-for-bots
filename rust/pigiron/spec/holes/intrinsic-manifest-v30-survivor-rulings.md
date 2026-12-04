---
id: intrinsic-manifest-v30-survivor-rulings
kind: hole
about: [INTRINSIC-OBJENUM-GRAPH-1, INTRINSIC-OBJENUM-GLOBALS-1, INTRINSIC-OBJENUM-QUERY-1, INTRINSIC-OBJENUM-PROTECT-1, INTRINSIC-PROVIDER-STORAGE-1]
found-by: adversary-checks
class: decision
status: resolved
applied: [intrinsic-metadata-provider]
evidence: [spec/holes/evidence/intrinsic-manifest-v30/original-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/semantic-faults.json, spec/holes/evidence/intrinsic-manifest-v30/second-original-mutation.json, spec/registries/object-enumeration-qualification.md, gen/intrinsic-manifest-v30/check/checks.rs, spec/holes/evidence/intrinsic-manifest-v30/third-ported-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/public-api-classified-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/fresh-classified-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/neighbor-ported-mutation.json, spec/holes/evidence/intrinsic-manifest-v30/source-syntax-classified-mutation.json]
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

In the second round R2S17 trimmed outer whitespace from inherited String data.
No such payload has outer whitespace. R2S28 swapped two equal flags in every fixed
global recipe. R2S42 bypassed checking one-unit protected names. An exhaustive comparison of the predecessor predicate found none. R2S11 broke the ordering
precondition of binary search and the tool reported an invalid mutant. Its replacement
R2S44 exposed the wrong inventory order while retaining exact lookup and the suite
killed it. The coordinator also ran R2S43, an alternate form of R2S37, as a
repeated control for non-recipe names. It adds no independent check obligation.

A review report suggested the method-record check cited the Object-constructor
requirement. In the checked-in file the comment directly above
`compare_method_records` cites INTRINSIC-OBJENUM-METHOD-1 and the one directly
above `compare_object_own_rows` cites INTRINSIC-OBJENUM-OBJECT-1.

The 29-check rerun covered 104 distinct executable edits.
It killed 92 and reproduced 12 equivalent results against the frozen inventory.
Four initially invalid runs were repeated serially before classification.

R29S05 and F06 clear a sign that is already clear in the sole NumberData value,
the positive zero on Number.prototype.
F05 tests a getter-name prefix absent from every canonical getter identity before adding
a setter, so it changes no own descriptor.
F08 broadens Symbol equality into a prefix check.
Among the fixed names, only `match` is a proper prefix of another name, `matchAll`.
No owner has an own Symbol.matchAll descriptor on which this comparison could select
a different row.
R29S07 repeats the R2S37 protected-name mutation byte for byte.
The combined campaign counts this edit once.

With the 33-check suite, 102 of 119 distinct runnable edits failed an assertion
and 16 produced equivalent results.
R2S05 exceeded the full-suite time bound in a three-worker run and a serial retry.
The earlier 29-check run records the normal assertion in
`adv-lookup-grammar::intrinsic_names_are_literals` for that same edit.

R33S05 would change reconstruction of aliased static global recipes.
The predecessor has 28 static object recipes with distinct object identities,
so that branch leaves every recipe unchanged.
