---
id: numeric-global-conversion
kind: decision
status: convention
affects: [NUMPREFIX-TRIM-1, NUMPREFIX-INTEGER-1, NUMPREFIX-FLOAT-1, NUMPREFIX-ROUND-1, NUMPREFIX-SPACE-1, NUMGLOBAL66-PREDICATE-1, NUMGLOBAL66-PARSE-1, NUMGLOBAL66-WORK-1]
sources: [upstream:ecma262-parse-int-prefix, upstream:ecma262-parse-float-prefix, upstream:ecma262-string-numeric-value, upstream:ecma262-number-rounding, upstream:ecma262-leading-trim]
---

# Deterministic numeric conversion and work

## Decision

Round exact integers in each of the 35 allowed radices without using the
implementation approximation latitude or decimal significant-digit truncation
permitted by parseInt.
For a decimal with more than 20 significant digits, select the endpoint whose
binary64 result equals correctly rounding the exact value, preferring the
truncated endpoint if both qualify.
The relative endpoint separation of at most 10^-19 is narrower than the
relative spacing of binary64 midpoints, including adjacent subnormal
midpoints and the overflow boundary. Monotonic rounding ensures the
specified exact result matches at least one eligible endpoint.

Use UTF-16 code units and fixed auxiliary state for the pure prefix leaf.
Retain the ordinary ToNumber and ToString guest paths, use the full-string
numeric grammar for predicate and radix conversion, and use prefix parsing
only after the parser argument conversion.
The work constants are provisional for the opt-in native profile.
Stable admission requires evidence from the qualification workloads.
Prepay the parser's input scan and fixed numeric work under profile 66 using
the phases in NUMGLOBAL66-WORK-1.

## Alternatives

Unconditional decimal truncation can return the lower neighbor when the
full prefix lies above a midpoint, including inputs with a long tail.
Repeated binary64 accumulation introduces intermediate rounding in integer
radices. Using unbounded intermediate magnitudes ties memory and arithmetic
work to untrusted input length. Applying the host language parser before
selecting the ECMAScript prefix changes accepted tokens and incomplete
exponent behavior. Charging afterward would let work run before its grant
is checked.
