---
id: script-async-iteration
kind: registry
target: rust
depends: [async-iteration, script-for-of, script-async, script-exceptions]
affects: [ASYNCITER-GRAMMAR-1, ASYNCITER-PROTOCOL-1, ASYNCITER-CLOSE-1, ASYNCITER-REALM-1, LANG-ASYNC-1, TURN-QUIESCENCE-1]
---

# Strict for-await-of language and protocol

## Grammar and head evaluation

Admit the three [+Await] productions in the pinned ForInOfStatement grammar.
The immediately enclosing admitted body must be async (function declaration or expression,
arrow, or admitted object or class method, including static and private).
A nested ordinary function resets Await; Script entry, formals, synchronous bodies,
field initializers and static blocks use their existing contexts.
Apply ordinary line terminator handling to the loop tokens, including allowing a line
terminator between for and await. Retain contextual token spelling and escaped-keyword
checks, including escaped of, and disambiguate lexical let without a newline heuristic.
The assignment form uses lookahead exclusion for let only; accept async as a simple
assignment target where ordinary strict IdentifierReference admits it.
Parse one AssignmentExpression with In enabled on the RHS.
Reject an unparenthesized comma RHS, missing delimiters, in or C-style iteration
after for await, and initialized or multiple declarators.

Use inherited assignment patterns and binding patterns.
Array and object literals in an assignment head must cover a valid AssignmentPattern;
otherwise the target must have simple AssignmentTargetType.
Support admitted identifier, computed/public member, super and private simple targets
and the inherited rules for evaluation, brand, receiver, setters, shorthand, rest and defaults.
Reject optional-chain targets and strict eval/arguments assignments or bindings.
Apply distinct declared-name rules: lexical BoundNames cannot contain let, duplicates,
or names in body VarDeclaredNames. Var bindings participate in function instantiation
and conflicts even in dead Code and on an empty iterable.
Retain ordinary restricted Await, Yield and reserved words, labelled statement,
break and continue rules. A continue to any label of the same loop repeats it.

Evaluate the RHS once. For a lexical head, evaluate under a temporary environment
of uninitialized mutable cells for all BoundNames and restore the outer environment
before GetValue; retained references and closures retain their selected cells.
Await inside RHS, an assignment target, or a destructuring default follows the ordinary
grammar and restores its exact live head state. Failures before acquisition own no loop.
After a successful value read, recreate the lexical binding environment per iteration.
Assign or initialize once; destructuring uses the existing synchronous pattern iterator,
including its own close and error precedence, inside the async loop. It can suspend
where admitted expressions await. A resulting head failure closes the outer iterator.

## Acquisition and stepping

Evaluate GetMethod on the RHS with its original receiver and the canonical
Symbol.asyncIterator. Fall back to GetMethod at Symbol.iterator only when the first
method is absent (null or undefined). Throw on an abrupt getter, present noncallable
method or two absences. Call the selected method once with zero arguments and the
original RHS receiver, including primitive receiver behavior.
Require an object immediately; acquisition never awaits that return.
Read next exactly once with the returned object's receiver. Store its exact Value
even when noncallable, and perform callability checking at the step.
An ordinary property named asyncIterator or a distinct symbol with the same
description is immaterial. The generic iterator record admits actual native objects
and ordinary guest objects through the same object/call checks.

Call cached next with the iterator as receiver and zero arguments on each iteration.
For genuine async acquisition, a synchronous call failure propagates immediately;
otherwise use inherited Await on the returned value, including a plain object.
After fulfillment require an object, get done and test truthiness; only when false
get value. Deliver that value unchanged, even if it is a Promise or thenable.
Acquisition, next, await rejection, bad result, done or value failure, and normal
exhaustion do not run the loop's close path.
Keep the ordinary loop V accumulator and UpdateEmpty rules, including the saved
completion around a nested protected region.

## Async-from-sync

Use private stable core roles AsyncFromSyncNext, AsyncFromSyncReturn and
AsyncFromSyncThrow. The wrapper stores precisely the acquired sync iterator record.
The loop calls next and return without an argument.
Its internal representation preserves the distinction between absent and present
undefined for reuse by async delegation. No guest code supplies a receiver for
these roles or observes their identity.

Each call first creates an intrinsic Promise capability. For next, call cached next
with the underlying iterator as receiver and require its immediate result to be an object.
A guest call failure or primitive result rejects the adaptor capability. A returned Promise
is itself an object and is read as the sync iterator result. Run the continuation
with closeOnRejection true on every successful next result.
For return, GetMethod return on the underlying iterator now.
Absence resolves with a fresh iterator result of the supplied value (or undefined) and
done true, with no intermediate value unwrapping.
Otherwise call return with the underlying receiver, require its immediate object
result and run the continuation with closeOnRejection false.
On guest failure reject the adaptor capability.
For throw, reserved for the linked async delegation path, get throw and call with the
underlying receiver when present, require an object and run with closeOnRejection true.
If throw is absent, use IteratorClose with normal empty completion, reject with its
guest failure if any, otherwise reject with a new TypeError. The sync close result is
never awaited, including a rejected Promise. This third role has no profile 40 call site.

The continuation gets done and coerces it to Boolean, then gets value even if done is
true. A getter error rejects immediately without sync IteratorClose.
Use intrinsic PromiseResolve on value. If it throws (for example a branded Promise
constructor getter), call sync IteratorClose with that throw only when done is false
and closeOnRejection is true.
Otherwise register PerformPromiseThen directly on the value wrapper with the adaptor
capability as result. The fulfillment handler makes a fresh ordinary iterator result,
own value then done in that order, with inherited Object.prototype and ordinary writable,
enumerable and configurable data descriptors, and returns it to the capability's resolver.
The rejected branch uses pass-through when done is true or closeOnRejection is false.
Otherwise its handler closes the underlying sync iterator with the incoming throw.
IteratorClose preserves that throw even if its return getter or method fails.
This preserves the extra Promise reaction and outer Await, and preserves ordinary
Promise resolution of the fresh result. Do not read public then or species to register.
Intrinsic PromiseResolve and the ordinary resolver still perform their mandated constructor
or then lookup. No branch invokes the guest global Promise constructor.

## Asynchronous close

After head failure or a body completion for which LoopContinues is false, restore
the loop's original environment and preserve the completion, including any value
supplied by UpdateEmpty, kind and static target. Consume this loop's close authority
before any reentrant operation. Finish any nested pattern or inner finally first.
On genuine async iteration get return using GetMethod on the original iterator now.
Absent return delivers the incoming completion immediately. A normal return call uses
the same receiver, with zero arguments. Await its return value even if the incoming
completion is Throw or the returned value is already a plain object.
For the adaptor invoke the private return role, then Await the adaptor Promise.
The adaptor's own lack of underlying return still produces and awaits its Promise.

If the incoming completion is Throw, preserve it through any guest error during
lookup, call, Await or result validation. Otherwise propagate the guest failure or
produce TypeError on an awaited primitive. A fulfilled object returns the original
completion without reading done or value. A lookup or synchronous call failure before Await
causes no extra Await. An inherited branded-Promise constructor lookup failure in Await
is handled as the close error before reaction registration.
Resume the remaining enclosing unwind for the chosen completion, possibly closing
another loop or executing an outer finally. Host, store and fuel failure use the
inherited engine-failure path and are never converted to guest close outcomes.

## Realm and delivery

Profile 40 retains the exact locked-realm-bootstrap-v16 graph, including frozen
Symbol.asyncIterator, the well-known symbol identity and the ordinary iterator-result
prototype. The Symbol constructor owns the nonwritable, nonenumerable and
nonconfigurable asyncIterator data property after keyFor and before hasInstance.
Its value is the shared well-known symbol with description Symbol.asyncIterator. The abstract AsyncIteratorPrototype has Object.prototype and the
zero-argument, nonconstructible identity method [Symbol.asyncIterator].
The abstract AsyncFromSyncIteratorPrototype inherits it and has next, return and throw
with length 0 and the respective names, and no constructor edge.
These prototype shapes explain the internal roles and have no profile 40 guest
descriptor observations. No async iterator constructor or prototype is exposed by
the native loop. User-created async iterators keep their actual prototype and descriptors.
Intrinsic Promise creation, resolution, internal reactions and run-to-quiescence
use the inherited realm, compartment, active Script and transaction rules.
No extra event, timer, host poll, or change in durable ingress is required.
