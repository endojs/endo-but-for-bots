---
id: script-promises
kind: registry
target: rust
depends: [promise-jobs, promise-codec]
affects: [LANG-ASYNC-1, LANG-COMPLETION-1, AOT-LOWERING-1, AOT-VERIFY-1, REALM-DETERMINISM-1, HEAP-RECORDS-1, HEAP-ROOTS-1, TURN-ORDER-1, TURN-QUIESCENCE-1, TURN-EFFECT-1, METER-SCHEDULE-1, METER-BOUNDARY-1, BROWSER-PARITY-1]
---

# Persistent Script Promise slice

## Contract

This milestone integrates the intrinsic Promise constructor, its resolving functions, and
`Promise.prototype.then` with the isolate-wide FIFO.
It uses the [Script execution slice](script-execution.md) and the
[point heap](heap-point-records.md).
The semantics are derived from the pinned
[ECMAScript 2025 Promise abstract operations](https://262.ecma-international.org/16.0/#sec-promise-abstract-operations),
[Promise constructor](https://262.ecma-international.org/16.0/#sec-promise-executor), and
[Promise prototype then](https://262.ecma-international.org/16.0/#sec-promise.prototype.then).
The [scheduling](../nodes/promise-jobs.md) and [codec](../nodes/promise-codec.md) units supply
fixed-size transitions and encodings. The VM owns allocation, guest calls, and the overlay.

The following Rust declarations describe VM data and boundaries, and use the VM's existing guest `Value` for any representable JavaScript value. The declarations
specify internal shapes.

```rust
use core::num::NonZeroU64;
use pigiron_promise_codec::ResolverGateId;
use pigiron_promise_jobs::{CompartmentId, PromiseId};

enum ResolverKind {
    Resolve,
    Reject,
}
struct ResolverSlots {
    promise: PromiseId,
    gate: ResolverGateId,
    kind: ResolverKind,
    home: CompartmentId,
    deleted_metadata: u8,
}
struct IntrinsicCapability {
    promise: PromiseId,
    resolve: NonZeroU64, // Heap identity of the resolve function.
    reject: NonZeroU64, // Heap identity of the reject function.
}
struct ScriptAssociation {
    code: [u8; 32],
    compartment: CompartmentId,
}
enum GuestCompletion<V> {
    Normal(V),
    Throw(V),
}
```

Fuel and quota exhaustion and operational errors travel through the existing engine failure
channel outside `GuestCompletion`. They unwind the delivery through the turn contract.

### Admission and intrinsics

Use the existing ordinary call, property read, and construction instructions and their existing
operand order. Prerequisites for full check coverage are realm Error objects and prototypes,
ordinary prototype traversal and descriptors with callable accessors. Data-property cases can
exercise construction and drain before the accessor fixtures are enabled. Install the intrinsic constructor as the initial `Promise` global and install the
shared intrinsic prototype and `then` method in the approved prototype graph. A Promise
instance supports ordinary own properties. The brand is its internal Promise slots. An own
`then` shadows the inherited method and deleting an own shadow reveals the inherited method.
Resolver functions are callable built-in objects of length 1 and empty name, with ordinary
function identity and a home compartment, and are nonconstructible. The method is
nonconstructible. Use the realm graph and descriptor conventions for intrinsic properties;
hardened or frozen own properties leave native Promise state writable to its legitimate resolvers.
In heap Value tag `07`, reserve native selectors `0b` for the constructor, `0c` for
the `then` method, `0d` for the species getter and `0e` for the Promise prototype,
each with no selector payload. In this extension, tag `07` includes manifest references
to shared noncallable objects. Callability and constructibility come from the manifest entry.
Reconstruct the frozen shared intrinsic objects and their descriptor and prototype links
from the compatible manifest on both cold and fresh start. They consume no serialized heap
object rows and take no dynamic heap identities. All compartments share these identities.
New instances link to the intrinsic Promise prototype by kind under this milestone.
Changing an instance prototype and subclass construction require the general prototype
integration. A native Error instance uses the approved error realm and descriptor
representation, with the same manifest TypeError prototype on fresh and cold lookup.

To exercise explicit guest throws, admit `throw Expression ;` with ECMAScript's restricted
line terminator rule and ordinary statement termination. Lower the expression followed by a
terminal Throw instruction that consumes one value, has no successor, and unwinds the active
function or Script frame, including its operand, lexical, and saved completion stacks.
Its verifier requires at least one available operand and applies the usual function range and encoding
checks. Unwinding a frame leaves captured lexical cells available through retained closures.
A guest throw unwinds through ordinary call frames until it reaches a native operation
handling it or ends the job.
A later exception-handler registry supplies catch and finally transfer. Accessor tests can
install ordinary descriptors through a trusted conformance fixture using the
[descriptor contract](../nodes/object-descriptors.md); source syntax and the full reflection
surface require their own admission and lowering rules.

Admit the strict `delete` operator on a member expression to exercise own-property shadowing.
Evaluate the base and then the key expression, leaving their values in that order.
Lower to Delete, which checks that the base can be converted to an object before converting the
key to a property key, performs own deletion, and pushes its Boolean result.
A failed deletion of a nonconfigurable property throws a guest TypeError.
Deleting an unqualified identifier remains an early error, including through parentheses.
The verifier requires two available operands and checks the successor with one Boolean operand
added for the two consumed values.

### VM point records

All words in new point records are unsigned u64 big-endian. The following table specifies
logical records additional to the existing Script and heap registries. Store keys append the
indicated identity to the literal prefix with no separator after its trailing slash.

| Space and key | Record content |
| --- | --- |
| Heap object key for an instance | Kind byte `07`. The instance's identity is its `PromiseId`. |
| Heap object key for a resolver | Existing Function kind `04`. Its function body is supplied by the resolver record. |
| Execution `script-resolver/` + function identity | Promise identity, gate identity, one flags byte (bit 0: `0` resolve, `1` reject, bit 1: own name deleted, bit 2: own length deleted, bits 3–7 reserved as zero), home compartment identity. |
| Execution `script-promise-capability/` + `CapabilityId` | Promise, resolve function and reject function identities, in that order. |
| Execution `script-promise-value/` + `ValueId` or `CallableId` | One complete canonical heap Value. A callable identity must resolve to a callable Value. |
| Execution `script-job-script/` + `ScriptId` | Code content address (32 bytes) then compartment identity. |
| Allocation `script-promise` | Last assigned auxiliary identity. Absence means zero. |

Each resolver has configurable, nonenumerable, nonwritable own `name` and `length`
descriptors with default values `''` and `1`. A stored own descriptor takes precedence.
Deleting either property records its deletion and exposes the corresponding frozen
Function prototype metadata (`''` and `0`). A resolver with both deletion bits clear
reconstructs both own defaults, including when loaded from an older checkpoint.

Value records refer to original heap identities or shared native identities. A value record
neither clones the referenced object nor changes its identity. Allocate one new value record per captured slot even when guest values alias. Heap object
allocation uses the existing `object` counter. The auxiliary counter
allocates nonzero gate, capability, value, callable, and script identities in one lineage-local
namespace. Those allocations are checked increments, with overflow a resource failure.
A `ScriptId` identifies the Script association of the execution, independent of the job's
callable compartment. An active Script association can be installed on first enqueue within
that execution and reused for its later enqueues. An inherited association is reused by jobs.

Store scheduling records exactly as specified by the [Promise codec](../nodes/promise-codec.md).
Resolve the requested key, verify record syntax and the required reference kind and authority in
the current checkpoint lineage and overlay, and follow the reference only when used. A resolver
function has one native implementation record and no Script closure record. Capabilities
refer to a matching pair of distinct resolver objects for the same promise and gate. A pending
promise refers to the reaction slots at indices below its count. An occupied queue slot, any
active job, or an active fanout cursor retains the references needed for its operation. A
reachable Promise retains its settlement value or both branches of its indexed reactions,
including handler and capability references. A reachable resolver retains its gate and target.
Capabilities retain both functions and the Promise. Callable values retain their ordinary
closure environments and code or intrinsic/endowment authority. Script associations retain
their code and realm. Follow these edges on demand and in heap reachability, without scanning queue
or reaction keys on reopen. Bytes used as syscall inputs and outputs convey no heap references.

Fresh compatible isolates start at queue `(head: 0, count: 0)`. An explicit compatible migration
from an image with no Promise records initializes the same queue. A missing or
ill-typed required companion record, an invalid encoding, a wrong queued reference kind or a
nonempty queue in a committed checkpoint is an engine/storage failure.
Publication preserves the empty queue's latest head. Removed reaction and job slots are deleted
within their consuming update. Retention of unreachable auxiliary records follows the existing
heap reclamation boundary.

### Construction, resolution, and registration

1. Constructor calls without `new`, and construction with a missing or noncallable executor,
   throw guest TypeError before allocating the Promise or invoking any executor. The admitted
   constructor path uses the intrinsic `NewTarget`. Create the pending instance and a fresh
   pair of distinct functions sharing one open gate. Stage those records before calling the
   executor synchronously with receiver `undefined` and arguments resolve and reject. Ignore
   its normal return. On a guest throw call the same reject function with the thrown value,
   then return the instance. Internal engine or resource failures bypass that reject path.
2. A resolver ignores its receiver and all but its first argument, defaulting that argument
   to `undefined`. Claim and stage the gate before examining the argument. An already used
   gate returns `undefined` without inspecting the argument or Promise state. A claimed reject
   settles rejection with the original argument. A claimed resolve rejects with a fresh guest
   TypeError on identity with the target; otherwise a primitive fulfills with itself.
   For an object, perform one ordinary `Get(object, "then")` with the object as receiver.
   A guest throw from the read rejects with that exact value. A noncallable result fulfills
   with the original object. A callable result enqueues a `Thenable` job with the captured
   object and method, leaving the Promise pending. In all successful engine paths the
   resolver returns `undefined`. All settlement branches after the claim use the internal
   settle operation directly.
3. A `then` call checks the receiver's Promise brand before observing any constructor
   property or registering anything. Apply `SpeciesConstructor` with the intrinsic Promise
   default, using ordinary property reads of `constructor` and, when present on an object
   constructor, `@@species`. Forward read exceptions, and produce TypeError for a primitive
   non-undefined constructor or non-nullish nonconstructible species. The approved intrinsic
   species getter returns its receiver. The intrinsic capability path creates a fresh derived
   pending Promise and an independent resolving pair. For a supported non-Promise built-in
   species, run its normal constructor with the capability executor and propagate any constructor
   throw before checking the missing capability functions under `NewPromiseCapability`.
   Where a constructor can retain, invoke, or publish that executor, the generic capability
   executor and arbitrary-result capabilities require the later species integration.
4. Normalize each `then` handler to its callable value or absent, then call `register` once.
   Both branches refer to the same result capability. A callable branch records its callable's
   home compartment. An absent branch uses the result capability's resolver home for dispatch of
   the native propagation path. Pending registration stages the reaction record and count
   as one update; settled registration appends one job before returning the derived Promise.
   Normalization and registration happen after capability construction. No guest handler
   runs synchronously in `then`.

The intrinsic path uses the same shared Promise constructor and prototype within the isolate.
This slice has no guest observation of `[[PromiseIsHandled]]`; the rejection tracker is a no-op.
An unhandled rejection creates no host event or syscall.

### Settlement and drain

Apply the first settlement and drain its fanout to completion before any guest reentry or
unrelated enqueue. For each returned index, read that reaction alone, select the branch,
append the job and delete that reaction. Use the codec's wrapping queue indices. A settlement
or registration captures the Script association of the operation that makes the job runnable.
A completed Script can continue to supply that association to its queued jobs.

After the initial job ends, including on guest throw, pop the oldest queued job from the empty
JavaScript stack. Stage its deletion and the new queue cursor together. A Reaction job calls the
present handler with receiver `undefined` and one argument, the original settlement value.
An absent handler supplies normal completion with the fulfillment value or throw completion
with the rejection reason. Call the result capability's resolve with normal completion or
reject with the throw value, using the same resolver path as for an ordinary native call.
Consequently a returned thenable is assimilated, a returned derived Promise rejects on
self-resolution, and a rejection handler's normal return can fulfill the derived Promise.

A Thenable job makes a fresh resolve/reject pair for the same Promise, with a fresh open gate.
Use the job's compartment for this pair. Invoke the captured method with the captured object
as receiver and those two functions as arguments, with no second lookup of `then`. Ignore
the normal return; send a guest throw through the new reject function. A method may retain the
pair and leave the Promise pending across quiescence. A used original gate stays used even
when a new gate is open. Restore the job's active Script association on entry, and execute
callbacks in their persisted home compartments with the current delivery overlay and fuel.

Keep draining newly enqueued jobs in FIFO order until empty. Quiescence also requires an
empty active stack and no fanout. Pending durable state can remain. Only an explicit
byte-out endowment call stages a syscall, in the order the calls execute. Script and job
completion values and rejection reasons are internal. The consumer controls publication of
quiescent deliveries and supplies any later settlement input through existing guest call authority.
Browser adapter waits suspend the same engine operation without letting a host microtask or
another input advance the guest queue.

### Fuel, quotas, and precedence

The provisional `strict-promise-slice-v1` execution profile selects the
`pigiron-script-work-2` schedule, with the charges from `pigiron-script-work-1` plus
the following. Its versioned limits govern this milestone's conformance cases. The
release profile has a separate schedule and quota approval gate. Every Script artifact
reachable by an executing closure or runnable job in this profile uses its compatible
profile tuple and schedule. One work credit at each listed point
covers the fixed-width metadata work and associated logical record accesses. All debits apply to the semantic events shown,
including accesses satisfied by a hot cache. Ordinary calls,
accessor execution, instructions, and output retain their existing charges.

| Phase | Additional work credits |
| --- | --- |
| Allocate Promise state and heap instance | 1 before staging the instance |
| Create resolver pair and gate | 1 before allocating or staging the pair |
| Allocate capability | 1 before allocating its record |
| Bind active Script association | 1 before the first enqueue in a delivery, even when the association is absent |
| Claim gate | 1 before loading and claiming, including already-used gates |
| Resolve an object through `then` | 1 before the property lookup, plus 1 per prototype edge followed |
| Retrieve `constructor` or `@@species` | 1 per lookup, plus 1 per prototype edge followed |
| Register on a Promise | 1 before the state read and registration |
| Settle a Promise | 1 before preserving the settled value and starting fanout |
| Fanout | 1 per index before loading its reaction |
| Enqueue | 1 before inspecting/updating queue metadata for the enqueue |
| Pop | 1 before each nonempty queue pop; no debit for testing emptiness |
| Preserve a settlement value or captured callback/receiver | 1 per value reference slot, plus 1 per started group of 64 UTF-16 code units for a string value before encoding or retaining it |

Use existing per-frame and string limits. Prototype lookup follows at most 256 prototype
edges per lookup. Cap pending reactions at 1,024 per Promise and simultaneously runnable
jobs at 1,024 per isolate. Counts are u64 on disk. The per-delivery fuel balance bounds repeated
allocations and rescheduling even if the queue never grows beyond one job. Do not read a
variable-length record beyond the existing heap encoding bounds before rejecting corruption.
Report the integration's resource failures as `promise-reactions`, `promise-jobs`,
`promise-identities`, or `prototype-depth` for the respective limits.

Perform ordinary JS validation in algorithm order. At each native phase charge its fixed
debit before checking its associated quota or visiting the dynamic work. When the debit succeeds
but a quota fails, report resource exhaustion before charging variable work in that phase.
Charge registration and check its pending quota before allocating handler value slots. For
a settled registration, charge enqueue and check its quota before recording the selected
handler. For a thenable, charge enqueue and check its quota before recording its receiver
and method. Subsequent enqueues in the same delivery reuse the association without a debit. Neither fuel failure
nor quota failure is catchable in guest code. No partially staged gate claim, settlement,
fanout, queue update, syscall, or cursor advancement survives rollback of the failed input.
Earlier staged deliveries retain their status and records, subject to the store failure
contract. A backend or engine failure reports through that failure channel.

In the base artifact envelope, assign profile ID 2 to `strict-promise-slice-v1`
with wire version 1 and Script goal 1. This tuple uniquely determines
`pigiron-script-work-2`. Require Script feature bit zero and Promise extension bit one
(combined mask 3). Portable Throw and Delete are opcodes `33` and `34` hex with no immediate
operands. Reject both outside the extension even in unreachable code. Install artifacts for a
Promise-enabled isolate only if their verified tuples match the isolate profile.
Resolve and validate cold closures against the same profile before first execution.
Compile existing sources for the new profile before installing them in such an isolate.
Transitioning retained closures from an old profile requires an explicit compatibility
migration that updates their code references. Keep the old profile's artifact readers and
metering under their original gates. Heap and Execution layouts use checkpoint format 2,
selected before staging any records in a fresh checkpoint group and published atomically with
the records. Existing checkpoints retain their format through publication. Older readers
reject unknown tuples, feature bits or checkpoint layouts at the
existing gates. The [Script wire](script-wire.md) and [heap](heap-point-records.md)
entries retain their existing identities and encodings.

## Conformance vectors

In these fixtures, `out(x)` denotes a retained strict guest function that calls the explicit
byte-out endowment on `new Uint8Array([x])`. Expected outputs are ordered one-byte payloads
under the endowment's tag. Values compared as JavaScript objects must be compared inside the
guest. Each vector asserts its outputs only after quiescence and publication.

| Requirement | Guest source or fixture | Expected result |
| --- | --- | --- |
| LANG-ASYNC-1 | Run `let r; let j; let p = new Promise(function (a,b) { r=a; j=b; out(this === undefined && a !== b ? 1 : 99); }); let alias = r; let q = p.then(function (x) { out(x); return x + 1; }); q.then(out); out(alias === r && q !== p ? 2 : 99); alias(3); j(99); out(4);` | Payloads 1, 2, 4, 3, 4. The executor runs before construction returns. The pair is distinct, the alias identical, and the derived Promise distinct. |
| LANG-ASYNC-1 | Run `let r; let p = new Promise(function (a) { r=a; }); let t = {then: function (yes) { out(this === t ? 2 : 99); yes(3); throw 99; }}; r(t); t.then = function () { out(99); }; p.then(out); out(1);` | Payloads 1, 2, 3. The job uses the earlier captured method and its receiver. The fresh pair observes the earlier resolve when processing the throw. |
| LANG-ASYNC-1 | Install an own `then` accessor on a fixture object. Its getter emits 1, calls the target's original reject alias with 99, then throws a retained marker. Call resolve with this object, emit 2, and register a rejection handler emitting 3 on identity with the marker. | Payloads 1, 2, 3. The gate was already used during the getter. The getter runs exactly once. |
| LANG-ASYNC-1, LANG-COMPLETION-1 | Resolve a Promise with itself and observe its rejection in a handler that emits 1 if the reason has the approved TypeError prototype, then throws 2. Attach `then(undefined, out)` to the derived Promise. Separately use an executor that throws 3 without resolving, attach `then(undefined, out)`. | The self-resolution trace is 1, 2. The second trace is 3. No throw itself creates an output. |
| LANG-ASYNC-1, TURN-ORDER-1 | Register A and B on pending p. A emits 2 and registers C on p. B emits 3 and C emits 4. Resolve p, then emit 1 in the initial Script. Repeat with A returning a thenable whose method emits 5 and whose result is observed by a handler emitting 6. | First trace 1, 2, 3, 4. Second trace 1, 2, 3, 4, 5, 6 when A registers C before returning its thenable. |
| LANG-ASYNC-1 | Borrow intrinsic `then` with a non-Promise receiver that has a `constructor` getter emitting 99. Separately use a branded Promise with a `constructor` getter emitting 1 and returning 0. Observe abrupt completion at the native call boundary in a fixture. | The first throws TypeError without invoking the getter. The second emits 1 and throws TypeError without registering a reaction. |
| LANG-ASYNC-1 | Save resolveA and resolveB from two pending native Promises. Register A's handler to emit its argument. Resolve A with B, then resolve B with 7 and emit 1 within the same entry Script. | Payloads 1, 7. Adoption looks up the inherited native `then`, calls it with B as its receiver in a Thenable job, and forwards B's settlement through A's fresh resolving pair. |
| METER-SCHEDULE-1 | On an open resolver gate for a pending Promise with zero reactions, call resolve with the Number 7. Compare with a second call on the used gate. Count only the additional work in this registry. | The first call charges three additional credits in order: claim, settle, and retain the Number. The second charges one additional credit for claim. There is no fanout or queue charge. |
| HEAP-RECORDS-1, TURN-QUIESCENCE-1 | In delivery A, retain p, the original resolver aliases and the pending handlers, then resolve p with a thenable that retains the fresh pair without invoking it. Publish and reopen. In B, compare each saved alias, use the original reject, then use the fresh resolve with 7 and fresh reject with 99. Run an uninterrupted control. | A reaches quiescence with p pending and a nonzero empty queue cursor. B's identity probes pass and its ordered handlers see only fulfillment with 7. Reopen and uninterrupted runs have identical output, fuel and logical cursor. |
| TURN-EFFECT-1, METER-BOUNDARY-1 | Stage a syscall, then set up a queued fanout or reaction that exceeds the remaining fuel by one debit. Retry the failed delivery with the successful control's exact budget. Separately exceed the pending-reaction quota with enough fuel to pay the failing phase, and repeat with one credit less at that phase. | The failed input leaves neither output nor a visible heap or cursor change. Retry emits the control output once. The quota case is resource exhaustion with the phase charged and fuel exhaustion when that debit cannot be paid. |
| PROMISE-ENQUEUE-1, BROWSER-PARITY-1 | Start with an empty queue cursor at `u64::MAX`. Queue two jobs, make the first enqueue a third, and suspend a cold backing-store response during the drain. Run on native and browser Wasm with the same artifacts and budgets, including transfer of a quiescent pending checkpoint in both directions. | Jobs pop at MAX, 0, 1. The final cursor is `(2,0)`. Delayed and immediate responses preserve identity probes, output order, fuel and rollback. |

## Remaining integration

Async function calls and `await` require verified lowering, persisted suspended frames and
their lexical, operand, and abrupt state, and execution of `Resume(ContinuationId)` under
the saved continuation's authority. This milestone never schedules `Resume`. The release
must also integrate general `NewTarget`, subclassing and the remaining static
Promise methods and iterable combinators. The successor
[Promise method registry](script-promise-methods.md) specifies `catch`, `finally`
and generic species capability construction for the admitted constructor surface.
Their syntax, intrinsic surface, and conformance claims remain tracked by
[LANG-ASYNC-1](../nodes/language.md#requirements).

### Error records in the provisional profile

Under profile 2, the four Error classes have these one-byte selectors.

| Class selector | Error class |
| --- | --- |
| `01` | TypeError |
| `02` | ReferenceError |
| `03` | RangeError |
| `04` | SyntaxError |

A dynamic Error instance uses heap object kind `08` followed by its class selector and supports
ordinary own properties.
Its kind links it to the manifest prototype for its class.
Heap Value tag `07` uses selector `0f` followed by a class selector for an Error constructor
and selector `10` followed by a class selector for its shared prototype.
Each class has a distinct constructor and a distinct noncallable prototype, and those identities
are shared by the isolate's compartments.
The constructors and prototypes occupy no dynamic object rows.
Both record types require exactly the stated bytes.
These object kinds and native selectors require the Promise-compatible heap layout and are
available only to the provisional profile 2.

### Accessor fixtures in the provisional profile

A trusted conformance fixture can install an ordinary accessor descriptor at the existing
string property point key.
In this profile, an accessor record starts with tag `08`, distinct from all heap Value tags,
then a flags byte and a getter byte length.
Bit zero of the flags is enumerable and bit one is configurable.
All other flag bits must be zero.
The getter bytes follow the length byte, and the setter bytes occupy the rest of the record.
An absent getter or setter uses zero bytes.
Each present accessor uses one complete canonical callable heap Value.
An existing ordinary data property keeps its original Value encoding.
A well-known Symbol.species property uses Heap key prefix `06` and the object's eight-byte
identity, and uses the same data or accessor record.
String property keys continue to use prefix `02` and cannot alias that symbol.
