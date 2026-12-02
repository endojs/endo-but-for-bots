---
id: number-power-finite-boundaries
kind: hole
about: [NUMBER-POWER-FINITE-1]
class: check-gap
status: resolved
applied: [number-power]
found-by: adversary-checks
evidence: [spec/holes/evidence/number-power/browser-linkage.json, spec/holes/evidence/number-power/native-linkage.json, spec/holes/evidence/number-power/qualification.md, spec/holes/evidence/number-power/before-port.json, spec/holes/evidence/number-power/semantic-mutants.json, gen/number-power/check/adv-finite-boundaries.rs, gen/number-power/mutation.json]
---

# Detecting one-bit changes to finite power results

Independent fdlibm comparison found public inputs distinguishing changes to split
logarithm and exponential reconstruction, coefficient encodings, argument reduction
and scaling. The original native check suite missed errors whose output differed
only at a rounding boundary.

## Resolution

The [ported checks](../../gen/number-power/check/adv-finite-boundaries.rs)
preserve the binary64 operands and independently calculated results. Their rows
cover the mechanical comparison mutant 2d9fb6498ed00c0c and the numerical
mutants Q08, Q09, Q10, Q15, Q19, Q20, Q23, Q28, Q41, Q44, Q45, Q46, Q47,
Q50, Q52, Q54 and Q55. Q45 required a second search around the logarithm
reduction boundary. Its two new rows distinguish an altered L5 coefficient.

The restoring square-root comparison mutant `caf895c0a7acab0e` initially survived.
For exponent 0.5 and base 25/16 (bits `3ff9000000000000`), the corrected test
expects 5/4 (bits `3ff4000000000000`). The mutant returns 1.
For base `3ff97b84ced4bb09`, it again returns 1 instead of `3ff4312be0a4fb7e`.
Both the independent native square root and the unchanged production implementation
return the expected bits. A strict comparison can miss an equal trial before
the final digit. Reasoning only about equality on the last step missed this case.
The new public check distinguishes the mutant in the final mutation run.

The separate [P5 code fault](number-power-reference-coefficient.md) records
a discrepancy found in the implementation itself.

The [numerical qualification receipt](evidence/number-power/qualification.md) records
the independent native corpus, cross-target comparison and replay inputs.
