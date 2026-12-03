---
id: script-async-generators-abi
kind: registry
target: rust
depends: [async-generators, script-async-generators, script-async-iteration-abi, script-generators, script-wire-evolution, heap-point-records, store, fuel]
affects: [ASYNCGEN-VERIFY-1, ASYNCGEN-RESTART-1, ASYNCGEN-METER-1, ASYNCGEN-COMPAT-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, STORE-COMPATIBILITY-1, METER-SCHEDULE-1]
---

# Native async generator ABI

## Cumulative row and verified Code

Select profile 41 (AsyncGenerators41), wire 2, goal Script 1, reserved zero,
checkpoint 41, work schedule `pigiron-script-work-41`, and
`locked-realm-bootstrap-v17`. Header bytes following wire magic are
`02 00 29 00 01 00 00 00 00 00 00 00`. Inherit the host's optional
invocation extension through exact profile-specific selection and the existing
extension qualifier. Preserve all tuple checks at admission, wake, grant,
dispatch and transfer. Earlier readers reject 41. A later reader replays earlier
tuples through the original readers and schedules. Select new tuples for fresh
lineages. Mixed profiles cannot share executable points, migrate by retagging,
or transfer incompatible reference or capability authorities.

Use the existing little-endian u16 flags word. The previously forbidden pair
ASYNC (0x0001) and GENERATOR (0x0400) denotes the new kind only in row 41.
With no additional flags the bytes are 01 04, or 03 04 for a named expression,
41 04 for an ordinary object method, and 41 24 for a class member method.
Preserve predecessor checks on formals, new.target, self and method creation
edges. Reject arrows, accessors, inherited home, constructors and derived
receiver flags on this kind. Methods cannot carry self. Only class methods
carry CLASS_MEMBER and must match a verified class creation edge.
Prior profiles disallow it. Its prologue obeys the synchronous generator start
partition and may only fail by throwing or reach its unique start marker.
Permit Await, for-await, and async-generator instructions strictly in the body,
where inherited scope, operand and completion proofs still apply.

The append-only opcodes have no immediates. Offsets remain function-relative.

| Hex | Role | Effect |
| --- | --- | --- |
| 88 | AsyncGeneratorStart | End verified instantiation, return the suspended branded object. |
| 89 | AsyncGeneratorYield | Pop one operand and start Await before yield. Normal resumption pushes one value. |
| 8a | AsyncGeneratorDelegate | Pop one operand, acquire delegate, dispatch initial next. Normal completion pushes one value. |
| 8b | AsyncGeneratorReturn | Pop explicit return expression value and Await before emitting Return. |

Bare return and body fallthrough use the inherited value-free completion route.
Prove role, dead placement, reachable start, and the start/body partition just as
for synchronous generators. The verifier indexes private consumers by instruction
site and phase. Explicit branches never target auxiliary resume consumers.
Use precise post-pop operand roles, lexical layout, pending completions and
ordered iterator/protected owners. Correlate all approved modes and guest
completion paths to the same verified state. A successful Normal expression
edge contributes one ordinary Value. Abrupt edges route through inherited
unwind from the post-pop state, preserving nested frozen live slots.

| Private mode | Verified origin | Allowed transition |
| --- | --- | --- |
| Entry | Start | First next enters body successor. Start return or throw discard. |
| PlainValue | Yield | Await fulfillment completes a yield, rejection throws. |
| PlainRequest | Yield | Normal consumes request value, Throw unwinds, Return starts request-value Await. |
| PlainReturn | Yield | Await gives Return on fulfillment or Throw on rejection. |
| DelegatedNext / DelegatedThrow / DelegatedReturn | Delegate | Await selected call result, then follow its branch-specific object/done/value proof. |
| DelegatedRequest | Delegate | Enter corresponding branch after handling any Return unwrap. |
| DelegatedUnwrap | Delegate | Await of resuming Return produces Return to delegate or Throw to delegate. |
| DelegatedAbsentReturn | Delegate | Await already-unwrapped input; route Return or Throw with delegate consumed. |
| DelegatedMissingThrowClose | Delegate | Await actual return call, validate object, throw TypeError or winning close error with delegate consumed. |
| BodyReturn | AsyncGeneratorReturn | Await before forming Return, or route Throw. |
| BodyAwait / LoopStep / LoopClose | Inherited sites | Inherited exact proofs with this generator's active request as owner. |

The private frame mode is one u8. In order, 00 Entry, 01 PlainValue,
02 PlainRequest, 03 PlainReturn, 04 DelegatedNext, 05 DelegatedThrow,
06 DelegatedReturn, 07 DelegatedRequest, 08 DelegatedUnwrap,
09 DelegatedAbsentReturn, 0a DelegatedMissingThrowClose, 0b BodyReturn,
0c BodyAwait, 0d LoopStep and 0e LoopClose. Reject all other bytes.
These mode numbers occupy a private frame field, independent of inherited
Promise branch, continuation slot and loop-close selector fields.

The three delegated method-result modes and DelegatedRequest/Unwrap retain
exactly one live delegate record with the acquired receiver, cached raw next,
and genuine/adaptor discriminant. Consumed modes retain no delegate. Validate
the correct object/Value domains without rereading methods or replaying acquisition.
LoopClose still has its proven origin, closing acquire and remaining unwind path.
Work indexed by decoded sites and bounded live paths inherits the verifier budget.

## Storage and ownership

Give source instances a new ordinary-object metadata tag (hex `1f`).
Function and method records retain inherited tags and carry the verified callable
kind through their Code reference, with the inherited method home point.
Do not decode ordinary or synchronous-generator metadata as an async generator.
Use bounded exact-key points in disjoint namespaces. Numeric keys and point
fields are unsigned big-endian. Use inherited canonical Value encodings and
exact length, role and end-of-point checks.

| Point | Key suffix | Contents |
| --- | --- | --- |
| `script-async-generator/` | generator ID u64 | State byte, home u64, activation ID u64, head u64, tail u64, drain token u64 |
| `script-async-generator-request/` | generator ID u64, ordinal u64 | Kind byte, intrinsic capability identity u64, exact canonical Value |
| `script-async-generator-frame/` | activation ID u64 | Generator ID u64, head ordinal u64, private mode byte, inherited verified frame data and its mode-specific points |
| `script-async-generator-drain/` | drain token u64 | Generator ID u64, head ordinal u64, home u64, and existing pending-reaction or runnable-job owner identity |

Generator, capability, activation and drain identities are nonzero when present.
A missing activation or drain is encoded as u64 zero. Compartment zero denotes
the inherited root compartment. Reaction and job indices can also be zero.
The initial header has head = tail = 1. Completed preserves the next ordinal.
The reverse request point uses prefix `script-async-generator-capability/`,
keyed by capability ID u64, with exactly generator ID and ordinal (both u64).
Create and delete both request ownership edges atomically. State byte uses SuspendedStart=0, SuspendedYield=1, Executing=2,
DrainingQueue=3 and Completed=4. Request kind uses Normal=0, Return=1 and Throw=2.
Head/tail delimit the contiguous half-open FIFO; never reuse an ordinal for a
generator. Queue length is at most 1,024. Check u64 exhaustion before increment.
Validate the head slot on any transition that inspects or consumes it. The
capability is fresh and exclusively owned by one request, regardless of guest
aliases to its Promise. The capability's resolver authority is internal.
Every consumed request deletes its point before its capability is settled.
An executing local transition can temporarily have an empty FIFO during
resolution. It may receive reentrant appends and must decide its next state
from the current header afterward. Persisted states require a nonempty FIFO
exactly for Executing and DrainingQueue. There are no durable intermediate
resolutions. Bind each queued capability to its generator and ordinal by a
reciprocal exact-key owner edge so touched-record verification rejects swapping
or aliasing a tail capability without scanning other requests.

The frame payload after its 17-byte prefix is the exact 104-byte profile-40
synchronous GeneratorHeader, including its final class count. The offset is
always the unflagged origin; 0e selects Close. Use verifier-derived operand
and saved-completion counts. Indexed tables follow predecessor generator suffix,
payload, order and bounds with prefix `script-async-generator-` and activation
ID in place of the synchronous generator ID.
A binding-reference slot may use base tag 03, with no further payload, to
select a Script lexical cell in the activation's home compartment.
The stored resolved operation must be assignment and the verified name must
select an existing Script lexical cell after checking the captured scopes.
Earlier frame kinds retain their original binding-reference variants.
The optional `delegate/` point
contains the profile-40 for-of payload with the delegate opcode offset as
the acquire offset and 0 genuine / 1 adapted. The optional `close/` point
has the profile-40 close payload. Both are keyed by activation ID.
Preserve all inherited role-specific private environment, class and literal
edges, qualification and constraints under the new activation owner.

Allocate each suspension's activation ID from the shared Promise continuation
identity frontier, including Entry and request waits. Never reuse an ID after
taking its frame. Resume(activation ID) must find exactly one eligible ordinary
or async-generator frame. This keeps the generated Resume action unchanged.
Only an Executing frame has an `await-owner/` point under the same prefix
and activation ID: awaited Promise u64, owner tag u8 (0 reaction or 1 job),
owner index u64. Retain awaited Promise identity even after transfer and validate
the selected branch and job authority before consuming it. The active request
capability comes from the matched head. Do not synthesize an ordinary async
function result capability. A reachable generator and a live reaction can
legitimately retain the same activation; unique ownership here concerns the
single authorized resumer. Treat the resulting cycles as graph edges in the
inherited reachability walk. They are never independent roots.

At a committed boundary the state imposes these exclusive owner shapes.

- SuspendedStart/Yield has exactly one valid activation ID, with a matching
  entry or request-wait frame, no request or drain owner. A frame with no
  active head uses a reserved zero ordinal. Start request ordinals at one.
  SuspendedYield uses precisely PlainRequest or DelegatedRequest.
- Executing has a valid activation ID and suspended Await frame referring to
  the exact current head. An inherited Promise reaction or job owns the
  continuation, including inside a for-await step or close. A running frame is
  local only and retains these roots until replacement or completion. The head
  may be any kind because a resumed body can catch, await or yield before exit.
- DrainingQueue has no body activation. At a committed boundary the head is
  Return and a nonzero drain token owns one AwaitReturn registration. Active
  drain stepping is local until a new registration or completion.
- Completed has no frame, request or drain owner. Keep the branded object and
  ordinary properties. No stored activation data grants body entry.

A continuation cannot attach to two generators or to a head other than the
matched ordinal. Check both directions of every owner relation reached on the
transition, including Code hash, tuple, body kind, compartment, site/mode,
selected branch, active Script, depths and ordered role layout. No guest
execution, fresh capability publication or verified-state mutation can follow
a malformed owner. Validate the touched records before dispatch. Check graph
uniqueness and contiguity in an independent complete checkpoint audit.
Keep live activation roots through the generator or owning reaction/job and
root request Values and Promise capability references through their exact
queue-owner edges. Stale frames and dequeued points lose their durable roots.
Never scan unrelated objects or the whole queue on an ordinary head/tail operation.

## Callback and transaction rules

Ordinary body Await uses inherited Resume branches, with both branches binding
the same generator frame and head. AwaitReturn uses the inherited Then action
with a zero result-capability word encoding absence, profile 40's private-handler selector,
and a distinct
new handler object tag (hex `20`). Ordinary callback Value IDs and the
adaptor's tag `1e` retain their existing interpretation. Use a private capture
point keyed by callback object ID, containing fulfillment/rejection role,
generator drain token, home and exact owning reaction or runnable FIFO index. Use the inherited owner tags
and fields (source Promise and reaction index, or zero and runnable index).
The private prefix is `script-async-generator-handler/`. Capture fields in
order are role u8 (0 fulfill, 1 reject), token u64, head u64, callback home
u64, owner tag u8, source Promise u64, index u64 (42 bytes). The drain
point after generator, head and callback home carries owner tag u8, source
Promise u64, index u64, fulfill handler object u64 and reject handler object
u64 (57 bytes total). Reaction owner tag 0 requires nonzero source and both
distinct callback IDs. Job owner tag 1 requires zero source and exactly one
nonzero callback ID in the selected branch. Role and owner checks agree with
the actual scheduler record. Generator home and callback home each match
their respective creating context without requiring them to coincide. Require these reciprocal callback IDs before a transfer
or take, and require the same generator token and head in each callback.
AwaitReturn closures are created in its active context and retain the inherited
job's Script attribution. Validate a private callback's role against its Then
branch, result-capability absence, drain header, matching head and capability.
Never expose an internal handler through a guest Value.

For a pending wrapper, register both callbacks on one retained reaction.
For an already settled wrapper, create only the selected callback owned by the
runnable job. Transition reaction to FIFO job atomically, move the selected
owner, and consume the other callback's points and roots. On dispatch take the
job, frame or drain token and callback exactly once in the same private overlay.
Resume restores the proven context and consumes the current suspension. It may
publish a fresh suspend token only if it later awaits again. A job never drives a
different request head, reruns a getter or call, or repeats Promise registration.
Use the existing generated Promise scheduler and codec envelope. A private handler reference
must fit the inherited nonzero low 63-bit identity domain, and the tag
dispatch checks the exact compatibility profile before decoding a capture. New private
dispatch is runtime-owned.

Stage record allocation, frame take or installation, append or dequeue, reaction
transfer, promise resolution, writes and turn effects together. Host, store,
malformed state, quota and fuel failure roll back the transaction, including
consumed input and allocation frontier under the inherited contract. No partial
publication or retry-visible settlement is allowed. User throws and rejections
remain guest results and follow normal unwinds. Unresolved pending reactions
may persist across quiescence. A runnable job must be consumed under the
inherited FIFO before commit. Wake and explicit transfer preserve the complete
owner graph and grant checks.

Charge fixed registered work for each owner or request transition and bounded
record read, write, deletion and canonical encoding under the inherited byte
rules. Charge ordinary descriptor, call, Await, Promise and nested unwind work
at its actual step. Drain costs scale with requests consumed. Exact-key append,
take and wake cost cannot depend on unrelated points, and append cannot
charge a queue-wide scan. Test exact and one-short budget for every new role
including pending versus settled callback registration and discarded branch.


The row-41 fixed tariff is one unit per request append, head removal, activation
install, activation take, drain registration, and selected callback dispatch.
For each new private point debit one unit per read, creation, replacement or
deletion before that operation, including reciprocal points, handler discard
and owner transfer. Apply predecessor byte and Value surcharges once to each
actual encoding or restoration. Use the profile-40 instruction, native call,
Promise, job, and slot tariffs independently. No per-ordinal distance charge
or charge for an unmaterialized handler applies. A failed overlay retains the
inherited delivery failure accounting. Pin independent exact and one-short
traces against this schedule before implementation evidence is promoted.
