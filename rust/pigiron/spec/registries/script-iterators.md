---
id: script-iterators
kind: registry
target: rust
depends: [script-bindings-and-operators, script-exceptions, script-promises, script-async, intrinsic-manifest]
affects: [LANG-PROFILE-1, LANG-ARRAY-1, LANG-BINDINGS-1, LANG-COMPLETION-1, LANG-OBJECTS-1, LANG-ASYNC-1, INTRINSIC-ID-1, INTRINSIC-SHAPE-1, INTRINSIC-LIBRARY-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, METER-SCHEDULE-1, METER-BOUNDARY-1, TURN-QUIESCENCE-1, BROWSER-PARITY-1]
---

# Synchronous iterators

Use ECMAScript 2025 [Operations on Iterator Objects][iterator], [Array Iterator Objects][array],
[for-in and for-of Statements][loop], and [Promise.all][all] for these paths.
The common VM boundary supplies synchronous acquisition, stepping and closing to guest consumers.
Each consumer determines when a completion requires closing.

## Protocol

Acquire once with GetMethod on the iterable and the existing well-known Symbol.iterator key.
Missing or null methods, noncallable methods, and primitive iterator results cause TypeError.
Call the method with the original iterable as receiver and no arguments.
Read the returned object's `next` property once and capture its value without a callable check.
A failure before the record is acquired propagates directly.
The consumer record holds the iterator object, captured next value and an initially false done bit.
Records are independent even if acquisitions return the same guest object.

Step by calling the captured next value with the iterator as receiver and no arguments.
Require an object result before reading `done`.
Apply ToBoolean to `done`, finish immediately if truthy, and otherwise read `value`.
Use a separate done outcome so undefined can be yielded.
For IteratorStepValue, set the done bit on normal exhaustion or a guest exception from the next
call, object-result check, done lookup or value lookup, and propagate the exact thrown value.
Use normal guest call and property machinery for these operations, including inherited accessors
and original receivers.
A callback may mutate any object involved, so each subsequent read observes the current state.
In particular, replacing `next` after acquisition does not replace the captured value.

IteratorClose reads `return` through GetMethod at close time.
If it is callable, call it on the iterator with no arguments, even with an incoming throw.
Missing or null `return` preserves the incoming completion.
An incoming guest throw wins over guest failures of the lookup or call, including noncallability
and a primitive return result.
For other incoming completions, a failed lookup or call replaces the original completion,
and a primitive result throws TypeError.
A successful object result preserves the original value and target.
Close does not read `done` or `value` on that result.
Engine failures, including fuel failure in the return getter or call, propagate through the
delivery failure channel regardless of guest completion precedence.

## Array iterators and manifest

Array.prototype keys, values and entries are generic, with ToObject at creation.
Each creates a fresh branded guest object with the shared Array Iterator prototype and
the receiver, next index initially zero and iteration kind as internal state.
The prototype's `next` requires the brand, including when borrowed onto an ordinary object.
For ordinary array-likes use LengthOfArrayLike on every active step, including key iteration.
When the receiver is a typed array use the Array Iterator algorithm's typed-array branch through
existing view validation and length access.
Use a cursor covering the LengthOfArrayLike domain up to 2**53 - 1.
Match the 2025 generator semantics: mark the iterator executing while a step is active,
and reject reentrant next on that same iterator with TypeError.
Keys perform no indexed read, values return the indexed Get and entries produce a fresh two-element
array containing the numeric key and fetched value.
The next successful resumption advances past the yielded index before checking the next length.
An implementation can store the successor index at suspension with equivalent behavior.
Holes use normal property lookup, so a prototype property can supply the value.
Normal exhaustion and an uncaught guest error during the iterator body complete the iterator
and release its receiver.
Later next calls stay done even if the receiver grows or its getter is repaired.
Every successful `next` call creates a fresh ordinary iterator result with own `value` and
`done` data properties in that order.
Use the intrinsic prototype chain for result objects and entry arrays from the builtin's realm.

The [v2 intrinsic manifest](../nodes/intrinsic-manifest.md) supplies the precise
descriptors and canonical identities for this integration.
Array.prototype has keys, values and entries of length zero, and its Symbol.iterator
descriptor aliases values.
The Array Iterator prototype inherits the shared Iterator.prototype and owns next and
its Array Iterator tag.
Iterator.prototype owns a distinct Symbol.iterator identity method and the constructor
and Symbol.toStringTag accessors, with its constructor getter reaching the same Iterator
identity as the staged global.
The [intrinsic release inventory](intrinsic-release.md) governs the additional Iterator
operations, Array unscopables and the String, TypedArray and keyed-collection native
iterator providers.

Promise.resolve, Promise.reject and Promise.all each have a length-one callable,
nonconstructible entry in the same manifest revision.
Promise.all uses the receiver constructor's capability and its captured resolve
method, including intrinsic Promise.resolve for the default constructor path.
It rejects through the capability's reject function.
Promise.reject is a separate static entry.

Wire dispatch and prototype lookup for all reachable entries before advertising the
integration.
Earlier profiles continue using their selected manifest and wire revision.

## Consumers

For the admitted strict for-of forms, evaluate the RHS once.
For a lexical head first create the temporary uninitialized bindings, then restore the outer
environment after evaluating the RHS expression and before GetValue and iterator acquisition.
A RHS closure can retain that temporary environment.
For each yielded value, create and initialize a fresh lexical environment for let or const.
Var uses its existing binding and an assignment head resolves its target after every yielded
value, before assignment and body evaluation.
Apply the strict early errors and existing target, scope, label and completion rules.
Capture the iteration's binding identity in closures and restore the outer environment before
another step or a close.
Close upon abrupt head binding or assignment and upon body completion that leaves the loop,
including a return, throw, break, or continue targeting an outer loop.
A continue targeting the same loop advances without closing, as does normal body completion.
Exhaustion and errors from the protocol step propagate directly without close.
Preserve the statement completion and finally/unwind order when lowering and verifying.
Where an admitted async function can await in this region, retain and verify the live iterator
record in its continuation, including the captured next reference and enough loop state to
resume once at the verified site.
Sync consumption itself creates no await point.

For Promise.all, create the capability for the receiver constructor first.
Read and validate its resolve method once, before acquiring the iterator.
Reject through the capability upon resolve lookup or acquisition failure.
Consume synchronously with IteratorStepValue, and for each yielded value call the captured
resolve with the constructor as receiver, then invoke the returned object's then with the
resolve-element and aggregate reject callbacks.
These calls for a value occur before stepping again.
If a guest abrupt completion escapes the per-element work while the iterator record is still
open, close before rejecting with the resulting completion.
Errors from step already mark the record done and bypass close.
Ordinary delayed rejection is settlement, with no iterator close.
Keep result positions by input index and make each resolve-element callback idempotent.
Use the initial remaining-elements sentinel so a synchronous then callback cannot fulfill
before enumeration ends.
Empty input fulfills with a fresh empty array.
A duplicate resolve-element call does not overwrite a slot or decrement the count again.
Allocate the result array in the Promise.all builtin's realm when the count reaches zero.
Persist any aggregate or callback state reachable after drain through the existing Promise and
heap contracts, and use the established job enqueue, drain and settlement behavior.

## Heap and fuel

Persist reachable branded iterators as ordinary guest object identities with validated
internal state and the intrinsic prototype reference.
Preserve aliases, own properties, cursor, completion state, iteration kind and retained receiver
across reopening.
Custom iterator objects and accessor or method closures use the existing guest heap graph.
Retain live iterator records as execution roots, including in any committed pending
continuation that can reach them.
Storage waiting resumes the same engine operation without replaying getter, call, advance or
debit.
Malformed internal state fails through the engine or storage channel before dependent guest work.
Use the existing portable logical checkpoint model for native and Wasm execution.

The fuel schedule for an admitted implementation must name debit points for protocol entry,
each step attempt including exhaustion, close including absent return, builtin cursor and
result work, and any new environment or aggregate work.
Reuse ordinary charges for property lookup, allocation, guest calls and scope execution where
these operations already have a charge.
Debit before the work at each phase and preserve guest observation order.
Charge by logical work regardless of storage cache state or backend.
A failed debit discards the delivery, including partial cursor or aggregate updates, staged
effects and newly queued work.
Retry the same input from the previous committed frontier.
Publish the concrete schedule with the execution profile before admitting its wire operations.

## Acceptance vectors

| Probe | Observation |
| --- | --- |
| Custom iterator logs iterator getter and call, next getter, next call, done getter and value getter. The first next call replaces its own next; the second result has truthy done and a throwing value getter. | Exactly one acquisition and next lookup, two calls of captured next with correct receiver, and exactly one value lookup. |
| Use a return getter and a return that throws a distinct value. Break, throw, then force an error in the value getter in separate loops. | Break sees the close error. Body throw sees the original throw after running close. Value getter failure sees its own throw without running close. |
| Capture closures from two let iterations and test a shadowing lexical head reading its own binding on the RHS. | Closures see distinct values; the RHS uninitialized read throws before acquiring an iterator. |
| Verify Array.prototype.values === Array.prototype[Symbol.iterator], borrow keys onto an accessor-backed object and check that its index getter is skipped. Grow an array after its iterator finishes. | Alias identity holds, keys read only length, exhausted next stays done, and successive result objects have distinct identities. |
| Borrow values onto an object with an indexed getter. In one run, catch a reentrant next call inside that getter and yield 7. In another run the indexed getter throws without catching. | The reentrant call throws TypeError and the outer call yields 7. An uncaught getter throw completes the iterator, and later next returns done. |
| Stage a custom Promise.all input and override resolve with an observable getter in a supported custom constructor. Throw separately in the resolve call and the value getter. | Resolve lookup precedes acquisition. Resolve-call failure closes before rejection; value-getter failure bypasses close. Observe fulfillment order after draining with reverse input settlement in the successful control. |
| Commit an array iterator with two aliases after one step. Reopen, mutate the source and take another step. Compare with a continuous control. | Identity and prototype probes agree and the next step observes the mutation at the saved cursor. Both runs publish the same outputs and logical fuel trace. |
| At a later input, fail a debit after an index read stages an effect or during a close call after the getter stages an effect. Reopen and retry with the control budget. | No failed-attempt output or state reaches publication. Cursor, input frontier and pending work match the prior commit. Retry produces exactly the control effects. |

[iterator]: https://262.ecma-international.org/16.0/#sec-operations-on-iterator-objects
[array]: https://262.ecma-international.org/16.0/#sec-array-iterator-objects
[loop]: https://262.ecma-international.org/16.0/#sec-for-in-and-for-of-statements
[all]: https://262.ecma-international.org/16.0/#sec-promise.all
