# Native Number radix qualification

An independent native Rust harness exercised 429,870 finite magnitude and radix pairs
and 2,560 input validity cases in release and checked-overflow builds.
The 1,077-byte limit was reached by the negative least binary64 subnormal in radix two.
All decimal outputs parsed to the original binary64 bits.

The [interval oracle](interval-oracle.py) checks both neighboring radix buckets
against exact binary64 rounding intervals with arbitrary-precision integer arithmetic.
It compared 578,328 magnitude and radix pairs with the public Rust formatter,
including 21,292 radix bucket crossings and 213 ties in distance.
A separate sweep of 147,000 pairs encountered 71,593 ties.
Both comparisons found zero disagreements.

Build the [line-oriented Rust driver](oracle-driver.rs) against the leaf as a release
binary named `driver`. From the directory containing that binary, run the oracle
with Python 3 and repeat with the argument `ties` for the midpoint sweep.
The script checks the sequence of responses against its independent exact results.

The nine blind checks include 247 fixed positive vectors and their negative counterparts,
and 1,120 seeded inputs across all 35 radices. The native check adversary ran all nine
mechanical mutants and 60 additional semantic mutants.
The original suite left 16 survivors. Four have public counterexamples in this directory.
The mutation reports retain the individual explanations for the other twelve.

The [native check receipt](native-qualification.json) records the compiler identity,
isolated Cargo.lock, frozen Cargo invocations, test profile, enabled features
and all 13 successful native checks. The interval and midpoint sweeps were also rerun
against the final implementation with Rust 1.91.1, optimization level 3 and
overflow checks enabled. They retained the results above.
