---
id: bigint-arithmetic-equivalent-plans
kind: hole
about: [BIGINT-ARITH-EXACT-1, BIGINT-ARITH-DIV-1, BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1]
found-by: adversary-checks
class: clarification
status: resolved
applied: [bigint-arithmetic]
---

# Equivalent arithmetic changes

Nine altered implementations return the same allowed observations.
See the [initial results](evidence/bigint-arithmetic/initial-mutation.txt) and
[single-site definitions](evidence/bigint-arithmetic/semantic-mutants.json).

## Resolution

- `BIG-N08` — Multiplication reaches the rectangular term only if the linear debit fits. A saturated product is u64::MAX and the strictly positive linear debit still makes the addition fail. BIGINT-ARITH-WORK-1 observes the same Fuel and debit.
- `BIG-N09` — Division reaches this computation only if m >= n > 0 and the layout fits. Any per-bit expression overflow implies n is above u64::MAX / 32. Therefore m * 32 already fails and BIGINT-ARITH-WORK-1 observes the same Fuel and debit.
- `BIG-N16` — Dispatch is already paid, so remaining fuel is at most u64::MAX - 1. A bulk overflow represented by u64::MAX is unaffordable and BIGINT-ARITH-WORK-1 still observes Fuel with only dispatch paid.
- `BIG-N24` — An empty checked Int is nonnegative under the canonical representation. Testing its sign cannot alter classification in BIGINT-ARITH-DIV-1.
- `BIG-N30` — The temporary reversed sign of an empty operand can only reach the zero-copy shortcut. Normalization drops the negative sign of a zero result and a nonzero left operand retains its original sign, satisfying BIGINT-ARITH-EXACT-1.
- `BIG-N35` — Both borrow flags cannot be true. A first subtraction borrow yields a wrapping difference of at least 1, so subtracting at most 1 cannot borrow again. BIGINT-ARITH-EXACT-1 and BIGINT-ARITH-DIV-1 observe the same word and borrow.
- `BIG-N38` — The final carry column of every row is freshly zeroed and unvisited by earlier rows, so OR with carry and skipping zero both preserve BIGINT-ARITH-EXACT-1.
- `BIG-N42` — A quotient bit starts clear and is visited only once, so OR and XOR both set it under BIGINT-ARITH-DIV-1.
- `BIG-N43` — Only the address of an empty quotient slice changes. The contract leaves the offsets unspecified and requires disjointness only for nonempty slices.

The [scalar planning probes](evidence/bigint-arithmetic/adv-planning.rs) and
[arithmetic probes](evidence/bigint-arithmetic/adv-arithmetic.rs) use the public interface.
The [final classifications](evidence/bigint-arithmetic/classification.txt) and
[native Cargo receipt](evidence/bigint-arithmetic/native-cargo-receipt.json) record the results.
