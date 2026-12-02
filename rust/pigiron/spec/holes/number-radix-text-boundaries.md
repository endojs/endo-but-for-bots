---
id: number-radix-text-boundaries
kind: hole
class: check-gap
status: resolved
applied: [number-radix-text]
found-by: adversary-checks
about: [RADIX-TEXT-ROUND-1, RADIX-TEXT-BOUND-1]
evidence: [spec/holes/evidence/number-radix-text/native-qualification.json, spec/holes/evidence/number-radix-text/before-port.json, spec/holes/evidence/number-radix-text/before-port.txt, spec/holes/evidence/number-radix-text/semantic-mutants.json, spec/holes/evidence/number-radix-text/adv-reject-nan-payload.rs, spec/holes/evidence/number-radix-text/adv-above-binary-power.rs, spec/holes/evidence/number-radix-text/adv-subnormal-radix-carry.rs, spec/holes/evidence/number-radix-text/adv-borrow-chain.rs, spec/holes/evidence/number-radix-text/qualification.md, gen/number-radix-text/mutation.json]
---

# Four distinguishing inputs for radix conversion

The blind suite accepted four mutations whose results differ from the closed Number text contract.

| Mutation | Input bits and radix | Required result |
| --- | --- | --- |
| RDX007 | 7ff0000000080000, radix 10 | Reject the noncanonical signaling NaN. |
| RDX032 | 3fe0000000000001, radix 21 | Emit `0.aaaaaaaaaaab`, the shortest admissible significand. |
| RDX049 | 0000000000000014, radix 10 | Emit `1e-322`, with one significant digit. |
| RDX057 | 7104fc367dfb1c97, radix 14 | Emit `21738622a23090b` followed by 192 zeros. |

Each witness passed against the original implementation and failed against its
corresponding mutant. The carry and borrow examples expose changed output bits in
the subnormal and large integer ranges. The power-of-two neighbor exercises the
lower rounding boundary of the successor, which has already left the asymmetric
interval of the exact binary power. The NaN example distinguishes payload validation
without inspecting the implementation.

## Resolution

The four assertions now run alongside the nine blind checks.
All 13 tests pass. The final mutation run killed 51 mutants and timed one out.
Five mutants produced no valid result. Twelve survived and have equivalence
arguments in the final mutation report. All four identified faults were caught.
The final source uses the standard integer multiple predicate for divisor
normalization; this is identical to testing for zero remainder for each admitted
radix, which lies between 2 and 36.
