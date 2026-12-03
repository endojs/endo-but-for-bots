---
id: script-bigint-arithmetic
kind: registry
target: rust
depends: [bigint-guest-arithmetic, script-bigint-primitive, script-bindings-and-operators, script-wire-evolution, intrinsic-manifest-v19, store, sqlite, fuel-balance]
affects: [BIGINT-OPS-UNARY-1, BIGINT-OPS-BINARY-1, BIGINT-OPS-EXACT-1, BIGINT-OPS-REFERENCE-1, BIGINT-OPS-WORK-1, BIGINT-OPS-RESTART-1]
---

# Candidate native BigInt arithmetic ABI

| Field | Native development candidate |
| --- | --- |
| Script profile | 47 (BigIntArithmetic47) |
| Header after PIGIRON with NUL | 02 00 2f 00 01 00 00 00 00 00 00 00 |
| Wire and goal | Wire 2, Script 1, reserved zero |
| Base checkpoint | 47 |
| Base work schedule | pigiron-script-work-47 |
| Realm manifest | locked-realm-bootstrap-v19 |
| Consumer invocation extension checkpoint | 47+consumer-invoke-1 |
| Consumer invocation extension work schedule | pigiron-script-work-47+consumer-invoke-1 |

Inherit native development profile 46's Script syntax, wire framing, limits,
Value forms and continuation schema.
Use the existing canonical-key member reference operations for all five admitted
public member compound assignments.
Use the same constant tag 03, Value tag 0d and canonical payload in their
respective namespaces.
Keep the existing source and Code digest domains.
The profile header is authenticated in the complete Code bytes.
Match the exact checkpoint, schedule, profile and manifest before accepting
Code or references for execution or transfer, including for BigInt-free records.
Use the base schedule for Script work and the extension for consumer invocation
when enrolled.
Earlier tuples remain readable through their own selectors and retain their own
operators, digests, schedules and unsupported outcomes.
Cross-tuple grant or Code references, open and transfer fail before execution
or publication.
Each checkpoint or transfer is encoded on its originating tuple.
This registry assigns only an explicit native development selector.

## Compound identifier references

For an identifier target of any of the five compound operators, emit
`GetNameReference name; RHS; Binary op; SetNameReference get`, where `get`
identifies that GetNameReference.
The same lowering serves every operand type.
Member targets use the inherited canonical-key pair (69 and 6a), with one
ordinary instruction debit per instruction and the pair's existing property
charges.
Private and super targets retain their inherited lowering.
Profiles through 46 keep their own lowering, instructions and metering.

The following instructions are admitted only under profile 47.
Their immediates are unsigned 32-bit little-endian.
Operand stacks are listed from bottom to top and the left ellipsis denotes an
unchanged prefix.

| Opcode (hex) | Instruction and immediate | Ordinary operand effect | Private reference stack effect |
| --- | --- | --- | --- |
| 8d | GetNameReference, zero-based index into the Code constant table for the identifier name | `[…] → […, old]` | Push a reference identified by this instruction |
| 8e | SetNameReference, byte offset from the start of the same instruction stream to the matching GetNameReference opcode byte | `[…, new] → […, new]` | Consume the top reference from that GetNameReference |

GetNameReference resolves the name once and immediately reads the old value
through that reference.
Use the inherited identifier lookup and old Value read, with one credit before
each instantiated local scope is probed, existing selected-cell and global
property work, and the usual operand retention debit for the old Value.
A missing binding or an uninitialized cell raises the ordinary strict
ReferenceError before RHS evaluation and leaves no new live reference.
A getter can throw before the instruction succeeds.
Record the selected local scope or home Global Environment Record in an
inherited live binding reference entry.
A Script lexical cell belongs to the Global Environment Record's declarative
record, so both Script lexical and object-backed names record that same global
environment.
The entry is separate from the guest operand stack.

SetNameReference consumes the held reference and uses its verified name and
strict PutValue semantics.
For a local cell, read that exact cell and apply its existing assignment and
point-write tariffs.
With a held Global Environment Record, delegate to its current declarative
record if the name exists there, otherwise to its strict object record.
This follows the pinned Global Environment Record SetMutableBinding algorithm
even if the property or lexical binding changed during coercion or RHS work.
The strict object record checks for the property and then performs the ordinary
write, with no repeated local scope search.
Charge the ordinary selected-cell reads, property checks and writes, and
BigInt retention, encoding and staging where they occur.
Return the assigned Value via the usual operand retention debit after a
successful PutValue.
Both opcodes pay the standard one-credit instruction debit.
Keeping or dropping the live reference has no additional runtime debit.

Check both instructions and all immediates in the whole instruction stream,
including unreachable code.
The name is a tag 02 String constant and must pass the inherited strict
identifier assignment-target validation and decoded operand limits.
The SetNameReference offset names an earlier instruction boundary in the same
stream containing GetNameReference.
Require exactly one associated SetNameReference per GetNameReference and require
the closed intervals from gets to their associated sets to be nested or disjoint.
Track this reference kind and resolve identity on the inherited verified private
reference stack, independently of ordinary Values and pattern references.
No pattern write may consume a compound reference and no SetNameReference may
consume a pattern reference.
At reachable branches and joins enforce the inherited typed-flow, scope,
operand-floor and private stack agreements, including matching origin and the
inherited live reference depth limit.
The reference must remain live with its source scope until the matching write
or an abrupt completion that exits its interval.
A normal edge may not enter the interval past its get or leave it past its set.
Apply the same rules in protected and otherwise unreachable private-expression
verification.
Caught throws, returns and other abrupt edges trim to the verified reference
depth of the destination under the inherited unwind rules.
Delivery traps abandon the full active frame without running guest cleanup.

At suspension retain the ordinary operands and the live reference separately.
The existing continuation slot is the get opcode byte offset as big-endian
u32 followed by base tag 00 and big-endian scope u64, or base tag 01 alone
for the home Global Environment Record.
Use the inherited key namespace, slot order, header count, reference and scope
charges for capture and restore, and reference lifetime and reachability rules.
Reject tags 02 and 03 for a compound reference.
An unresolved GetNameReference cannot succeed, and tag 01 already represents
a Script lexical name in its Global Environment Record.
On wake require the exact original tuple, Code and verified suspension site,
slot count, order and offset.
Recover the reference kind and name from the verified GetNameReference.
Validate scope identity against the restored scope path and the binding for its
name using the inherited slot checks.
Require the nearest eligible local declarative scope for the name when one
exists, otherwise require the frame's home Global Environment Record without
querying that record's current declarative cells or object properties on restore.
Reject a wrong base, offset, site or reference kind before resumed guest work
or publication.

Cold-wake a suspended `async function bump(p) { let x = 7n; return x += await p; }`
with `p` fulfilled by `1n` and observe `8n` with the original selected cell.
Repeat for a Script lexical binding and through ordinary and async generator
suspensions where the RHS is admitted.
With a suspended global identifier assignment, remove its configurable
global property in a separate delivery and wake with a successful arithmetic
operand.
The arithmetic precedes the ordinary strict ReferenceError at the write
when no declarative binding exists, and the property stays absent.
Also wake with a rejected RHS and confirm there is no arithmetic or write.
For nested `x += (y *= await p)`, ensure the two slots restore in original order.
Corrupt either offset, its tag, order or scope identity and require rejection
before resumed guest effects.
An arithmetic fuel trap after resume rolls back the wake's staged writes, jobs
and effects, with the previous durable suspension available for retry.

## Super property updates

For a named or computed super property update, prepare the inherited super reference
and emit `SuperGet 02; SuperFinish mode`.
The get retains the selected base and canonical property key with the original
effective receiver in the inherited super reference representation.
The receiver is explicit in a derived receiver context and implicit in the frame
otherwise.

Under profile 47, the inherited opcode `66` (SuperFinish) admits four additional
one-byte modes.

| Mode (hex) | Update |
| --- | --- |
| 05 | Prefix increment |
| 06 | Prefix decrement |
| 07 | Postfix increment |
| 08 | Postfix decrement |

Each mode consumes `[…, base, canonicalKey, old]` and yields `[…, result]`;
when the reference has an explicit receiver, it is consumed immediately below base.
The verifier requires the inherited canonical non-loop super reference and one
ordinary Value above it. The modes obey inherited method-home, layout, throw,
private-expression and whole-stream verification.
Profiles through 46 reject these modes and keep their original lowering.

Pay the ordinary instruction debit for each instruction, and the inherited
super reference preparation, read and write charges.
At SuperFinish, apply ToNumeric once to old, use the increment or decrement
adapter with its implicit unit, and perform one strict write through the saved
reference. The write uses the already converted key and effective receiver.
Pay the inherited write dispatch before the property write and retain the result
after it succeeds. Prefix returns the new Value and postfix returns the old
converted Value. A conversion, arithmetic or write failure produces no result.

Exercise dot and bracket forms, prefix and postfix for both directions, and
both explicit and implicit receiver layouts. Verify conversion once, exact
BigInt results and receiver identity for a getter and setter, including when
the key or numeric coercion changes the method home’s prototype.
Check that a throwing conversion or arithmetic trap prevents the write and
that profiles through 46 retain their prior Number behavior.

## Leaf and adapter

Use the locked [BigInt arithmetic leaf](../nodes/bigint-arithmetic.md) as the
post-coercion work boundary.
Use its Negate request for minus and its Add, Subtract, Multiply and DivRem
binary requests for the matching operations.
For division consume only the quotient; for remainder consume only the
remainder.
Apply output checking to the selected projection.
An unused projection occupies prepaid scratch until discarded.
For a BigInt update use the same Add or Subtract request with a canonical
nonnegative one in a static one-word view.
Its word contributes to the leaf's workspace and bulk calculation.
It is a constant operand of this adapter, with no input import, guest Value
occurrence, artifact constant or distinct result charge.

Let `m` and `n` be the logical counts of nonzero-normalized base-2^32 magnitude
words, with an empty representation for zero and canonical signs.
Derive shape from checked operand metadata in constant work, including when a
Value caches or borrows its limbs.
A canonical payload's byte length and sign determine its logical word count
without scanning the magnitude.
The maximum of 131,071 magnitude bytes gives at most 32,768 words per operand.
Use checked u64 sums and products before converting any accepted allocation
length to a native index.
Expose 65,537 words to the leaf as its fixed logical scratch capacity
(`2 * 32768 + 1`, the largest DivRem layout).
Allocate or materialize at most the required prefix after payment.
Input import uses at most 65,536 additional words per invocation.
The temporary scratch and import regions are released after the selected result
becomes an ordinary Value or the operation fails.
They do not survive guest callbacks, instructions or restart.
Inherited guest operand, result and retained durable capacity rules apply separately.

Run the following sequence after the inherited expression or reference charges
and successful post-coercion BigInt dispatch.

1. Preflight the locked leaf with canonical shape, fixed capacity and the delivery's
   remaining balance.
   Charge its one-credit dispatch, including on divide or remainder by zero.
   Zero available fuel traps at dispatch before the RangeError can become visible.
   A semantic zero divisor stops here with an ordinary guest RangeError;
   inherited error-handling work still applies.
   No input import, scratch allocation, bulk cost or output cost occurs.
2. For a nonzero divisor or another operation, the leaf preflight checks workspace
   and atomically debits the published bulk work at one guest credit per leaf
   credit.
   Workspace failure maps to logical resource exhaustion, and checked bulk
   overflow or shortfall maps to a fuel trap.
   These failures retain the dispatch debit only.
3. Prepay `4 * (m + n)` credits for the two guest operand imports, or `4 * m`
   for negation or an update with its static unit operand.
   Zero imports cost zero.
   The debit covers canonical magnitude import into native u32 limbs.
   Use the same logical debit for already materialized or aliased limbs.
   If the debit cannot be paid, trap before import or scratch backing allocation.
4. Provide canonical views and the prepaid scratch prefix to the leaf.
   Calling its execution check with an isolated balance equal to its reserved
   dispatch plus bulk amount reconciles the work without a second delivery debit.
   For identical shape and usable prefix, the isolated balance reaches zero.
   No guest callback participates.
   Physical allocation failure uses the inherited host-failure path.
   A disagreement between the admitted shape, prepaid layout and leaf outcome
   is an internal failure and aborts the delivery.
5. From the selected normalized result, compute the canonical magnitude length
   with its word count and highest word.
   With `k > 0` words and `b` the bit length (1 through 32) of the top word,
   this length is `4 * (k - 1) + ceil(b / 8)`; for zero it is zero.
   Check the 131,071-byte magnitude bound before allocating, copying or publishing
   the owned result.
   The bound applies to the actual result, including a small remainder
   or cancellation of wide operands.
   Return logical resource exhaustion if it is exceeded.
   Otherwise prepay `2 + magnitude length` credits before materializing the
   signed result.
   This is the expanded profile 46 signed-result charge, paid once for arithmetic
   materialization.
   Apply separate inherited per-occurrence charges where a Value is retained,
   emitted, or staged under that ABI.
   In particular the new result pays this materialization charge even when a
   postfix update returns the old converted value.

Replay traces identify arithmetic dispatch, bulk, import, checked result failure
and result debit separately.
A zero-width charged phase spends zero credits, including on cache hits.
An atomic failed fuel debit leaves that phase's incoming balance unchanged.
Charges already incurred in a delivery remain its consumed work on failure.
Profile 47 uses the inherited tariffs for literal input, conversion callbacks,
String rendering and concatenation, Number-only dispatch, ordinary error
handling, reference writes and storage.
Unary plus or mixed-type failure reaches no leaf work.
Profile 46 unary negation remains on its predecessor schedule.

## Checks at exact boundaries

Use fixtures from the [primitive ABI](script-bigint-primitive.md) and an
independent integer oracle.

| Adapter request | Expected workspace words | Adapter phase debits |
| --- | ---: | --- |
| Negate `0n` | 0 | dispatch 1, bulk 0, import 0, result 2 |
| Add `7n` and `1n` | 2 | dispatch 1, bulk 8, import 8, result 3 |
| Increment `7n` | 2 | dispatch 1, bulk 8, import 4, result 3 |
| Multiply `0n` and `0x100000000n` | 0 | dispatch 1, bulk 0, import 8, result 2 |
| Divide `7n` by `3n`, or remainder of same | 3 | dispatch 1, bulk 262, import 8, result 3 |
| Divide or remainder by zero | 0 | dispatch 1 followed by guest RangeError |

For `7n + 1n`, give 0, 8, 16 and 19 credits at the adapter boundary to
fail dispatch, bulk, import and result respectively.
Expected consumed adapter credits are 0, 1, 9 and 17 respectively.
With 20 it succeeds.
Stage a write and a job or outbound effect before a later arithmetic trap and
check that the active delivery rolls them back and executes no guest finally.
Check a caught zero-divisor error with sufficient fuel preserves earlier guest
effects and runs finally normally.
In the same reference cases make coercion throw an arbitrary sentinel and
verify the trace contains no arithmetic phase.

Supply maximum-width BigInt inputs as independently validated native typed
fixtures.
Let M be 131,071 magnitude bytes of ff.
Adding one to M must trap at the result cap even though the result's word count
is still 32,768.
Subtracting M from M succeeds with canonical zero.
Taking the remainder of M divided by one also succeeds with canonical zero
after the full selected DivRem debit.
Verify the maximum layout with the checked scalar preflight on two 32,768-word
nonzero operands, without requiring a quadratic wide division in this witness.
Negating M succeeds and preserves its width.
Run each wide case with recorded initial fuel and one below each reachable debit.
For an already committed predecessor/candidate pair, independently exercise
fresh and warm instances, SQLite and memory transfer, and both base and
consumer-invocation tuples.
Save an input in a durable closure or suspended frame, resume cold and persist the
computed result in an inherited general Value slot.
Compare exact tagged representations, Code and checkpoint identities within
each tuple, ordered phase traces, delivery effects and rollback frontiers.
Exercise plain Number dispatch with a predecessor-equivalent workload on both tuples.
Compare the five compound Reference controls separately and account for changes
in reference lowering and reference debits under profile 47.
Attempt mismatched profile, schedule, checkpoint and manifest fields independently,
including a valid Code digest or serialized record with a foreign tuple.
Require failure before evaluation or publication.
