---
id: script-async-iteration-abi
kind: registry
target: rust
depends: [async-iteration, script-async-iteration, script-async, script-for-of, script-wire-evolution, heap-point-records, store, fuel]
affects: [ASYNCITER-VERIFY-1, ASYNCITER-RESTART-1, ASYNCITER-METER-1, ASYNCITER-COMPAT-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, METER-SCHEDULE-1, STORE-COMPATIBILITY-1]
---

# Native async iteration ABI

## Cumulative row

| Profile | Wire | Goal | Reserved | Checkpoint | Schedule | Realm |
| --- | --- | --- | --- | --- | --- | --- |
| 40, AsyncIteration40 | 2 | 1 | zero | 40 | pigiron-script-work-40 | locked-realm-bootstrap-v16 |
| 40 with consumer invocation | 2 | 1 | zero | 40+consumer-invoke-1 | pigiron-script-work-40+consumer-invoke-1 | locked-realm-bootstrap-v16 |

After wire magic the header starts `02 00 28 00 01 00 00 00 00 00 00 00`.
Retain the inherited artifact sections, source digest, Code content address,
compartment grants, delivery ingress, effect rules, bounds, and quiescence.
Require exact profile agreement for all code, activation, artifact and transfer paths,
including consumer selection. Earlier readers reject 40 and all new roles.
Keep predecessor reachable instructions, artifacts, diagnostics, heap codec variants,
grants and charges. Reopen earlier lineages under their retained tuple.
A fresh checkpoint can select the new row. Cross-profile transfer never rewrites Code,
authority or the checkpoint header.

## Instruction and proof

All offsets are unsigned, function-relative byte offsets. Immediates are little-endian.

| Hex | Instruction | Immediate | Meaning |
| --- | --- | --- | --- |
| 85 | ForAwaitAcquire | exit u32 | Pop RHS and acquire native async iterator record, opening the interval. |
| 86 | ForAwaitStep | none | Call next and start its Await; resume through the verified step result consumer. |
| 87 | ForAwaitRepeat | none | Merge V and jump to the interval step. |

Use inherited head helpers, destructuring, scopes and transfer sinks.
Within a for-await assignment head, a property target can already hold a
reference when an object pattern extracts its source property or rest object.
In the existing 32-bit count immediate of PatternGet (4c) and PatternObjectRest
(4d), bits 0–9 count retained exclusion keys. Bits 10–29 must be zero.
Bits 30–31 select no held reference (0), private receiver (1), public receiver
and raw key (2), or super base and raw key (3). The super form also carries
the effective receiver where the existing derived-super layout requires it.
Only profile 40 and its successors admit nonzero selectors, and only in a
verified for-await assignment head. Prove the same constraints in dead code.
The existing retain byte of 4c and all earlier encodings keep their meaning.

PatternGet starts with the checked source, retained exclusions, canonical
selected source key and held reference operands, in that order.
It preserves the source and exclusions, retains the selected key when
requested, then leaves the held operands and extracted value on top.
PatternObjectRest consumes the source and exclusions and leaves the held
operands followed by the copied object. Array pattern iterators already
produce their next or rest value above the reference.
Prove the held roles through suspended defaults, nested regions and the
matching setter. Check the original receiver and raw target key as guest
Values. A primitive base can still reach the eventual PutValue and throw.
Resolve the source key before evaluating the target reference, evaluate
the target before extracting the property, and convert a public target key
at PutValue. No extraction or target conversion is repeated after wake.
The bounded movement of at most three operands adds no variable fuel charge.
Reserve all three opcodes to 40 and later rows that explicitly inherit them.
They are valid only in an admitted async body role, including in dead Code.
Use the for-of interval proof: step immediately follows acquire, continue sink
and repeat are the last two instructions of the interval, and the break sink
is at the exit. All markers have one owning acquire. Protected regions and
loop intervals nest or are disjoint and keep their inherited phase constraints.
Require identical ordered lexical, iterator, pattern, builder and protected
ownership roles at joins. Explicit branches cannot target synthetic resume
points, bypass acquisition, manufacture records, or enter a sibling.
Preserve the iterator loop's operand, completion and lexical bases on its
yielded path and open and consume the saved V just as for for-of.

Use one verifier-derived suspension selector per execution mode.

- Ordinary Await uses its inherited proof at the Await opcode. A live for-await
  slot is part of the current ordered unwind path, including when a head or
  body suspends with a live inner pattern.
- Step mode identifies ForAwaitStep. Capture the acquire base and live loop
  after the next call returned normally and before the repeat/body opens a
  saved V slot. The only resume is the result consumer of that step: rejection
  or invalid result takes the pre-head throwing edge with the loop consumed,
  done exits with V, and a yielded value opens the ordinary head/body path.
- Close mode identifies a verified origin and the acquire offset being closed.
  Derive close entries while routing all verified abrupt completions through
  the combined iterator/protected path. Consume the closing loop and any
  required lexical, operand, saved V and child-owner state before capture.
  Preserve the already-trimmed parent unwind path and pending completion.
  Reject same-loop continue and any other transfer that would retain this loop.
  Inner finally or synchronous pattern close uses its own existing proof before
  entering this edge. The close resume edges carry the original kind/target or
  the selected replacement Throw through the remaining suffix. The verifier
  records both possibilities only where the original is non-Throw.
  The origin is the verified instruction whose completion first entered this
  unwind segment (including a step rejection and the instruction ending a
  finally). Continue on the same origin after a close until the transfer
  terminates or an enclosing catch/finally begins executing.

At a close site key the proof by origin and closing acquire. Keep the existing
bounded correlation between pending kind/target and path, and prove the exact
frame dimensions and roles for each admitted pending selector.
The original origin is an identity, never a guest resume PC.
Worst-case entries are sparse bounded products of reachable instructions and
their nested loop paths, with the inherited transfer-kind limits.
Index verification by decoded entry and interval, respecting the inherited
artifact and verifier budget. Reject an over-budget proof before publishing
Code or dispatching any guest program.

## Frame records

Use the existing frame header and loop point count, including at explicit
Await in the loop. A live loop slot keeps the current for-of point key and
format: acquire offset u32 BE, role byte, iterator Value length u32 BE,
iterator and next canonical Values. Tag 0 retains the prior byte layout;
for a genuine async loop it identifies the actual iterator and cached next.
Tag 1 is 40-only, and denotes the internal sync adaptor with its underlying
iterator and cached next. The site proof disallows tag 1 on synchronous loops.
No live slot can encode a completed record. Decode iterator as Object or Native
and next as any valid Value, including noncallable; never redo next lookup.
The representation is internal and does not expose a guest wrapper identity.

For Step mode use the existing async header's site offset for the ForAwaitStep
and no new point. For Close mode use the origin instruction offset with its high bit set
and require one execution point keyed by ASCII `script-async-iterator-close/`
followed by the 8-byte big-endian continuation ID.
The point is the existing pending completion format with region field equal to
the closing acquire's offset: u32 BE acquire, one-byte kind (1 Return, 2
Throw, 3 Break, 4 Continue), u32 BE target (all-ones only when targetless), a
presence byte, and exactly one canonical Value for presence 1.
All four close kinds require presence 1. Return and Throw already carry a Value.
For Break and Continue leaving this loop, UpdateEmpty supplies the current V
(initially undefined) whenever the body completion is empty. Reject presence 0
even though the inherited general-purpose pending format can represent it.
The admitted artifact size guarantees that every actual code offset has a
clear high bit. In 40 the set bit selects Close and requires the point; a
clear bit selects ordinary Await or Step by opcode and forbids the point.
Mask the bit only after selecting Close mode. Require the selected provable
mode, origin, kind/target, live stacks, slot roles and dimensions before any
dispatch. Earlier rows require the inherited in-range site offset.
The closing loop is absent from the remaining live slots. No persisted trim
depth, continuation instruction, companion authority or independent job is used.

Use both existing Resume reaction branches with the same frame and compartment.
Apply the inherited pending-reaction to runnable-job owner transition,
active Script association and FIFO discipline. On wake, verify Code/profile,
home/callee and authority, point ownership and frame contents before
consuming the selected frame and owner.
Consume the close point in that same private overlay. Resume a verified
consumer or unwind route with the supplied completion; no source replay,
next or return reread, or duplicate Promise registration occurs.
A resumed activation may next suspend under a new frame ID.
The frame and registration publish or roll back together.
Pending unresolved Promises can survive quiescence in the inherited way.

## Internal Promise handler

Use the existing Then action and intrinsic-result capability.
In profile 40 the high bit of a Then action's handler word selects a private
handler. Its low 63 bits carry the nonzero object ID directly.
A clear high bit selects an ordinary stored guest callback through the existing
Value ID domain. Preserve the codec's existing absent-handler representation.
Check that a new guest Then callback Value ID or private handler object ID fits
its selected encoding before staging its registration. Exhaustion rolls back
under the inherited resource failure contract. Other object allocations and
other Promise action fields keep their existing domains.
Earlier profiles interpret Then handler words entirely under their original codec.
Add 40-only private object tag `1e` (one-byte metadata) for a built-in
async-from-sync reaction handler. Store one execution point per live handler
at ASCII `script-async-from-sync-handler/` plus its 8-byte BE object ID.
Its header is branch role u8, home compartment u64 BE, result capability
u64 BE, owner tag u8, owner ID u64 BE and index u64 BE, followed by role
payload. Owner tag 0 records source Promise ID and retained reaction index.
Owner tag 1 requires owner ID zero and records the runnable FIFO index.
Require a valid home, nonzero valid intrinsic capability and exact match
to the Then action, branch compartment, and owning reaction or job key.
Role 0 captures one byte, the done Boolean. Role 1 captures one canonical
object-valued Value (the underlying iterator). The close branch never
calls next, so it needs no cached next pointer.
An adaptor fulfillment branch requires handler role 0. Its rejection branch
requires role 1 exactly when closeOnRejection is true and done is false,
and otherwise uses the existing absent handler. These handlers are distinct objects, and no closure aliases a
handler or exposes one as guest code or callable value. No handler reader
dereferences generic guest Values as internal handlers.
Dispatch by exact role, and reject missing, inconsistent, or unexpected
handler metadata, points and branches before executing a guest reaction.

Stage callback objects, capability, reaction registration and execution edges
with the inherited transaction. For an already settled wrapper create only
the selected handler, as needed, with a runnable owner. With a retained
reaction register both required handlers. When it becomes runnable, validate
both captures, move the selected handler to the FIFO owner, and delete any
untaken handler metadata and capture in the same stage as reaction removal
and job enqueue. On dispatch validate the FIFO owner and consume the handler
metadata and capture together with the job. Local execution roots retain
the read Values until the job settles the result capability. Root suspended
captures only through their verified owning reaction or job.
The unwrapped result construction and any synchronous close during rejection
use the normal metered native operations. Use ordinary resolution to settle
the adaptor result. Callback execution never starts a second host turn.
Use generated Promise scheduler/codec verbatim. All added records are VM-owned.

## Bounds and compatibility checks

Use inherited maximums for loop depth (256), operands (1,024), pending
completions (256), Promise reactions (1,024 per Promise), runnable jobs
(1,024), and canonical Value bytes. Retain the aggregate limit of 256 on the inherited counted control slots of
a frame. The separately keyed close point is bounded independently.
One private close point per continuation,
and zero, one or two private handlers per adaptor call. Use point reads and
bounded range reads at owned keys, never scan the heap or Promise graph
during normal lookup, execution, capture or resume.
All new points have fixed header lengths and at most one canonical Value.
A transfer validates bounded key domains, role/owner closure, references
and exact cardinality using the existing snapshot proof and finishes
validation before any destination is published. Corruption in either
direction of any private owner or use is a store failure.
Missing, duplicate semantic ownership, or orphan state fails closed.

Charge the inherited per-op dispatch, protocol lookup/call, allocation,
PromiseResolve, registration, enqueue/fanout, job dispatch, frame capture,
root, slot, load, trim and Value-size tariffs. For each new close or handler
point charge one unit before materializing it, one before reading it and
one before deleting it. Charge one for replacing a handler point during
owner move. Charge the inherited string-unit surcharge on
materializing and restoring captured Values. The tag byte and fixed
header words add no variable work. Charge both branches actually
allocated, even if a branch is later discarded. Charge validation against
the Code/slot bounds before reading variable-length tails.
Book all work to the current delivery, including delayed reaction work.
Keep ordinary, thenable and resume scheduling in one FIFO run to quiescence.
Resource and fuel failures follow the existing rollback boundary.
Regression qualification must pin exact and one-unit-short budgets for
async and sync fallback steps, closing, restore, branch discard and
ordinary inherited execution.
