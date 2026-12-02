---
id: number-power-reference-coefficient
kind: hole
about: [NUMBER-POWER-FINITE-1]
class: code-fault
status: resolved
applied: [number-power]
found-by: adversary-checks
evidence: [spec/holes/evidence/number-power/qualification.md, spec/holes/evidence/number-power/initial-mismatches.txt, gen/number-power/check/adv-finite-boundaries.rs]
---

# A transcribed polynomial coefficient changed the low result bit

The original approximation used `0x3e6637694b72bea4` for P5.
The published fdlibm coefficient is `0x3e66376972bea4d0`. Rounding its
decimal literal to binary64 produces the same bits as the upstream annotation.
Eight of 1,300,000 native cases differed at the least significant bit.
For example, the base `0x3ff5ae459cae8e99` and exponent `0x40571b125f60e628`
produced `0x4276d4d8acc5d5f1`. The specified result is `0x4276d4d8acc5d5f0`.

## Resolution

The [public regression](../../gen/number-power/check/adv-finite-boundaries.rs)
reproduced the discrepancy before the change. Correcting P5 made all eight cases
pass. An independent native rerun matched the pinned oracle on all 1,300,000 inputs.
The other named binary64 constants and local scaling literals were audited
against the pinned source. The reference bits and arithmetic order remain those
in the [Number power contract](../nodes/number-power.md).

The [numerical qualification receipt](evidence/number-power/qualification.md) records
the independent native corpus, cross-target comparison and replay inputs.
