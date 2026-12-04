---
id: numeric-prefix
kind: behaviour
target: rust
world: closed
prefix: NUMPREFIX
depends: []
sources: [upstream:ecma262-parse-int-prefix, upstream:ecma262-parse-float-prefix, upstream:ecma262-string-numeric-value, upstream:ecma262-leading-trim, upstream:ecma262-numeric-whitespace, upstream:ecma262-number-rounding]
---

# Numeric prefix conversion

## Contract

The package is `pigiron-numeric-prefix` at `gen/numeric-prefix`, version
`0.0.0`, Rust edition 2024 and unpublished.
Build a featureless dependency-free library at `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration-test, benchmark, library unit-test
and doctest targets.
Register the integration target `checks` at `check/checks.rs`.

```rust
pub fn trim_start(input: &[u16]) -> &[u16];
pub fn parse_int(trimmed: &[u16], radix: i32) -> u64;
pub fn parse_float(trimmed: &[u16]) -> u64;
```

Inputs are borrowed UTF-16 code units, including isolated surrogates, with the
full slice length domain and no parser-specific limit.
The parser functions consume the provided slice without performing leading
trim themselves.
They return binary64 bits, using `0x7ff8_0000_0000_0000` for NaN.
The typed radix is the result of guest ToInt32.
The leaf neither runs guest conversions nor charges the caller's work ledger.

## Requirements

- **NUMPREFIX-TRIM-1** Return the borrowed suffix after the maximal leading run
  of units U+0009 through U+000D, U+0020, U+00A0, U+1680, U+2000 through U+200A,
  U+2028, U+2029, U+202F, U+205F, U+3000 or U+FEFF.
  Compare exact code units.
- **NUMPREFIX-INTEGER-1** Consume at most one initial ASCII plus or minus, with
  no intervening space.
  Radix zero defaults to ten and enables optional stripping of initial ASCII
  `0x` or `0X` after the sign, selecting radix 16 if stripped.
  Explicit 16 also enables stripping.
  All other radices in 2 through 36 disable stripping.
  Return NaN for any remaining radix outside 2 through 36.
  Use the maximal run of ASCII decimal digits and ASCII letters, with letters
  representing 10 through 35 without case distinction and digits at least the
  radix ending the run.
  Return NaN for an empty run.
  Round the exact integer once to binary64, nearest with ties to even, using
  the ECMAScript overflow boundary and preserving a negative sign on zero.
- **NUMPREFIX-FLOAT-1** Use the longest prefix consisting of an optional ASCII
  sign and either exact ASCII `Infinity` or a decimal significand with an
  optional exponent.
  The significand is ASCII digits optionally followed by a dot and zero or
  more ASCII digits, or a dot followed by at least one ASCII digit.
  An exponent is ASCII `e` or `E`, an optional ASCII sign, and at least one
  ASCII digit.
  An incomplete exponent leaves the significand as the prefix.
  Return NaN if there is no accepted prefix.
  Preserve sign on zero, underflow and infinity.
  Round the exact decimal once to binary64, nearest with ties to even, using
  the endpoint-equivalent RoundMVResult choice in NUMPREFIX-ROUND-1.
- **NUMPREFIX-ROUND-1** At more than 20 significant decimal digits, choose the
  truncated 20-digit endpoint if its rounded result equals the rounded exact
  decimal, otherwise choose the incremented endpoint.
  The result is therefore the exact decimal rounded to binary64.
  The endpoints enclose the exact magnitude and their separation is at most
  10^-19 of the lower positive endpoint.
  Their interval contains at most one binary64 rounding boundary, including the
  zero and overflow boundaries, so one of the two endpoint results equals that
  of the exact decimal.
- **NUMPREFIX-SPACE-1** Bound each conversion by linear time in the available
  input length plus fixed binary64 work, and constant auxiliary storage in
  units independent of text length and exponent magnitude.
  For integer conversion, the 1024-bit unsigned magnitude domain plus a proven
  overflow state suffices, with the 1024-bit overflow midpoint still rounded
  exactly.
  For decimal conversion, an equivalent bounded comparison retains at most
  800 significant digits, a nonzero discarded-tail flag and bounded length
  and scale counters, or uses a representation with equivalent fixed bounds.
  Every finite binary64 rounding boundary terminates within 800 significant
  decimal digits, including the midpoint between zero and the least subnormal.
  After an exact retained-prefix tie, a nonzero discarded digit puts the number
  above the midpoint in magnitude.
  Account for a long significand and its exponent together before deciding
  underflow or overflow, and avoid length arithmetic wraparound.

## Vectors

Text in quotes is encoded as UTF-16 with escapes interpreted as individual
code units.
`I(s,r)` and `F(s)` pass the result of `trim_start(s)` to the respective
parser.
Numbers refer to the exact binary64 result, with NaN using the declared bits.

| Input | Expected | Requirements |
| --- | --- | --- |
| Concatenate all specified trim units before `"-0XfZ"`, then call I with radix 0 | The borrowed suffix begins at the minus and I returns -15 | NUMPREFIX-TRIM-1, NUMPREFIX-INTEGER-1 |
| F on each of `"\u008512"`, `"\u180e12"`, `"\u200b12"`, `"\ud80012"`; F on `"12\ud8003"` | NaN, NaN, NaN, NaN, 12 respectively | NUMPREFIX-TRIM-1, NUMPREFIX-FLOAT-1 |
| Direct `parse_int` and `parse_float` of `" 1"` | Both NaN | NUMPREFIX-TRIM-1 |
| I on `"0x10"` with each of 0, 10, 16 and 36; I on `"0b11"` with 0; I on `"08"` with 0 | 16, 0, 16, 42804, 0 and 8 respectively | NUMPREFIX-INTEGER-1 |
| I on `"zZ!"` with 36; I on `"12"` with each of -1, 1 and 37; I on `"-0x"` with 0; I on `"-000z"` with 10 | 1295, NaN, NaN, NaN, NaN and negative zero respectively | NUMPREFIX-INTEGER-1 |
| I on `"9007199254740993"` with 10; I on `"1121202011211211122211100012101122"` with 3; I on `"2gosa7pa2gz"` with 36 | 9007199254740992, 9007199254740996 and 9007199254740996 respectively | NUMPREFIX-INTEGER-1 |
| I in radix 16 of the exact hex spelling of 2^1024 − 2^970 − 1 and of 2^1024 − 2^970 | Largest finite Number and positive infinity, respectively | NUMPREFIX-INTEGER-1, NUMPREFIX-SPACE-1 |
| F on `".1e+2tail"`, `"1.e-"`, `"-Infinitymore"`, `"infinity"`, `"0x10"`, `"1_2"`, `"+.e0"` and `"1e+ 2"` | 10, 1, negative infinity, NaN, positive zero, 1, NaN and 1 respectively | NUMPREFIX-FLOAT-1 |
| F on `"-0.0"`, `"-2e-324"`, `"3e-324"` and `"1.7976931348623159e308"` | Negative zero, negative zero, smallest positive subnormal and positive infinity respectively | NUMPREFIX-FLOAT-1 |
| F on `"1.00000000000000011102230246251565404236316680908203125"` and on the same digits followed by 800 zeros and a final 1 | `0x3ff0000000000000` and `0x3ff0000000000001` respectively | NUMPREFIX-FLOAT-1, NUMPREFIX-ROUND-1, NUMPREFIX-SPACE-1 |
| F on decimal 2^-1075 and on its exact terminating spelling followed by 800 zeros and a final 1 | Positive zero and smallest positive subnormal respectively. Construct the first text as a leading `0.` followed by the decimal spelling of 5^1075 padded on the left to 1075 digits | NUMPREFIX-FLOAT-1, NUMPREFIX-ROUND-1, NUMPREFIX-SPACE-1 |
| F on `"1"` followed by 100000 zeros then `"e-100000"`; F on `"-1e"` followed by 100000 nines | 1 and negative infinity | NUMPREFIX-FLOAT-1, NUMPREFIX-SPACE-1 |

## Decisions

The [numeric conversion decision](../decisions/numeric-global-conversion.md)
defines the deterministic rounding choices and the resource envelope.

## Open questions

None.
