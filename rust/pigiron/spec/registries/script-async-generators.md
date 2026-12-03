---
id: script-async-generators
kind: registry
target: rust
depends: [async-generators, script-async-iteration, script-generators]
affects: [ASYNCGEN-GRAMMAR-1, ASYNCGEN-REQUEST-1, ASYNCGEN-DELEGATION-1, ASYNCGEN-REALM-1, LANG-PROFILE-1, LANG-ASYNC-1, LANG-COMPLETION-1]
---

# Strict async generator semantics

## Source and invocation

Admit async generator declarations and expressions, and object and class methods
including computed, static and private forms where the base grammar permits them.
Apply the no-LineTerminator constraint after contextual async and the inherited yield
constraints before its operand or star. Body grammar enables both Await and Yield.
Both are restricted in formals. Apply the pinned Contains checks and distinguish
declaration BindingIdentifier's surrounding parameters from an expression name's
restricted parameters. Nested callable grammars independently select Await and Yield.
Use unique strict formals, strict name rules, lexical collisions, and the directive
restriction for nonsimple parameter lists. A method admits super properties where
its home permits them, never direct super calls. Declarations and expressions admit
neither. Keep class constructor and static prototype restrictions. Run all early
errors on dead source. Module Default forms and top-level await are outside this row.

Use inherited declaration instantiation, name inference, lexical and private
environment capture, receiver binding, arguments, new.target and method HomeObject
behavior. A named expression has its private recursive binding. Async generator
source functions are callable and nonconstructible. Their internal prototype is
the v17 AsyncGeneratorFunction.prototype. Each owns the standard function length
and name and a writable, nonenumerable, nonconfigurable prototype data property
initially holding a fresh empty ordinary object inheriting AsyncGenerator.prototype.
That fresh object's constructor is inherited. On call, perform parameter and
declaration instantiation synchronously, then get the current prototype value once.
Use an object value as-is or the callable's realm default for any other value.
Errors at instantiation or prototype selection propagate synchronously. Successful
call returns an ordinary branded object suspended before any body instruction,
with the installed initial activation and empty FIFO. Neither the shape nor
prototype chain grants or removes the internal brand.

## Native protocol

Use NewPromiseCapability with the method's intrinsic Promise before validating
the receiver. Primitive, spoofed, prototype and synchronous-generator receivers
produce a rejected Promise with TypeError. Calls with an omitted argument use
undefined as the request value. Each request owns its own intrinsic capability
and normalized Normal, Return or Throw, never a loop completion or target.
Queue append precedes any resume and any reentrant conversion. Except during
private transitions, only Executing and DrainingQueue have nonempty queues.

| State | next(value) | return(value) | throw(reason) |
| --- | --- | --- | --- |
| SuspendedStart | Append and enter body, ignoring initial value | Append, discard body, enter DrainingQueue and AwaitReturn | Discard body, complete and reject |
| SuspendedYield | Append and resume with Normal | Append and resume with Return | Append and resume with Throw |
| Executing | Append | Append | Append |
| DrainingQueue | Append | Append | Append |
| Completed | Resolve fresh result(undefined, true) | Append, enter DrainingQueue and AwaitReturn | Reject with reason |

Executing includes an ordinary Await, for-await step or close, and async-generator
protocol Await. Reentrant requests append even while a getter or thenable runs.
Only the active head drives execution. Set Executing before entering the body.
No host poll or extra job runs on an append, on first resume or on queue handoff.

Plain yield, including bare yield, performs ordinary Await on the evaluated value
before yielding. Rejection throws at that expression. Yield takes the head off
the queue before resolving its capability with a fresh iterator result, whose
own value then done are ordinary writable, enumerable, configurable data
properties. Ordinary resolution still observes inherited then. Use done false
and the previous execution context's Realm for creation. After resolution consult
the queue, including requests appended reentrantly during resolution. If nonempty,
continue synchronously with its head, otherwise save SuspendedYield. In either
case the resumption of a yield unwraps Return via ordinary Await before delivering
Return with its fulfilled value, or Throw on rejection. Normal passes its value
through and Throw propagates at the yield. Do not attach an extra resume job.

An explicit return expression awaits before forming its Return completion and
before its finally unwinds. Bare return and fallthrough use undefined without that
Await. A catch or finally can yield, await, or override a pending completion just
as in the inherited unwind rules. On final body completion remove the body
context before setting DrainingQueue and completing the active request with done
true (Throw rejects, Normal uses undefined, Return uses the saved value). Drain
in FIFO order, resolving next with undefined and rejecting throw with its reason.
On a Return head, AwaitReturn uses intrinsic PromiseResolve and direct
PerformPromiseThen with no result capability. A synchronous PromiseResolve
failure rejects that request and continues draining without scheduling an Await
reaction. The selected fulfillment or rejection callback completes that head,
then drains in the same job until the next Return or empty queue. Empty drain
becomes Completed. Start/Completed Return never runs body or finally. Result
creation uses the running context except for the previous-Realm override at yield.

## Delegation

Evaluate the operand once, use the [inherited async acquisition](script-async-iteration.md)
and retain the iterator record, including raw cached next. Start with Normal(undefined).
Every next call has exactly one argument, including the first one. It uses the cached
method and the acquired iterator as receiver. Every dynamic throw or return lookup
uses GetMethod on that iterator at its selected branch, with one argument when
called. Await each successful call result, require an object, read done, coerce it,
then read value even when done is true. With done false, pass the extracted value
directly to AsyncGeneratorYield. In particular a genuine async delegate's value
is never separately awaited or yielded as the delegate's result object. Async
delegation always uses a fresh outer iterator result.

- Normal or present Throw method with done true supplies the delegation expression's
  normal value. Abrupt lookup, invocation, Await, object, done or value failure
  propagates through the normal unwind.
- An absent genuine async throw method closes with Normal(empty) using the inherited
  AsyncIteratorClose (zero arguments). Close failures win. After successful close
  throw a fresh TypeError. This route consumes the delegate before calling return.
- A Return resumption has already unwrapped its value at yield. With absent
  genuine async return, Await that value again and propagate Return of the result.
  With a present return and done true, propagate Return of the extracted value
  directly. With done false, yield the value and continue on the next resumption.
  A completed delegation Return is an abrupt completion, not source evaluation
  of a new return expression.
- Adapted sync delegates always have private next, return and throw roles.
  Use the inherited adaptor continuation and retain the exact argument presence.
  Absent underlying throw performs synchronous IteratorClose with Normal(empty);
  close failure wins, otherwise reject a fresh TypeError. Absent underlying return
  resolves an adaptor result with the supplied value and done true without
  unwrapping in that branch. Preserve the adaptor's separate Await and native
  Promise reaction; neither helper nor outer code calls public then or species
  to register. Mandated constructor and then lookups still occur.
- Only the explicit missing-throw branch closes this delegate. Inherited outer
  loop or pattern owners still unwind through their own rules.

## Realm, compartments and composition

Use v17 shared locked intrinsics and the original canonical Symbol.asyncIterator.
Async generator objects can be the iterator acquired by profile 41 for-await-of.
The inherited loop uses zero arguments, its own Await, and no value Await for a
genuine async iterator. A loop inside a generator preserves its exact unwind
state during generator requests, yields and Await.

Keep function home compartment, request/call site context, previously running
Realm at yield, callback home and active Script identities distinct in the
protocol. A shared Realm does not collapse compartment authority, global
bindings, lexical capture or Script attribution. A borrowed method validates
the internal brand and follows the inherited authority checks; a valid call
executes body and restores frames under the body's original home. Continue
to use inherited qualifying grants, input points and turn effects. Async
generators introduce no host scheduling channel or independent Realm.
