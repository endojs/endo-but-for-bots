# Number power path counts and overflowing shift

The [kernel's published bounds](../../../../gen/number-power/src/lib.rs#L7-L37) count
executed source operations.
The huge-exponent immediate return has a budget of 0 binary64 operations and 128
integer and control operations.
The huge-exponent split-logarithm path has budgets of 64 and 256, respectively.
The general midrange path budgets 96 and 256, including subnormal normalization.
Within the floating-point budgets, the kernel assigns at most 16 operations to the
near-one logarithm, 56 to the midrange logarithm, 8 to the product and cutoff, and
32 to reconstruction and scaling.
The source scratch budget is 2,560 bytes.
[NUMBER-POWER-BOUNDS-1](../../../nodes/number-power.md#requirements)
requires work and scratch bounds across all paths.

## Huge-exponent immediate return

The changed comparisons are at
[finite dispatch](../../../../gen/number-power/src/lib.rs#L226-L269).
The high-word gate `iy > 0x43f00000` first holds at exponent magnitude bits
`43f0000100000000`.
Below are inputs at that gate, in hexadecimal.

| Mutation | Base bits | Exponent bits | Returned bits in baseline and mutant |
| --- | --- | --- | --- |
| `cca8107233bf4c94` | `3fefffffffffffff` | `43f0000100000000` | `0000000000000000` |
| `cca8107233bf4c94` | `3fefffffffffffff` | `c3f0000100000000` | `7ff0000000000000` |
| `7efb205e4f121444` | `3ff0000000000001` | `43f0000100000000` | `7ff0000000000000` |
| `7efb205e4f121444` | `3ff0000000000001` | `c3f0000100000000` | `0000000000000000` |

For the first boundary, changing `<=` to `<` bypasses the immediate exit at
high word `0x3fefffff`.
For the second, changing `>=` to `>` bypasses it at `0x3ff00000`.
Base one exits before the comparisons.
The later strict comparisons also pass these boundary values through.
The near-one section then executes 14 binary64 operations: one subtraction to
form `t`, six operations for `w`, one for `u`, three for `v`, one addition
in `high_part(u + v)` and two subtractions for the low part.
The product and sum use six more.
The cutoff short-circuits its correction because the product is strictly beyond
the boundary.
Both paths therefore execute 20 binary64 operations on these inputs, exceeding
the pinned immediate path's published zero by 20.
They fit the general huge-exponent binary64 ceiling of 64 and omit
reconstruction.

For all changed inputs, the exact subtraction `t = x - 1` is nonzero, has
magnitude at most `2^-20`, and has magnitude at least `2^-53` below one or
`2^-52` above one.
The implemented `u` has the sign of `t` and magnitude between
`1.4 |t|` and `1.5 |t|`.
The polynomial gives `|w| <= t²` and `|v| < 0.000002 |t|`, including rounding.
Clearing the low 32 bits of a normal binary64 value changes its magnitude by
less than a fraction `2^-20`.
Applying this to `u + v` and `y` gives
`|log_high| > 1.39 |t|`, `|log_low| < 0.00001 |t|`, and
`|y_high| >= (1 - 2^-20) |y|`.
The product terms are finite even at the largest finite exponent because
`|t| <= 2^-20`.
With round-to-nearest-even, the split product has the sign of `y*t` and
magnitude greater than `1.38 |y*t|`.
Here `|y*t| > 2048` below one and `|y*t| > 4096` above one.
The floating cutoffs at 1024 and −1075 therefore return the same magnitude
as immediate dispatch.
Every affected exponent is even, so the outer classification attaches no
negative sign.

## Normalization at the smallest normal binade

Mutation `2dd93e44a40f3a92` changes `<` to `<=` in the
[midrange normalization guard](../../../../gen/number-power/src/lib.rs#L276-L301).
Its extra multiply by `2^53` is exact for every base with high word
`0x00100000`.
It preserves the fraction and changes the unbiased exponent from −1022 to −969.
The branch subtracts 53 from the exponent accumulator, so the exponent,
fraction, table interval and reconstructed operand match the baseline.
All subsequent arithmetic is identical.
For example, input bits `00100000ffffffff` and `3fe8000000000000` produce
`1006a09f7606a67a` in both builds.

This branch adds one binary64 operation, a high-word extraction and an integer
subtraction to the affected normal inputs.
The same work is already included in the midrange ceiling for inputs that
require subnormal normalization.
The affected inputs take interval 0, a path also reachable after ordinary
subnormal normalization, so the added branch does not extend the published
operation or scratch ceilings.
The guard does change which inputs are scaled in the pinned argument reduction.
The [finite requirement](../../../nodes/number-power.md#requirements) and
[contract text](../../../nodes/number-power.md#contract) provide the basis for
adjudicating source conformance separately from returned bits and bounds.

## Shift at exponent magnitude 2^53

Mutation `d9028bf34ffde55f` changes `exponent >= 53` to `exponent > 53`
in [integer_kind](../../../../gen/number-power/src/lib.rs#L109-L125).
For a biased exponent encoding of 1076, the unbiased exponent is 53.
The mutant calculates `52 - 53 = -1` and casts it to `u32`, giving
`4294967295` as the shift count for a 64-bit operand.
The baseline returns even before reaching that shift.

Fresh materialization built with Rust 1.91.1 (`ed61e7d7e 2025-11-07`).
Five of eight existing tests failed in a checked debug run with
`attempt to shift left with overflow` at `src/lib.rs:121:23`.
The Rust [runner](../../../../targets/rust/runner.ts#L29-L40) treats panics as
errors outside the assertion verdict format, and the
[target](../../../../targets/rust/target.ts#L386-L419) reports a suspect run as
`mutant produced no valid test verdict`.
The recorded `invalid` describes this checked-mode policy.

A direct Cargo release run with default release overflow settings reached
assertions in three tests.
The independent classification witness is base `bff0000000000000` and
exponent `4340000000000000` (−1 raised to 2^53).
The expected result is `3ff0000000000000`, and the optimized mutant returned
`7ff8000000000000`.
The failures were `exceptional_cross_product_and_payloads`,
`specified_classification_and_extremes` and
`shared_corpus_replays_after_mixed_calls`.

From the Pigiron root, reproduce the checked and release diagnostics with:

```sh
scratch=$(mktemp -d)
node .specgraph/workflow/tools/specgraph.ts --root "$PWD" mutate number-power \
  --materialize d9028bf34ffde55f "$scratch/mutant"
manifest="$scratch/mutant/gen/number-power/Cargo.toml"
cargo test --manifest-path "$manifest" --test checks
cargo test --release --manifest-path "$manifest" --test checks
```

The first two sections' returned bits were checked with a standalone Rust
caller of `exponentiate`, linking the baseline and three fresh Specgraph
materializations individually.
