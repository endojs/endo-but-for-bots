---
id: script-async
kind: registry
target: rust
depends: [promise-jobs, promise-codec]
affects: [LANG-PROFILE-1, LANG-BINDINGS-1, LANG-ASYNC-1, LANG-COMPLETION-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, REALM-DETERMINISM-1, HEAP-RECORDS-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, TURN-ORDER-1, TURN-QUIESCENCE-1, TURN-EFFECT-1, TURN-REPLAY-1, METER-SCHEDULE-1, METER-BOUNDARY-1, BROWSER-PARITY-1]
---

# Persistent async Script functions

## Contract

This extension builds on the [Script wire registry](script-wire.md), the
[Script Promise slice](script-promises.md), and the [point heap](heap-point-records.md).
Its source semantics follow ECMAScript 2025
[Async Function Definitions](https://262.ecma-international.org/16.0/#sec-async-function-definitions),
[Async Functions Abstract Operations](https://262.ecma-international.org/16.0/#sec-async-functions-abstract-operations),
[PromiseResolve](https://262.ecma-international.org/16.0/#sec-promise-resolve), and
[PerformPromiseThen](https://262.ecma-international.org/16.0/#sec-performpromisethen).

### Admission and verification

The provisional profile is `strict-async-slice-v1`.
It uses wire version 1, profile ID 3, Script goal 1, feature mask 7, checkpoint format 3,
and work schedule `pigiron-script-work-3`.
Keep the earlier profile tuples and semantics intact.
Use the Promise profile's heap and scheduling encodings with the additional records below.
Only a fresh checkpoint or explicit compatible migration can select format 3.
Every executed artifact, including code loaded through a retained closure or continuation,
must have the compatible verified tuple and matching content address.
Source-specific admission continues to bind exact source and profile to its trusted artifact.

For the basic milestone admit strict async function declarations and expressions in the
ordinary function grammar already supported, with the same supported parameter forms.
Use the ECMAScript `[Await]` grammar parameter and its early errors.
In particular, consume `async` as a function modifier only with no intervening line
terminator, and recognize `await` as an expression only where the immediately enclosing
function grammar enables it. Retain ordinary grammar behavior for the spelling in other
contexts. The entry is a Script.
The [arrow extension](script-arrows.md) defines async arrow admission and resumption.
Async methods, async generators, and module top-level await have separate admission
requirements.

Function records use bit zero of the little-endian u16 at offset 18 for Async.
All other bits are zero and entry zero has a zero word.
Earlier profiles require an all-zero word in every record.
The little-endian u32 at offset 10 is zero for an empty function name and otherwise
holds one plus the index of a nonempty UTF-16 string constant.
The Script entry and all records in earlier profiles require zero at this offset.
The compiler stores declaration names and applies NamedEvaluation for anonymous
expressions used as lexical initializers, right-hand sides of identifier assignments,
and values of supported object literal properties.
The supported simple parameter list gives the function length from the arity field.
The closure retains its existing function index and authority fields and obtains its kind
from its verified entry. Async functions are callable and nonconstructible.
Bind parameters and the receiver with ordinary strict function semantics.
On closure creation, materialize own `name` and `length` properties from the verified
entry in the existing heap property key space.
Each record contains tag `09` followed by one canonical heap Value, a String for `name`
or a nonnegative integral Number bounded by the function arity limit for `length`.
These properties are non-writable, non-enumerable, and configurable.
The profile charges the usual string surcharge for storing the name at closure creation.
The release realm must use the approved shared async-function prototype graph and inert
constructor link and preserve supported observations of names, lengths and descriptors.

Evaluate the await operand once and lower the expression to `Await`, opcode `35` hex,
with no immediate operands. Verify its placement inside an Async function even in
unreachable code. On a reachable Await require one operand, record the verifier's
state after popping that operand, then verify normal continuation at the immediately
following instruction with one value pushed.
The successor must be within the function and must exist. When supported by the function's
exception registry, also verify the abrupt transfer from that Await site with the operand
already consumed. A suspension is reachable only through execution of that Await.
Loading a saved site as an ordinary function entry is invalid.
Keep the existing bounds for artifacts, lexical depth, stack depth and statement
completion depth. Derive saved frame dimensions and resume targets from verified code.

### Named ordinary async expression successor

Admitting `async function name(...) { ... }` as an expression requires a successor
row under the [Script profile transition rules](script-wire-evolution.md).
The predecessor rows reserve the Async and Self combination for async generator entries.
The successor admits that combination on ordinary async expression entries and reuses
the existing function flags, name operand, closure records and async suspension records.

| Field | Named async function expressions |
| --- | --- |
| Script profile | 52 (`NamedAsyncFunctions52`) |
| Header after PIGIRON including NUL | `02 00 34 00 01 00 00 00 00 00 00 00` |
| Checkpoint and schedule | `52`, `pigiron-script-work-52` |
| Consumer checkpoint and schedule | `52+consumer-invoke-1`, `pigiron-script-work-52+consumer-invoke-1` |
| Realm manifest | `locked-realm-bootstrap-v22` |

Both tuples inherit profile 51's heap layout, built-ins, byte-view limits and AOT digest rules.
Provision the tuple on a fresh lineage.
Its governing format selects the same verifier for installation, cold execution and typed handoff.

Apply the inherited async grammar and strict early errors, including in unreachable source.
Recognize the modifier only for unescaped `async` with no line terminator before `function`.
Check the decoded binding identifier under `[Await]` and strict Script rules.
The expression evaluates to a nonconstructible async closure with its explicit own `name`
and inherited async callable behavior.
Reuse the [named function expression self scope](script-bindings-and-operators.md).
Its immutable initialized cell holds the exact new closure and is outside the invocation's
parameter and body scopes, so formals and local variables can shadow it.
NamedEvaluation for an enclosing initializer or property keeps the explicit name.
[ECMAScript 2025 InstantiateAsyncFunctionExpression](https://262.ecma-international.org/16.0/#sec-runtime-semantics-instantiateasyncfunctionexpression).

Lower with ordinary closure creation.
Apply the profile-specific flag check in both the artifact encoder and verifier.
The Script entry, arrows, method and class constructor entries, hoisted declarations, and
anonymous naming edges keep their existing restrictions on Self.
Require a valid nonempty decoded self name, including when no code reaches the closure.
On invocation and on restoration of a suspended named ordinary async closure, the last
captured scope must contain the initialized immutable cell for that name pointing to the
exact callee.
Check it against verified Code and require the saved frame scope prefix to match the
closure, including the self scope.
Typed handoff must enforce the same proof before accepting a pending frame.
Use the existing capture bounds and charges.
On resume, debit one additional work credit after checking the saved scope prefix and
before reading the self cell, whether the store is warm or cold.

Qualify the explicit name and descriptor, private recursive identity, parameter shadowing,
and strict self assignment rejecting the result Promise.
Publish and reopen a pending frame, then recurse through the self binding and compare with
uninterrupted execution.
Check typed handoff, a damaged self cell, and exhaustion during restoration followed by
retry without an extra settlement or output.
Exercise the exact Test262 named-expression cases for name, primary-expression parsing,
formals and binding early errors under the original harness.
Record harness outcomes separately from direct runtime witnesses and verify that prior
profiles still reject the newly admitted flag combination.

### Invocation and scheduling

An async call creates a fresh intrinsic Promise capability before starting the body's guest
work. The call exposes only its Promise. The engine owns the capability until body exit,
including while suspended. Do not invoke the guest-visible global `Promise` or expose
the result capability functions through guest arguments, properties or checkpoint APIs.
Run the body synchronously until it suspends or terminates.
At body exit, send the returned value, or `undefined` for fallthrough, through the
capability's ordinary resolve path. Send an uncaught guest throw through reject.
This preserves thenable assimilation and self-resolution on return.
Even a throw before the first Await rejects the result Promise and returns it to the caller.
Infrastructure, fuel and resource failures leave through the engine failure channel.

Execute Await in this order.

1. Use the intrinsic Promise constructor of the active function's realm, which is shared
   by the compatible compartments. For a branded operand, perform exactly one ordinary
   `Get(operand, "constructor")` with that operand as receiver. A guest throw from this
   getter is abrupt completion at the current Await site, before suspension or registration.
   If the getter result is the same intrinsic constructor, reuse the operand.
   Otherwise, and for every non-branded operand, create a fresh intrinsic capability and
   call its resolve with the operand. The ordinary resolver synchronously looks up
   `then` on objects, enqueues assimilation on a callable result, and rejects its
   Promise on a throwing `then` getter. The getter's throw in this resolution branch
   reaches the Await via a later rejection job.
2. Capture the activation after the operand has been consumed. Register directly on the
   Promise selected above with both `ReactionAction::Resume` branches naming the same
   new continuation and home compartment. This is the intrinsic `PerformPromiseThen`
   with no result capability. It performs no lookup of public `then` or `@@species`
   and creates no derived Promise. A pending Promise retains the reaction at its next
   index. An already settled Promise appends one Resume job to the FIFO.
3. Stage the suspended activation, its execution root, and the registration or enqueue
   in the current delivery overlay. Detach that activation and restore its synchronous
   caller, returning the original result Promise on the initial call. On subsequent
   suspension, hand control back to the queue drain. Guest execution cannot observe a
   partial transition. Resolver functions passed to a thenable job belong to the
   assimilating Promise under the existing fresh-pair rule. They do not gain the async
   result capability.

When a promise settles, schedule Resume in the same indexed fanout order as ordinary
reactions. Each emitted job carries the unchanged fulfillment value or rejection reason
and the active Script association from the operation that made it runnable.
When the job reaches the head of the isolate-wide FIFO and the JavaScript stack is empty,
load and validate its frame and consume it. Start the activation under the saved home
authority with the enqueue-time active Script association and the current delivery's
overlay and fuel. On fulfillment push the original settlement value and continue at the
verified successor. On rejection inject a guest throw at the original Await site.
Use the same abrupt transfer rules as for a synchronous throw at that site.
A second Await creates a new continuation identity, while function exit still settles the
original result Promise. The Resume job creates no public completion or host event.
Drain through quiescence, including jobs enqueued by resumed code.

### Frame and root records

The Rust declarations describe VM-owned state using the existing guest Value.
Identities are in the current checkpoint lineage.

```rust
use core::num::NonZeroU64;
use pigiron_promise_jobs::{CapabilityId, CompartmentId, ContinuationId, PromiseId};

enum ResumeOwner {
    PendingReaction(u64),
    RunnableJob(u64),
}
struct Suspended<V> {
    artifact: [u8; 32],
    function: u32,
    await_offset: u32,
    callee: NonZeroU64,
    home: CompartmentId,
    global: NonZeroU64,
    result: CapabilityId,
    awaited: PromiseId,
    owner: ResumeOwner,
    receiver: V,
    scopes: Vec<Option<NonZeroU64>>,
    operands: Vec<V>,
    completion: Option<V>,
    saved_completions: Vec<Option<V>>,
}
```

Allocate a nonzero `ContinuationId` using the Script Promise auxiliary allocation
counter. It is consumed at most once. A new Await gets a fresh allocation, even after
resumption at the same instruction site.

Store the following point records under the literal ASCII prefixes shown.
Keys append the eight-byte identity without a separator, and slot keys append the
slot index as a four-byte unsigned integer. Keys and fixed integer fields in record
values use big-endian. Heap Values keep their existing canonical encoding.

| Space and key | Record content |
| --- | --- |
| Root `script-async/` + continuation | Marker byte `01`. |
| Execution `script-async-frame/` + continuation | Artifact address, function index, function-relative Await byte offset, callee, home, global, result capability and awaited Promise in declaration order. Then owner byte (`00` pending reaction, `01` runnable job), owner index as u64, and scope, operand and saved completion counts as u32. Function index and Await byte offset are u32. Artifact address is 32 bytes and identities are u64. |
| Execution `script-async-value/` + continuation + index | Slot 0 is the receiver, slot 1 is the optional current statement completion, then operands in bottom-to-top order, then optional saved completions from oldest to newest. Each required value is a complete canonical heap Value. For an optional value, prefix byte `00` alone encodes empty and `01` precedes one complete heap Value. |
| Execution `script-async-scope/` + continuation + index | Optional scope identity as byte `00` alone for an empty scope or `01` followed by a nonzero u64. Order is outermost to innermost and includes captured scopes. |

Retain frame data through the execution root, including the awaited Promise, capability,
code, callee, realm, frame Values and the original lexical cells. Scope identities refer
to the same cells used by closures. Capturing a frame does not copy or reinitialize
those cells. Preserve object identity, array holes and aliases across activation and
checkpoint boundaries. A later input settles a Promise through existing guest authority.
The continuation identity and root key grant no authority to a consumer.

Each pending reaction pair has two matching branches for the continuation. On fanout,
check that both branches match and the frame owner names the reaction's Promise and
index, then stage the owner change to the allocated queue index with the enqueue and reaction deletion.
Settled registration creates the frame with the allocated queue index as owner.
At pop, check the frame owner against the popped index and the job against the saved
home and awaited Promise's settlement. Check that the awaited Promise is settled with the
job completion, including its value identity. Resolve the retention marker and frame
slots from the same overlay. The pop, root removal and record deletion belong to the
same consuming update. During execution the active frame retains its references.
Only frames owned by pending reactions can remain live at committed quiescence.
Reopening uses point access and needs no walk of frames, reactions or jobs.
The frame header is 101 bytes. Require exact lengths, declared tag values and no trailing
bytes in decoded records. The fixed header and per-slot records bound record decoding
independently of the number of retained continuations.

Verify artifact content, tuple, function entry and the reachable Await offset before
restoring the frame. Require the callee's persisted closure to match the exact
artifact, entry, home, global and captured scope prefix. Require the global identity
to be the authorized global of that home. Verify the remaining lexical layout against
the scope path at the saved site, including the function scope and ordered block scopes,
empty-scope positions and declared binding layouts.
Require the expected operand and saved completion counts, canonical encodings, and
correct reference kinds. Resolve the result capability with matching pair, home, open
gate and pending native Promise. A result Promise may also be its own awaited Promise.
Reject malformed or missing records, out-of-range counts, a wrong owner or incompatible
state through the engine/storage failure channel before executing resumed code.
Use existing heap bounds per value and verifier bounds per frame.
The suspension carries no caller stack, delivery fuel balance or host callback.

### Statement and abrupt completion

Any admitted switch or other statement construct that saves completion values across
Await must preserve those values, the lexical scopes live at the site and any retained
operands, such as a discriminant during case selection.
Resumption continues at the saved expression. It neither evaluates an already visited
case expression a second time nor re-enters or reinitializes the switch lexical scope.
Break and other transfers follow the verified target and unwinding rules for the
statement.

The basic milestone covers function exit and the statement completion stack above.
A release that admits suspension in catch or finally must extend the frame layout and
verification to preserve the protected-region state and pending Completion Records.
Each live pending completion carries its Normal, Return, Throw, Break or Continue
kind, its value or Empty, and its verified target where applicable.
The verifier binds those records and the resume site to the surrounding handler
regions, transfer destinations and required lexical and operand state.
A normally completing finally reissues the pending completion. An abrupt completion
of finally replaces it. Rejection at Await follows this same rule when it escapes the
finally, while a locally handled rejection can allow the earlier completion to survive.
A basic implementation without this handler state leaves corresponding language and
conformance obligations open. Await in a finally entered by Return remains a release
vector under LANG-ASYNC-1.

### Fuel and rollback

Work schedule 3 inherits the Promise schedule, including existing charges for
instructions, intrinsic capabilities, constructor and then lookups, registration,
fanout, enqueue, pop and retaining heap Values.
Charge Await as an ordinary instruction. Use the constructor lookup debit and prototype
edge debits when Await does its branded-operand check.
A hidden capability uses the existing allocation debits even when its functions never
become guest-visible.

Charge one credit for capture before allocating the continuation and preparing its
header and root. Charge one credit before transferring the frame owner during fanout,
after the usual fanout debit and before loading that frame header.
Charge one credit for dispatch after the pop debit and before loading the selected
frame header. For capture and restore, charge one per scope slot before processing
it and one per value or completion slot, including Empty, with the Promise schedule's
string surcharge for present string Values. Visit receiver, scopes, operands,
current completion and saved completions in that order.
Account for all such events on warm and cold paths. During restore, charge one per
binding checked in the declared scope layout before its point read.
Use the existing frame bounds, pending reaction limit, runnable queue limit and auxiliary
identity exhaustion rule.
The existing limits and meter govern continuation growth.
After a phase's fixed debit check its associated quota before processing its variable
work. A resumed job spends the budget of the current delivery, including when the
original activation suspended under a different budget.

Fuel or resource failure discards the whole failed delivery, including tentative
frame allocations, owner changes and removals, Promise settlements, queue advances,
syscalls and input frontier effects.
An unpublished earlier quiescent delivery remains staged under the turn contract.
A resumed job can be retried through the same consumer input from the pre-delivery
state, with its continuation intact. Store delays resume the same engine operation
with the same overlay, budget and queue position on native and browser adapters.

## Conformance vectors

`out(n)` denotes the strict guest helper from the Promise slice. Trace numbers are
ordered payload bytes observed after publication.

| Requirements | Fixture | Observable result |
| --- | --- | --- |
| LANG-ASYNC-1, TURN-ORDER-1 | Call an async function that emits 1, awaits 0, emits 3 and returns 4. Caller emits 2 and attaches an output reaction. Repeat with immediate throw before first await and with a second await of a fulfilled Promise. | First trace 1, 2, 3, 4. An immediate throw becomes a rejection with the same reason and caller execution continues. A second await appends another job and lets jobs already in the FIFO run before that resumption. |
| LANG-ASYNC-1 | Await a branded Promise with a constructor getter emitting 1 and returning intrinsic Promise and an own then getter emitting 99. Caller emits 2 and the body emits 3 after resume. Repeat with the constructor getter throwing the exact value 4 and a rejection observer. | First trace 1, 2, 3, with no then lookup. In the second run the constructor throw rejects the async result synchronously, then the observer runs by job and sees 4. |
| LANG-ASYNC-1 | After a pending await, return the original async result Promise through a retained lexical binding. Separately return a thenable that resolves with 7. | The self-return rejects the original result with TypeError. The thenable return fulfills it with 7 through assimilation. The async function exposes its result Promise, while the thenable receives only the independent assimilation pair. |
| LANG-ASYNC-1, TURN-ORDER-1 | Await an unbranded thenable with a getter emitting 1 and returning a method that emits 3, calls resolve(4), then calls reject(99). Caller emits 2. Queue a sibling Promise reaction that emits 5 before the caller returns. | Trace 1, 2, 3, 5, 4 when the async body emits its awaited value. The method sees the original receiver and a fresh resolving pair. The second claim has no effect. |
| LANG-ASYNC-1 | Await a branded Promise with a constructor getter returning a different constructor identity and an own then getter throwing a retained object. Use an admitted handler fixture around Await and emit on handler entry. | Constructor lookup precedes then lookup. Handler entry is deferred to rejection resumption. The caught object is the original reference. No species lookup occurs for the internal Resume registration. |
| AOT-RESTART-1, HEAP-EXECUTION-1, BROWSER-PARITY-1 | Retain a resolver for a pending input. Suspend with a live receiver, captured mutable cell and a partial expression with its left operand on the stack. Keep two overlapping byte views through the suspension. Publish, reopen offline and resolve the input. Compare with uninterrupted native execution and transfer a compatible pending checkpoint between native and browser. Delay a cold read during Resume. | All runs preserve receiver, original lexical cell, operand and view identities and alias effects, and settle the same result Promise. Ordered output, subsequent settlements and fuel match. Reopen and Resume compile zero sources. |
| LANG-COMPLETION-1, HEAP-EXECUTION-1 | In an admitted switch case test, suspend after a prior case expression emitted once. Reopen, supply a match and execute the clause and break. Also suspend in a selected statement list with a live block binding. | Prior case side effects occur once, only the selected clause and its fallthrough execute, and break keeps the specified completion. The block binding has its original cell and initialization state. |
| LANG-ASYNC-1, LANG-COMPLETION-1 | Enter finally from a return, await a pending input, stage and reopen. In separate runs fulfill and reject that input. Include an admitted nested handler that catches the rejection inside finally. | Finally completes once. Fulfillment preserves the earlier return. Escaping rejection replaces it. Local handling followed by normal exit of finally preserves the earlier return. |
| AOT-VERIFY-1, AOT-RESTART-1 | Mutate an artifact with the flag on entry zero, an unknown flag, Await in an ordinary function or Await under an older profile. Independently damage the saved Await offset, operand count, home, owner index or result capability in a pending checkpoint. | Each malformed artifact fails verification before execution. Each corrupt frame fails through the engine/storage channel when used, before resumed guest work. |
| TURN-QUIESCENCE-1, TURN-EFFECT-1, METER-BOUNDARY-1 | Publish a pending frame, then settle and resume in a later input. Set a budget one credit below an observed debit point in frame restoration and again one below a debit after the resumed body has staged an output. Retry with the full control budget. | Each failed delivery preserves the earlier pending frame, original cursor, input frontier and settlement authority and releases no output. Retry completes the original frame once and publishes exactly the control syscall series. |
