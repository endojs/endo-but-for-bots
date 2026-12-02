---
id: number-radix-text-choice
kind: decision
status: convention
affects: [RADIX-TEXT-ROUND-1, RADIX-TEXT-BOUND-1]
sources: [upstream:ecma262-number-radix-text]
---

# Canonical Number radix text

## Decision

Pin the shortest round-tripping radix form and follow ES2025's recommendation
to choose the closest exact value, then an even significand if the choice is tied.
Break any residual tie by smaller magnitude. Use exact integer or rational
comparisons for boundary decisions. Expose a bounded binary64-to-text unit with
no access to VM state so native and Wasm can check the same deterministic oracle.
The existing primitive decimal formatter may be reused where it produces the
same exact text. Earlier profiles retain the existing formatter and metering.

## Alternatives

Delegating to host formatting would let ambiguous outputs differ across replay
environments. Always printing an exact positional expansion would violate the
minimum significant digit requirement for many binary64 inputs.
