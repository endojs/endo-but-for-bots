---
id: number-power-reference
kind: decision
status: decided
affects: [NUMBER-POWER-CLASSIFY-1, NUMBER-POWER-FINITE-1, NUMBER-POWER-BOUNDS-1, NUMBER-POWER-TARGETS-1]
---

# Version-pinned Number power reference

## Decision

Apply the ECMAScript exceptional-case classification before the pinned fdlibm
finite magnitude path. Port the bounded arithmetic to safe Rust and fix binary64
rounding semantics to make result bits replayable across native and browser Wasm.
The Number power contract records the exact source versions, digests and
floating-point operation constraints.

## Alternatives

- Delegate finite computation to a target library whose approximation may vary.
- Compose independently rounded logarithm and exponential functions or use
  exponentiation by squaring, which can change the selected finite result bits.
- Refine precision without a bound to seek correct rounding.
