---
id: bigint-arithmetic
kind: behaviour
target: rust
world: closed
prefix: BIGINT-ARITH
depends: []
upstream: [ecmascript:spec.html]
sources: [upstream:ecma262-bigint-arithmetic]
---

# Exact BigInt arithmetic

## Contract

This independent leaf takes already-coerced integers and implements negation,
comparison, addition, subtraction, multiplication, and quotient with remainder.
It requires safe Rust, has no runtime dependencies on other PigIron units or external
libraries, and uses caller-provided memory and fuel. It neither allocates nor calls
the guest, storage, VM, runtime allocator, or host. Its native qualification is
independent of Script admission and it need not link into any shipping engine.

An integer is a sign and a magnitude in little-endian base-2^32 limbs.
Zero has an empty magnitude and nonnegative sign. Every nonempty magnitude
has a nonzero last limb. Endianness here describes limb significance and is
independent of the in-memory byte order of Rust integers. This is an arithmetic
representation, with no commitment to a wire format. Sign, emptiness, and the
highest limb allow constant-cost canonical validation. Limb words use all 32 bits.

The Rust declaration below defines the shape of the interface. The checked view has
private fields. An outcome borrowing workspace is valid only while that workspace
remains borrowed.

```rust
pub struct Int<'a> { /* private */ }
impl<'a> Int<'a> {
    pub fn is_negative(&self) -> bool;
    pub fn limbs(&self) -> &'a [u32];
}
pub enum Request<'a> {
    Negate(Int<'a>),
    Binary { op: BinaryOp, left: Int<'a>, right: Int<'a> },
}
pub enum BinaryOp { Compare, Add, Subtract, Multiply, DivRem }
pub enum Shape {
    Negate { limbs: u64 },
    Binary { op: BinaryOp, left: u64, right: u64, same_sign: bool },
}
pub fn preflight(
    shape: Shape, available_words: u64, fuel_remaining: &mut u64,
) -> Result<u64, ArithmeticError>;
pub enum LayoutError { UnrepresentableWorkspace }
pub enum ArithmeticError { DivisionByZero, Workspace, Fuel }
pub enum Outcome<'a> {
    Integer(Int<'a>),
    Order(core::cmp::Ordering),
    DivRem { quotient: Int<'a>, remainder: Int<'a> },
}
pub fn view(negative: bool, limbs: &[u32]) -> Option<Int<'_>>;
pub fn workspace_limbs(request: &Request<'_>) -> Result<u64, LayoutError>;
pub fn execute<'a>(
    request: Request<'_>,
    workspace: &'a mut [u32],
    fuel_remaining: &mut u64,
) -> Result<Outcome<'a>, ArithmeticError>;
```

`BinaryOp` is the binary operation selector. `view` recognizes the canonical form above;
`Int` exposes read access to its sign and limbs.
A checked view borrows the input limbs immutably for their lifetime.
Use `view` again to construct another view of the same input.
Requests consume their checked views. Returned integer limbs borrow only the workspace,
and the caller may read them while that borrow is live. Nonempty quotient and remainder
slices occupy disjoint ranges within the prefix. Their offsets and the contents of
prefix words outside the returned slices are unspecified on success.
`workspace_limbs` is an advisory, constant-work sizing query over checked views. Division by zero needs zero words;
`execute` still applies the failure order below. A caller must not substitute
an advisory sizing or backing-allocation failure for the semantic classification
and charging performed by `execute`.

## Requirements

- **BIGINT-ARITH-EXACT-1** — Interpret each admitted input as its mathematical
  integer. Negation, addition, subtraction and multiplication return the exact
  integer with no truncation. Comparison returns mathematical order, and equality
  is equivalence with `Equal`. No binary64, fixed-width narrowing of the integer,
  or host numeric conversion participates. Return the unique zero form on
  cancellation and for every zero result. A negative result carries the sign on
  its magnitude regardless of the magnitude's highest bit.
- **BIGINT-ARITH-DIV-1** — If divisor is zero, return `DivisionByZero` for either
  requested projection, including a zero dividend. Otherwise return quotient
  truncated toward zero and remainder defined by `x = y*q + r`, with
  `|r| < |y|` and nonzero remainder having the dividend's sign. An exact quotient
  has zero remainder. A quotient of magnitude zero is canonical zero, including
  when signs differ. The integration maps this mathematical error to ECMAScript
  RangeError. The pair is a shared implementation boundary for divide and remainder.
- **BIGINT-ARITH-BOUNDS-1** — Use checked logical lengths, disjoint workspace
  slices and bounded carry, borrow and bit calculations. Use no fixed numeric
  size ceiling. The result must fit the published workspace layout or reach
  `Workspace`; workspace denotes storage capacity for this procedure, including
  its scratch, and may exceed the canonical output size. Missing fuel and memory
  are engine resource outcomes. A storage shortage never becomes RangeError
  or a rounded integer. Access no word beyond the published workspace prefix.
- **BIGINT-ARITH-WORK-1** — Apply the debit and failure order below.
  Compute costs with checked `u64` operations on logical lengths before
  entering any input-sized loop or touching workspace. The same logical
  capacities, operands and starting fuel give the same result and debit
  regardless of machine, spare workspace contents or optimization. All expected
  classification and resource errors leave workspace untouched. An implementation
  may do fewer word operations after precharge and consumes the same logical fuel.
- **BIGINT-ARITH-CHECK-1** — Qualify arithmetic independently in native Rust.
  Verify the table, an independent arbitrary-integer oracle corpus, deterministic
  shortfalls and workspace canaries. Exercise grouped signs, varying widths,
  cancellation, full-width words, long chains, and a short dividend with a wide
  divisor. Exercise quotient and remainder against independent oracle values and
  the division identity. Verify the closed leaf admits no platform-dependent
  semantics or runtime dependency.

## Layout and logical work

Let `m` and `n` be operand lengths, `k = max(m,n)` and `s` the words in the
workspace prefix. Counts are in 32-bit words. Branch only on bounded metadata
when choosing a row. A divisor with more limbs than the dividend necessarily
has strictly larger magnitude. This allows a div/rem branch without inspecting
the divisor's digits.

| Operation | Condition | Workspace `s` | Bulk credits |
| --- | --- | ---: | ---: |
| Negate | All | `m` | `2*m` |
| Compare | Signs or widths decide order | 0 | 0 |
| Compare | Equal sign and equal width | 0 | `m` |
| Add or subtract | Both zero | 0 | 0 |
| Add or subtract | Exactly one zero | `k` | `2*k` |
| Add or subtract | Both nonzero | `k+1` | `4*s` |
| Multiply | Either zero | 0 | 0 |
| Multiply | Both nonzero | `m+n` | `3*s + m*n` |
| DivRem | Zero divisor | 0 | 0 |
| DivRem | Zero dividend, nonzero divisor | 0 | 0 |
| DivRem | `0 < m < n` | `m` | `2*m` |
| DivRem | `m >= n > 0` | `m+n+1` | `2*s + m*32*(3*(n+1)+2)` |

One bulk credit denotes one scheduled word-loop unit. It covers bounded 32/64-bit
operations and a bounded number of reads/writes. It is neither a cycle count nor
the selected VM tariff. Linear allowances cover initialization, copying and
normalization as appropriate. For addition and subtraction the four allowances
cover at most one comparison, one arithmetic pass, one initialization pass and one
normalization pass. Multiplication's rectangular term covers every product-and-accumulate
cell; linear allowances cover initialization, one final carry store per row, and
normalization. Division's per-bit term covers shift with bit insertion, comparison,
possible subtraction, and constant cursor and quotient work. The division sizing is a
reference algorithm policy. More economical algorithms may preserve its logical
debits and layout; changing those observable boundaries needs independent review.

Charge and classify in this order.

1. Debit one dispatch credit. If unavailable, return `Fuel` with fuel unchanged.
2. Detect division by zero and return `DivisionByZero`, consuming only dispatch.
3. Check the logical workspace sizing arithmetic and availability. A size overflow,
   a prefix unrepresentable on the host, or a too-short slice returns `Workspace`.
   Dispatch remains consumed. Spare words beyond the prefix never count as work.
4. Compute and atomically debit the bulk credits. An unrepresentable bulk cost
   cannot fit the remaining `u64` fuel and returns `Fuel`, keeping only the dispatch
   debit. A representable shortfall does the same.
5. Execute with paid workspace, then return checked canonical views of the used
   portion or an order. No further fallible budget check occurs in the pure leaf.

The public scalar preflight applies steps 1–4 to logical metadata and returns the needed
prefix length on success. It performs no allocation and reads no operand or scratch words.
Use the left and right magnitude lengths for a binary shape. Only Compare inspects
`same_sign`; a caller with canonical inputs supplies whether their signs agree.
Synthetic lengths and capacities span the full u64 domain independently of native address
width. No usize conversion is part of this logical query.
On either return path its fuel result is exactly the one prescribed above, including the
dispatch debit on every failure after step 1.
An adapter may probe a copy of its fuel balance before allocating scratch.
Execution charges the live balance exactly once.
For representable lengths and equal available capacity, preflight and execute agree
on the remaining fuel and on every domain, workspace and fuel failure.

These rules define atomic precharge. A future delivery adapter must reserve the
capacity deterministically and preserve this precedence across its own resource
boundary. Delivery traps and rollback remain responsibilities of that adapter.

## Reference procedures

For addition and subtraction, combine signs first; subtract by reversing the
nonzero second sign. For equal effective signs, add magnitudes and propagate carry.
For opposite signs, compare magnitudes high to low and subtract the smaller from
the larger, taking the larger's effective sign. Normalize within the charged prefix.

Schoolbook multiplication initializes `m+n` output words, then visits each limb
pair and adds to the destination column using an unsigned widening accumulator.
For radix `B = 2^32`, `(B-1)^2 + 2*(B-1) = B^2-1`; a product, destination
word and incoming carry fit in `u64`. A row's final carry writes the previously
unvisited final column of that row. Neither a carry scan nor a wider integer
accumulator is necessary.

For division in the general row, initialize an `m`-word quotient and `n+1`-word
remainder. Visit dividend limbs from high to low and each limb's 32 bits from high
to low, including leading zeros within the top limb. For each bit, shift remainder
left by one and insert the bit. Compare with the divisor padded with a zero high
word. If at least the divisor, subtract it once and set the current quotient bit.
From the inductive bound `r < d`, the next shifted remainder satisfies
`2*r+bit < 2*d`, so one extra word and one subtraction suffice. Compute with
nested word/bit cursors rather than a flattened host-size bit count.
Apply quotient XOR sign and dividend remainder sign only after normalizing.
When `0 < m < n`, copy the dividend directly as remainder and return zero quotient.
Compare equal-sign magnitudes by width, then by descending limbs when widths match.
Reverse the resulting magnitude order when both inputs are negative.

## Vectors

Use `B = 2^32` and `U = B-1`. Decimal values here describe mathematical integers.
An expected digit list is ordered least significant first.

| Requirement | Input | Observation |
| --- | --- | --- |
| BIGINT-ARITH-EXACT-1 | Checked magnitude `[]` with negative sign; `[9,0]` | Both views rejected; `[0,1]` valid |
| BIGINT-ARITH-EXACT-1 | Negate zero and then negate `[0,0,1]` | Canonical zero; negative `[0,0,1]` |
| BIGINT-ARITH-EXACT-1 | `(B^4-1)+1` and `B^4-1` via subtracting 1 from `B^4` | `[0,0,0,0,1]` and `[U,U,U,U]` |
| BIGINT-ARITH-EXACT-1 | `-(B^6+1)+(B^6+1)`; `0-(-B^2)` | Canonical zero; positive `[0,0,1]` |
| BIGINT-ARITH-EXACT-1 | `-(B^2+1)` compared with `-B^2`; independent equal encodings of `B^3` | Less; Equal |
| BIGINT-ARITH-EXACT-1 | `(B^2-1)^2` and `0*(-B^12000)` | `[1,0,U-1,U]`; canonical zero without workspace |
| BIGINT-ARITH-DIV-1 | `(x,y) = (7,3), (-7,3), (7,-3), (-7,-3)` | `(2,1), (-2,-1), (-2,1), (2,-1)` |
| BIGINT-ARITH-DIV-1 | `(-3,B^20)`; `(-(B^3-1),B-1)` | `(0,-3)`; `(-(B^2+B+1),0)` |
| BIGINT-ARITH-DIV-1 | `(B^4+5,B^2+1)`; `(B^3-1,B^3-1)` | `(B^2-1,6)`; `(1,0)` |
| BIGINT-ARITH-DIV-1 | `(B*(B-2)+(B-1), B-1)` | `(B-1,B-2)`; intermediate remainder requires the guard word |
| BIGINT-ARITH-DIV-1 | `(0,0)` with one credit and no workspace | DivisionByZero; one consumed |
| BIGINT-ARITH-WORK-1 | `(0,0)` with zero credits | Fuel; zero consumed |
| BIGINT-ARITH-WORK-1 | Multiply operands of 1 and 2 limbs, with 3 workspace words | Total 12 credits; 11 fails after dispatch, 12 succeeds |
| BIGINT-ARITH-WORK-1 | Same multiply, 2 words and 11 credits | Workspace before bulk shortfall; one consumed |
| BIGINT-ARITH-WORK-1 | Divide operands of lengths 2 and 1 with 4 workspace words | Total 521 credits independent of signs, quotient or remainder |
| BIGINT-ARITH-WORK-1 | Repeat operation with exact workspace and then a longer slice filled with sentinels | Same result and debit; only prefix may change |
| BIGINT-ARITH-BOUNDS-1 | Preflight Add with two u64::MAX lengths and u64::MAX capacity and fuel | Layout overflows, Workspace with fuel u64::MAX − 1 |
| BIGINT-ARITH-WORK-1 | Preflight Multiply with both lengths 2^32, capacity 2^33 and u64::MAX fuel | Layout fits, bulk overflows, Fuel with only dispatch consumed |
| BIGINT-ARITH-WORK-1 | Repeat the previous Multiply with capacity 2^33 − 1 | Workspace precedes bulk overflow, with only dispatch consumed |
| BIGINT-ARITH-CHECK-1 | Add 1 to an operand with 4096 limbs all `U`; run randomized division at 1–512 bits and structured dense/sparse cases above 4096 bits | Full carry through all limbs; exact independent results across sizes |

For oracle generation use an independent mathematical integer implementation with
sign-explicit division: derive the quotient from absolute values, then apply sign and
derive remainder by subtraction. Also hand-check the listed known answers.
An oracle is development-only. Native qualification must exercise the real leaf
rather than reproducing its algorithms in a host-only test.

## Decisions

[Arithmetic workspace and credits](../decisions/bigint-arithmetic-workspace.md)
sets the representation, layout and failure precedence for
BIGINT-ARITH-EXACT-1, BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1 and
BIGINT-ARITH-CHECK-1.

The [guest integration roadmap](bigint-integration-roadmap.md) covers Script execution,
durable values and replay.

## Open questions

Confirm the proposed workspace and credit policy in
[bigint-arithmetic-workspace](../decisions/bigint-arithmetic-workspace.md).
It affects BIGINT-ARITH-EXACT-1, BIGINT-ARITH-BOUNDS-1, BIGINT-ARITH-WORK-1 and
BIGINT-ARITH-CHECK-1.

## Design review

- **Cancellation and resource order.** Equal large opposite operands can produce zero.
  The arithmetic workspace allowance comes from input sizes and describes this leaf's
  admitted execution envelope. A shortage is a workspace outcome even if the
  mathematical result would be small. An independent result-size cap must use
  the canonical result, or a proof of impossible fit. Caller code must honor
  the semantic zero-divisor check before making an allocator failure observable.
- **Atomicity and host width.** Validate both layout and the checked logical debit
  before writes. Keep the dispatch debit consumed on later failures. A 32-bit target and
  a 64-bit target can only expose equivalent outcomes for the same available logical
  capacity. Supplying a portable capacity and translating it to host storage are
  adapter obligations. The Rust interface by itself does not confer a portable
  allocator policy.
- **Long division.** The shift uses a guard word even when the remainder's previous
  top bit was clear; the divisor compare and subtraction include the guard.
  A divisor's top limb may be full. Truncation is sign application after unsigned
  division. Mutants that compare the wrong sign, round negative division down,
  give remainder the divisor's sign, or discard the guard word must be rejected
  by native checks.
- **Fuel and scratch.** An implementation must not zero, scan, or copy unused
  caller workspace. Verify both failure paths and success with nonzero sentinels,
  including cap-plus-one and fuel-minus-one pairs. Cover overflow ordering by
  exercising the checked scalar planning code with synthetic sizes rather than
  allocating a huge operand solely to provoke an unrepresentable tariff.
