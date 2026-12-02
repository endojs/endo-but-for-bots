---
id: script-for-of
kind: registry
target: rust
depends: [script-iterators, script-iterator-profile, script-bindings-and-operators, script-exceptions, script-async]
affects: [LANG-PROFILE-1, LANG-BINDINGS-1, LANG-COMPLETION-1, LANG-ASYNC-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, METER-SCHEDULE-1, METER-BOUNDARY-1, TURN-QUIESCENCE-1, BROWSER-PARITY-1]
---

# Strict synchronous for-of in profile 6

Use ECMAScript 2025 [for-in and for-of statements][loop],
[labelled statements][labels] and [operations on iterator objects][iterator].
This registry specifies the next syntax, wire and continuation increment for the
[iterator development profile](script-iterator-profile.md).
Public conformance claims require the implementation and checks below.

## Source and lowering

Admit an identifier with `let`, `const` or `var`, or a strict simple assignment target
(identifier or admitted dot or computed member expression).
Parse exactly one binding without an initializer in a declaration head.
Use AssignmentExpression for the RHS, with `In` enabled and the enclosing grammar's
`Yield` and `Await` parameters.
Disambiguate the contextual `of` token by parsing the head in its grammar position.
Enforce the synchronous assignment-head lookahead restrictions for `let` and `async of`.
Use the strict target and binding identifier rules, including `eval` and `arguments`.
An unparenthesized comma RHS, initialized or multiple declarators, and a lexical head whose
bound name occurs in the body's VarDeclaredNames are early errors even in unreachable code.
Collect an admitted var head for the enclosing Script or function's existing declaration
instantiation and conflict checks, including unreachable heads and empty iterations.
A var yield assigns through ordinary identifier resolution at the iteration site.
The head introduces no per-iteration scope for var or assignment.
Destructuring heads, `for-in`, `for await...of` and other unsupported grammar remain deferred.

Evaluate the RHS once.
For a lexical head, enter a temporary scope with one mutable uninitialized cell.
Evaluate under that scope, restore the outer environment, then GetValue and acquire the
iterator, following [ForIn/OfHeadEvaluation][head].
Lower a top-level identifier reference using `ForOfHeadName` to retain its resolved
binding through scope exit, including through parentheses.
For a top-level member reference, evaluate its base and key expressions in the temporary
scope, leave the scope with the base and key still on the operand stack, then use the
ordinary Get to finish GetValue.
For an RHS that already produces a value, leave the scope with that value.
A lexical reference retains its original cell, and a closure made in the RHS captures the
original temporary scope.
An abrupt RHS evaluation or GetValue uses ordinary unwinding before any acquired loop
record exists.
No guest Value or persistent operand represents a Reference Record in this lowering.

Acquire through the existing synchronous protocol and initialize the loop accumulator V
to present undefined.
Each successful step supplies one yielded operand and opens a statement completion slot
with Empty, saving V separately.
For let or const, enter a fresh lexical scope with one mutable or immutable cell respectively,
initialize it with the yielded operand, and discard the initializer result.
Closures keep the cell made for their iteration.
For an identifier assignment or var head, Store the yielded operand and discard the result.
For a member assignment, evaluate the base and key anew after each yielded value, then
perform strict PutValue with that receiver and key using `ForOfSetMember`.
Head work contributes no statement completion.
Treat failures evaluating the target and failures assigning the value alike.

On normal body completion, leave the iteration scope if present and repeat.
A continue to this loop uses its Continue sink to reach the same repeat path.
At repeat, replace V with a present body completion, or retain V if the completion is Empty.
At exhaustion, finish the loop with V.
For a leaving body completion, apply UpdateEmpty with V before closing, after the
body's own statement-list and protected-region rules have been applied.
A break aimed at this loop's Break sink consumes its targeted completion there and
finishes the loop normally with the resulting value.

Resolve labels and transfers statically per function.
Track each enclosing label and its Break sink, and the Continue sink of its iteration
statement if the label directly labels an iteration or belongs to a chain of labels on one.
Resolve multiple labels on one iteration to the same Continue sink.
For labels on admitted non-iteration statements, use a Break sink at the labelled
statement's exit and the labelled evaluation completion rules.
An unlabeled transfer still resolves to its nearest eligible construct.
Reject duplicate enclosing label names, unresolved label targets, and continue to a
non-iteration label, including in unreachable code.
No label string is required at runtime.
Apply the strict early errors for labelled items, including the restriction on labelled
function declarations.

## Wire and structural verification

The profile 6 artifact tuple, function records and section framing are unchanged.
Append the following opcodes to the existing instruction table for profile 6 only.
Multibyte immediates are little-endian and offsets are function-relative byte offsets.

| Hex | Instruction | Immediate | Contract |
| --- | --- | --- | --- |
| 41 | ForOfAcquire | Exit offset u32 | Consume the RHS Value, acquire the iterator, set V, and fall through to ForOfStep with the record live. |
| 42 | ForOfStep | None | Step the innermost loop's record. Yield pushes one operand, saves V in a new slot, and clears current completion. Done removes the record and dispatches ordinarily to the loop's exit with V. |
| 43 | ForOfRepeat | None | Restore V from the top saved slot if the current completion is Empty, pop that slot, and dispatch to ForOfStep. |
| 44 | ForOfHeadName | Name constant index u32 | Resolve the name in the current environment, leave the temporary scope, read the selected reference and push the result. |
| 45 | ForOfSetMember | None | Consume the stack suffix yielded Value, receiver, key, in that order from bottom to top, and perform strict member PutValue. Push no result. |

ForOfHeadName takes an ordinary strict IdentifierReference operand in the current function's
grammar and contributes one constant use.
Require the innermost opener to be EnterScope with one mutable binding and permit the
name operand to resolve to that cell, an outer binding, a global property, or an
unresolvable reference.
Resolve the reference before leaving that scope and use the resolved base for GetValue.
The trusted lowering leaves the temporary head binding uninitialized.
Account for a failing GetValue after the scope exit and before producing its result.
The loop head's member store uses existing member assignment conversion and receiver rules,
with the input group fully consumed before a guest-Throw edge.
Treat these two helpers as compiler-generated scope and store operations.
Their stack and throw rules apply independently of syntactic reconstruction.

A loop's live interval starts at the instruction immediately after its acquire and
ends just before its exit.
The immediately following instruction is its unique step.
The last two instructions inside the interval are its Continue ReceiveTransfer and repeat,
in that order, and the exit instruction is its Break ReceiveTransfer.
The step, repeat, both sinks and acquire share the same protected phase path.
The exit offset must be forward, in the same function, with space for these distinct sites.
Emit both sink descriptors, including for a loop whose source contains no transfers.
The Continue sink takes the yielded path's saved depth with current completion as the
accumulator, and the Break sink takes the acquire's post-pop base depth with current
completion as the accumulator.
Both sinks retain the outer lexical path and operand prefix from acquire.
Break opcodes may target the loop exit from its yielded path only, and Continue opcodes
may target the repeat sink from its yielded path only.
Pin each step and repeat to its interval and reject unmatched markers, duplicate sinks,
and crossing intervals, including in unreachable code.
Intervals and protected phases must be disjoint or nested, and a child interval including
its acquire and exit must fit in one enclosing phase or loop body.
A protected child covers its phases entirely inside the enclosing loop's yielded path.
The interval identity is the acquire instruction's byte offset.
No separate artifact table or new required feature bit is used.

The verifier derives the active loop and protected phase path at every instruction and
checks the existing prefix rule for explicit transfer targets across this combined path.
The only ordinary entries to a loop are acquisition fallthrough and the repeat dispatch
to its own step.
Step exhaustion is the loop's only ordinary exit.
Only that exhaustion and a verified Break can arrive at the Break sink.
Continue to the same loop targets the Continue sink immediately before repeat, with scope
and operand prefixes matching the acquire base.
Enforce the existing rules for entry to try, catch and finally and for phase end.
Reject branches bypassing step, repeat or acquisition, including branches into a live loop
from a sibling or from outside its interval.
An ordinary RHS join at acquire itself is valid with the verified pre-acquire layout.
Reject any ReturnScript with a live loop.
Structural restrictions also apply to unreachable code.

For reachable flow, record exact lexical openers, operand and saved completion depths and
the ordered combined unwind path, with each entry's trim base.
Acquire has a throwing edge after RHS consumption with the parent path.
ForOfStep has yielded, exhausted and guest-Throw edges.
The reachable pre-step and pre-repeat states must match the acquire base,
with one additional saved V slot at repeat and no live yielded operand.
On the guest-Throw edge, consume the loop record before routing, with no yielded operand or
saved V slot.
On the yielded path, reserve the fixed saved slot for V until the repeat or unwind consumes
it. Ordinary operations and in-loop transfer destinations cannot consume or overwrite
that slot. They must preserve the loop's lexical and operand base prefixes.
Verify all routes with their trimmed state, including a second edge with Throw when
closing for non-Throw can change the completion.
Bound the pending kind-and-target vectors using the existing protected-state relation,
with ordered loop identities and bases required to agree at joins.
Catch, finally and Await verification use the same combined path and derived layouts.
No persisted input supplies a target or trim depth.

## VM routing

Treat the live iterator as private execution state of the activation.
Keep one record per acquisition even when multiple acquisitions return the same object.
Retain the iterator object, captured next and done bit, using the shared protocol's
normal guest property and call semantics.
On exhaustion or guest step failure mark done and remove the record before continuing
or routing the throw.
No close runs for a failed acquisition, next call, nonobject next result, done getter,
or value getter, including when a next value is noncallable.
A callback may run guest code but the synchronous protocol creates no Await site in
the calling frame.

Walk the combined unwind path innermost first.
Use the existing completion unwinding at each protected phase, including local catch
dispatch, pending finally completion and replacement by an abrupt finally.
A transfer to a destination still within a live loop retains that loop record.
For other guest-abrupt transfers crossing a loop boundary, first restore the acquire
base scopes and operands and trim the iteration's completion slots.
For Break and Continue apply the exited body statement lists' UpdateEmpty before
falling back to the loop accumulator V.
Take and remove the record before invoking IteratorClose, with the original receiver and
a fresh lookup of return.
Route its resulting Completion in the parent path.
A replaced Break, Continue or Return can become a Throw and enter an enclosing catch.
An incoming Throw retains precedence over guest errors in close, as defined by the shared
protocol.
Any enclosing finally sees the result of closing, while a finally inside the loop
can change the completion before deciding whether the loop closes.
A locally handled throw or a same-loop continue never closes that loop.
If an inner close changes a transfer to Throw, evaluate every remaining outer entry
using that Throw, including enclosing loop closes and handlers.
Read no properties of the close result after its object check.
Use the engine failure channel for quota, fuel, infrastructure and corruption failures.
They trigger no further guest unwinding or closing.

## Continuations and limits

A reachable Await site records the live-loop path with its exact acquire offsets
and the existing verifier-derived slot layouts and pending Completion relation.
Await can occur with a live iteration scope, partial head or body operands, and
pending finally completions.
An Await in an inner loop's RHS retains any enclosing live records while the new
record is still unacquired.
Capture after popping the operand, preserving the iterator object and next Value
with original identities and preserving the open done bit.
Restore the original scopes and resume at the verified successor or inject Throw
at the saved Await. Earlier head and body work, including acquisition, step and
lexical initialization, is performed once.
An iterator return callback can start its own async activation through existing
call semantics. A returned Promise is checked as an object and the close does not await it.

Profiles 3 through 5 retain their established frame encodings.
In format 6 retain the existing 105-byte protected async header when the verified
Await has zero live loops.
For a frame with live loops, append a nonzero u32 big-endian loop count to that
header, giving exactly 109 bytes.
The extension is canonical only with a count from 1 through 256.
The async root, reaction and queue ownership, and older slot key encodings are unchanged.

Save one bounded Execution point per live loop, outermost first.
The key is ASCII `script-async-for-of/`, then the big-endian u64 continuation identity
and big-endian u32 slot index.
The value is the acquire offset u32 big-endian, the done byte `00`, the iterator
Value's byte length u32 big-endian, that many bytes of a canonical profile 6 object
Value, then one complete canonical profile 6 next Value.
Only an open record can reach Await, so every other done byte is malformed.
Each encoded Value uses the existing continuation Value bound.
Use a point-read bound of nine bytes plus twice that Value bound. Reject invalid lengths,
extra bytes, nonobject iterator Values, and invalid or missing reference identities.
Use the existing heap and manifest reference kinds, including canonical native objects.
A captured next Value is unrestricted in kind at acquisition and is never resolved
again on restore. Validate its encoding and references through the usual Value rules.

Before variable slot reads validate the header dimensions and derive their exact counts
from the verified site. Check each record's ordered acquire offset and done byte
against that site before resumed guest work.
Retain both Values through the existing execution root, together with the existing
operand, scope and pending values, including the saved V slots.
Create and remove loop points in the same overlay update as the parent frame and
its root and owner transition. Fanout validates and transfers ownership using the header
as before. Pop removes the exact validated loop points with the rest of the consumed
frame and keeps their values rooted by the active frame.
Resuspension allocates a fresh continuation ID and snapshots the new verified state.
At quiescence, live loop points belong only to pending-reaction frames.
Old profile 6 artifacts without these opcodes and their 105-byte frame headers remain
valid without recompilation; earlier profiles reject the new opcodes and header.
This extension adds no implicit checkpoint migration.

Keep the source nesting limit of 64, artifact limits of 1 MiB, 65,536 instructions
and 8,192 constants, and the existing decoded operand and lexical limits.
Cap combined synchronous loop and protected phase nesting at 256.
Count nested phases by their live path, with one entry for the active phase of each try.
Bound loop count by instruction count and bound operand and saved completion slots
to 1,024 each, including each reserved V slot.
Retain the existing 1,048,576 distinct reachable abstract states per artifact limit.
Check the relevant caps before expanding abstract states or allocating/reading a variable
frame payload. Persistent record corruption and verification bounds failure prevent
dependent execution through their existing failure channels.

## Schedule 6 debits

Use the standard instruction debit for every new opcode and the published shared
acquire, step and close protocol phases, including a close with absent return.
The Acquire instruction debit covers initializing V and installing the acquired
record. The Step debit covers moving V into its saved slot on yield or removing
the record on exhaustion or guest step failure. The Repeat instruction debit covers
consuming the saved V slot and dispatching.
Use the existing scope/cell and ordinary property, binding and call charges for
the temporary scope, per-iteration bindings, and strict head evaluation and assignment.
HeadName and SetMember pay the inherited GetValue and PutValue charges for the
corresponding ordinary operations.
Apply the existing abrupt dispatch debit to examining each loop entry, including one
that retains the record on a local transfer.
On an unwind, pay the inherited one-credit-per-discarded-slot debits before processing each
scope, operand or completion slot in that order, topmost first, including the saved V slot
when discarded. Taking the record is covered by the dispatch debit.
Invoke the protocol close debit after trim and before the return lookup.
Resume storage waits within the same debited operation.

After the existing pending frame slots, process loop slots outermost first on capture and
restore, charging one credit before each point's work, then one credit per Value plus the
inherited UTF-16 string surcharge, iterator before next.
The per-slot debit covers the fixed record fields and point bookkeeping, including
eventual deletion during consumption.
Check the frame count after the inherited fixed capture or dispatch debit and before
variable loop slot work. Charge in logical order on all backends and cache states.
A failed debit rolls back the delivery overlay, including cursor, continuation state
and staged output. Retry from the original committed frontier.

## Acceptance gates

| Probe | Required observation |
| --- | --- |
| Save closures from two iterations of let, const and var, then call them. Exercise mutable let and reassignment of const. | The lexical closures capture two distinct cells, var closures capture one existing cell, let is mutable and const assignment throws. |
| Use an empty iterable for a var head. In separate scripts, use a lexical RHS identifier shadowing an outer value, and return an array holding a closure over the temporary head cell. | Var instantiates even without yields. The shadowed RHS throws before acquisition. A closure made on the RHS retains the uninitialized temporary cell even when called in an iteration. |
| Evaluate acquisition and yielded-target callbacks in an observable custom iterator, replace next after acquisition, and make a computed key, setter, value getter, nonobject result, or next call fail in separate runs. | Acquisition and next lookup occur once. Base and key evaluation follow the yield, and failed target evaluation or setter closes. The three protocol step failures never close. |
| Nest two for-of loops with two labels on the outer loop. Continue to an outer label from inside an inner try/finally. Repeat with finally changing the transfer to a local continue, and with an inner return getter throwing during the cross-loop transfer. | The inner finally runs first, the inner iterator closes before stepping the outer iterator, and the outer iterator remains open for the original continue. A replacement local continue leaves the inner record open. A close failure replaces the transfer and routes Throw through the remaining outer entries. |
| Break or return through close that throws, then throw through the same close. Enclose one loop in finally and put a nested catch or finally inside another loop. | Close error replaces Break and Return, and preserves the incoming Throw. Handler and close ordering follows the combined lexical nesting path. |
| Inspect internal Script completion after an empty loop, after a body value followed by an Empty continue or break, and after a labelled transfer through nested loops. | Exhaustion starts with present undefined. UpdateEmpty uses the appropriate loop V and preserves any present body value. |
| Suspend in a body finally pending Break or Continue through nested live loops, with a retained closure and a retained pending Promise resolver. Publish, reopen and separately fulfill and reject, including a locally handled rejection. Replace the guest next property between suspension and resumption. | Original scopes and identities survive. Fulfillment resumes the saved path and invokes captured next if needed. Escaping rejection routes Throw at Await and closes only the loops it leaves. Local handling can preserve the prior pending transfer. No head or getter replays. |
| Corrupt an interval, branch, destination layout, loop count, slot offset, done byte, object reference, or Value bounds. Include unreachable bytecode, old artifacts and 105-byte profile 6 frames, and illegal simple heads and labels. | Verification or frame dispatch fails before dependent guest work. Old legal artifacts and frames still execute, and deferred or invalid source fails admission. |
| Compare native Memory and SQLite runs with a compatible Wasm browser logical transfer at a pending frame, then delay a point read and fail fuel separately during loop restore and close. | Reopen verifies without recompiling. Durable identity, outputs, logical work and settlement match the continuous control. Storage delay repeats no work. Fuel failure publishes no changes, and retry uses the original pending frame once. |

[loop]: https://262.ecma-international.org/16.0/#sec-for-in-and-for-of-statements
[head]: https://262.ecma-international.org/16.0/#sec-runtime-semantics-forin-div-ofheadevaluation
[labels]: https://262.ecma-international.org/16.0/#sec-labelled-statements
[iterator]: https://262.ecma-international.org/16.0/#sec-operations-on-iterator-objects
