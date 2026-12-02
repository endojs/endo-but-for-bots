---
id: number-power-source-audit
kind: hole
about: [NUMBER-POWER-FINITE-1, NUMBER-POWER-BOUNDS-1]
class: check-gap
status: open
found-by: adversary-checks
evidence: [spec/holes/evidence/number-power/browser-linkage.json, spec/holes/evidence/number-power/native-linkage.json, spec/holes/evidence/number-power/bounds-evidence.md, spec/holes/evidence/number-power/final-classifications.txt, spec/holes/evidence/number-power/qualification.md, spec/holes/evidence/number-power/source-audit.rs, spec/holes/evidence/number-power/after-correction.txt, gen/number-power/mutation.json]
---

# Limits of the public result corpus

Eleven deliberate changes to the reviewed arithmetic or work paths pass the
returned-bit tests. The source audit and the branch counts distinguish these changes in the materialized variants. The production source preserves the prescribed
coefficient, order, predicates and operation bounds.

| Change | Requirement and evidence |
| --- | --- |
| Q06 adds a floating addition on the exponent-one path | The documented exact-exit path has zero floating operations. A positive finite input has the same result after adding positive zero. |
| Q16 drops the small overflow correction term | The reference uses the term when testing an intermediate product on the overflow boundary. A targeted search has yet to produce different returned bits. |
| Q17 changes the underflow comparison at equality | The reference uses an inclusive comparison. At the distinguishing equality the residual is zero and rounding the reconstructed half-subnormal gives zero. |
| Q26 and Q27 regroup the split logarithm | Intermediate truncation can change. A search around those transitions found no differing final result in 1,597,854 inputs. |
| Q35 changes the scaling cutoff by one | The additional exponent produces a magnitude below half the least subnormal, which rounds to zero. The reference uses the original cutoff. |
| Q53 changes the low bit of the logarithm-of-two constant | The literal differs from the pinned coefficient. General and directed searches have not yet distinguished the rounded output. |
| Earlier saturation at exponent high word 0x43f00000 | For a non-one base immediately adjacent to one, the changed comparison skips the prescribed split-logarithm product and cutoff. Both routes return identical bits. |
| Two huge-exponent cutoffs admit an extra near-one input | The published immediate branch has a zero floating-operation budget for these inputs. Each alternate path performs twenty operations before returning the same saturation result. |
| Normalization also prescales the lowest normal binade with high word 0x00100000 | The added operation is exact and within the midrange work bound. It changes the prescribed midrange normalization sequence for a normal input. |

## Resolution

Keep the eleven outcomes visible as gaps in automatic coverage.
The retained source audit applies to this implementation revision. It compares
specific source fragments and needs review if an equivalent implementation changes
its spelling. The public tests and the manual source review supply different
evidence. Continue looking for discriminating inputs for Q16, Q26, Q27 and Q53.

The [branch-count evidence](evidence/number-power/bounds-evidence.md) supplies
distinguishing inputs and the checked and optimized outcomes of the overflowing-shift
mutant. The default Rust runner recorded this mutant as invalid when a test panicked.
The optimized run distinguished it with a returned-bits assertion.
The [final classification record](evidence/number-power/final-classifications.txt)
retains the eleven automatic check gaps.
The [finite boundary record](number-power-finite-boundaries.md) gives two inputs that
distinguish the square-root comparison.

The [numerical qualification receipt](evidence/number-power/qualification.md) records
the independent native corpus, cross-target comparison and replay inputs.
