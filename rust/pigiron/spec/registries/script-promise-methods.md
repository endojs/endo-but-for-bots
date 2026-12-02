---
id: script-promise-methods
kind: registry
target: rust
depends: [script-string-iterators, script-promises, script-async, intrinsic-manifest-v5, heap-point-records, fuel]
affects: [LANG-PROFILE-1, LANG-ASYNC-1, LANG-COMPLETION-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-ROOTS-1, HEAP-RECORDS-1, HEAP-EXECUTION-1, TURN-ORDER-1, TURN-QUIESCENCE-1, TURN-EFFECT-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, BROWSER-PARITY-1]
---

# Persistent Promise prototype catch and finally

Use the pinned ECMAScript 2025 [catch][catch], [finally][finally],
[Invoke][invoke], [SpeciesConstructor][species], [PromiseResolve][resolve]
and [NewPromiseCapability][capability] algorithms within the release's supported
Script operations and realm contract.

## Profile and admission

Select the successor explicitly for a fresh group at an administrative safe point.

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Promise Methods (10) | 1 | 1 | 1023 | 10 | `pigiron-script-work-10` | `locked-realm-bootstrap-v5` |

Require all ten feature bits zero through nine.
Inherit profile 9 source admission, verifier rules, instruction framing and opcodes.
Use v5 consistently for initial globals, manifest reference admission and native
dispatch, including when decoding Values on reopen or logical transfer.
The two new methods use the existing name-encoded native reference.
Require an exact profile match for the installed or reopened artifact, grants,
checkpoint and transfer target as for profile 9.
Profiles through 9 retain their respective manifests, behavior, records and charges.
A history has one format and no implicit upgrade path.

## Calls and completions

- `catch(onRejected)` performs ordinary Invoke of `then` on the original receiver
  with precisely two arguments, undefined then the first argument (default undefined).
  It permits every object-coercible receiver supported by ordinary property lookup,
  including primitives. Null and undefined throw TypeError at lookup.
  Catch performs no separate brand, constructor or species check.
- `finally(onFinally)` first requires an Object receiver, including an ordinary
  object or function, and throws TypeError for any primitive before property lookup.
  Compute SpeciesConstructor with the intrinsic Promise as default before examining
  callback callability or reading `then`.
  Read `constructor` once with the receiver as receiver; undefined selects the default,
  any other primitive throws TypeError, and an object calls for one ordinary
  Symbol.species lookup on that object. Null or undefined species selects the default.
  Other species must pass the existing constructor test for admitted constructors.
  A getter throw escapes unchanged at either lookup. The species value is captured,
  even if a later getter or callback modifies the constructor or species property.
- For a noncallable first argument invoke the original receiver's `then` with that
  same value in both positions. For a callable first argument create two distinct
  built-in functions of length one and empty name, then invoke `then` with the fulfillment
  wrapper first and the rejection wrapper second. Both wrappers capture the callback
  and the selected constructor. Wrapper allocation completes before `then` lookup.
- In each Invoke, perform ordinary property lookup once, including inherited
  accessors, then Call the retrieved value with the original receiver and the stated
  argument list. A noncallable value throws TypeError. Return or propagate the result
  of the call verbatim, including arbitrary guest throws and arbitrary normal
  return values. Do not use a direct reaction registration or a stored canonical
  `then` to replace Invoke.
- Each wrapper call ignores its receiver and reads only the first argument, defaulting
  to undefined. Call its captured callback with undefined receiver and zero arguments.
  A callback throw exits the wrapper immediately with the same reason. On normal return,
  run the internal PromiseResolve with the captured constructor and that return value.
  If it is a branded Promise, read its constructor once and reuse it only if that
  value is the captured constructor. Otherwise construct a capability with the
  captured constructor and call its resolve with undefined receiver and the single
  return value. Return the capability's result from PromiseResolve. A constructor
  getter, capability construction or resolve call may throw before a continuation is
  created. Do not look up the public `resolve` property.
- After normal PromiseResolve completion, create a fresh built-in continuation of
  length zero and empty name. The fulfillment wrapper's continuation returns its
  captured original argument. The rejection wrapper's continuation throws its
  captured original argument. Both ignore their call receiver and all arguments.
  Invoke `then` on the PromiseResolve result with the continuation as the **sole**
  argument. Preserve the Invoke's normal or abrupt completion unchanged.
- Wrappers and continuations are initially extensible ordinary function objects with
  Function.prototype and no own prototype. Their only initial own descriptors are
  `length` then `name`, nonwritable, nonenumerable and configurable. They are
  callable and nonconstructible, retain ordinary property and integrity behavior,
  and have no once-only gate. Repeated calls run the stated steps again, creating a
  new continuation on each successful PromiseResolve. Create the functions in the
  active compartment of their creating built-in operation; calls use their saved
  home and existing cross-compartment call machinery. Calls to captured guest
  functions use each callable's own home. Native wrapper and continuation calls
  perform no source-function parameter binding and need no artifact lookup for
  their built-in bodies. Captured guest callbacks run ordinary argument and
  parameter binding for the zero actual arguments passed. None confer new
  compartment authority.
- The in-profile branded `then` retains its initial Promise brand check, uses
  SpeciesConstructor again with the same rules even when reached from `finally`,
  and uses the existing static Promise capability algorithm for admitted generic
  constructors. Construct with a fresh capability executor as sole argument;
  require its captured resolve and reject to be callable after construction and
  return the object produced by construction. The two functions can be identical,
  ordinary guest functions or native functions. For the intrinsic Promise keep the
  predecessor's intrinsic pair. A pending or enqueued reaction retains the
  capability selected at registration without consulting species again.
  For each branch with a callable handler, use that handler's home for its job
  as in the predecessor. For a branch without a callable handler, use the
  registration compartment as the job home. A native callable with no distinct
  home uses the same registration fallback. Resolve or reject independently
  enters its callable's own home through ordinary call machinery. A generic
  resolver's home need not equal the job home. The intrinsic propagation home
  validation continues to apply to the intrinsic pair.
- Reaction execution selects resolve for a normal handler result (or fulfillment
  without a handler), reject for a guest throw (or rejection without a handler).
  Call that function with undefined receiver and one argument. An abrupt guest
  return from a custom resolver is the reaction job's completion. It does not
  trigger a second resolver call or an automatic notification. Explicit syscalls staged by
  that resolver retain their original order until the consumer publishes or rolls back.
  Continue draining the FIFO. Engine, storage or resource failures from any nested work leave through
  the existing failure channel. Preserve existing FIFO jobs for thenable adoption,
  including lookup before enqueue and call of the captured method with a fresh
  resolver pair on pop. Thus a cleanup that rejects can replace either prior
  outcome. A cleanup that fulfills through native `then` preserves the original
  value or reason. A custom `then` can observe, retain or invoke the wrappers or
  continuations and supply any completion the above Invoke rules permit.

## Persistent records and validation

All existing layouts, including Promise reaction and job encodings and async
continuations, are inherited. Add the following format-10 encodings.
Every integer field is unsigned u64 big-endian and every listed reference ID
except the compartment ID is nonzero. Concatenation has no padding.

The exact single-byte object metadata `0e` designates a constructible guest Script
closure. It exposes the same Function kind, descriptors and closure point as before.
Derive the tag at closure creation from verified ordinary non-async, non-arrow function
code. Use `04` for the other Script functions. A guest-defined `prototype` property
cannot change a function's constructor status. Existing native constructor tests
including the compartment constructor retain their own rules. Checking the saved
constructor type reads object metadata without loading a Script artifact. When a call,
construction or async resumption already loads verified function code, require agreement
with its stored tag before running guest code. Missing, malformed and incompatible tags
fail through the storage channel. This fixed metadata is covered by the ordinary function
allocation or constructor check debit. Formats through 9 retain their original tags.

Use kind byte `0d` at the existing object metadata key to distinguish this native
closure from ordinary functions, with the same guest Function kind and prototype
and ordinary function metadata/property points. At the Execution point
`script-promise-finally/ || object ID`, use these exact values:

| Kind byte (hex) | Remaining fields in order |
| --- | --- |
| `00` | home compartment, callback ValueId, constructor ValueId |
| `01` | home compartment, callback ValueId, constructor ValueId |
| `02` | home compartment, original argument ValueId |
| `03` | home compartment, original argument ValueId |

Kinds denote the fulfillment wrapper, rejection wrapper, value continuation and
throw continuation, respectively. The capture values use the existing Promise
Value points and canonical profile-10 decoding. Undefined is encoded as a real
captured value. The two wrappers share the same capture references. There are no
transient host closures to reconstruct and no special jobs for these functions.
Retain their identities and captures through every direct alias, heap descriptor,
reaction and suspended frame reachable from persisted state.

Under the existing Promise capability point key, extend the predecessor exact
24-byte intrinsic representation with a second alternative. The generic record is
exactly 25 bytes, byte `01` followed by three ValueIds in order result, resolve,
reject. Stage it before registering a reaction. Its result denotes an Object and
its resolver values denote callables. The async return capability still requires
the validated intrinsic alternative.

Before using any of these records for guest work, bound a read to 25 bytes per
new record, verify tags, exact lengths, reference domains and the kind of the
owning object, then validate the referenced compartment and captures with existing
bounded lookup and capability checks. Callback slots must resolve to a callable
and constructor slots to a constructor. Continuation argument slots have the full
Value domain. Both callback and generic resolver references admit any callable
Value, including admitted canonical native references, without requiring a
dynamic heap identity. No builtin closure record points to source or artifact
bytes. Reading or validating it may read its own compartment, the stated
capture points and metadata required by existing callable and constructor
checks. It performs no other source or artifact reads. The ordinary execution
of a captured guest closure or an existing job's Script association retains its
existing verified-artifact lookup. An invalid or missing required record fails through the storage or
engine channel, without calling a getter or guest function to validate it.
Reject new kinds, names and capability encodings in older formats.
Stage identity allocation, metadata, capture references and newly written
capability or closure records within the delivery overlay. A browser backing-store
wait resumes the same operation without replaying any completed guest call or
debit. Keep active frames and runnable jobs out of quiescent transfers.

## Work schedule

Inherit schedule 9 for ordinary native entries, calls, lookup edges, accessors,
Promise operations, work in constructed objects and guest instructions. Use the
existing constructor and species lookup charges for newly admitted species, and
the existing static Promise capability charges during construction and executor
calls. The following debits are additional and independent of cache and store
latency. Existing value-preservation work charges one credit per captured reference
and one per started 64 UTF-16 units for a string.

| Operation | Debits in execution order |
| --- | --- |
| Invoke of `then` by catch, finally or either wrapper | One before property lookup, plus the inherited debit per followed prototype edge. Ordinary call charges apply to the retrieved callable. |
| Callable finally branch | Preserve callback then constructor using the value-preservation work; debit one before each closure allocation, fulfillment before rejection. |
| Wrapper invocation | One after ordinary function call entry, before reading native closure slots. Apply inherited guest call and PromiseResolve operations, then preserve the original argument and debit one before continuation allocation, then Invoke. |
| Continuation invocation | One after ordinary function call entry before reading slots and returning or throwing. |
| Generic capability in branded then | After the static capability construction and validation sequence completes, apply the inherited one-credit Allocate capability debit for the persistent reaction capability ID and record, once in total. Preserve result, resolve and reject in that order before staging it. The construction sequence runs once, with its original setup and post-construction validation charges. Registration, queue and reaction work retains its inherited charges. |

Count from immediately after ordinary native entry, with an own data `then` on
the receiver and an own data `constructor` equal to undefined. If both callback
branches call that same own `then` and it throws the same marker, the noncallable
branch charges one new credit (Invoke) and the callable branch charges five
(two captures, two allocations, then Invoke), in addition to inherited
constructor lookup and the normal call of `then`. A direct saved continuation
call charges exactly one new credit after ordinary call entry, including if its
captured value is a string or if it throws.

For a generic constructor which calls its executor once with two callable
object references and returns an object, the generic capability sequence takes
nine credits before registration, excluding inherited ordinary calls,
construction instructions and constructor/species lookup. Charge one for
executor allocation, one for executor invocation, two for the executor's two
argument captures, one for the post-construction read, one for the persistent
capability allocation and three for retaining its result, resolve and reject.

A lookup debit precedes receiver lookup failure and an allocation debit precedes
its identity failure. Failed guest checks and guest throws preserve effects that
already occurred according to the existing guest completion contract.
A failed delivery rolls back all provisional effects including allocator changes,
saved callbacks, Promise state, staged outputs and queue cursor. An exact-budget
retry sees the same prior checkpoint. Budget exhaustion inside any native or
guest callback follows the engine failure channel.

## Acceptance evidence

- Compare the locked descriptor table and method identities on both targets.
  Exercise generic catch on non-Promise and coercible primitive receivers, finally
  object validation, callback and noncallback paths, arbitrary then results,
  missing or noncallable then, poisoned getters and identity throws. Exercise
  undefined and null species, invalid constructor/species, replacement by
  accessors, and distinct lookups in finally and native then.
- Capture both wrappers through an overridden then. Verify their call metadata,
  then call either wrapper repeatedly with excess arguments from a different
  compartment. Observe cleanup's undefined receiver and zero arguments; capture
  the sole argument passed to a subsequent then and prove that saved continuations
  return or throw the original object by identity. Use admitted ordinary
  constructor functions to exercise a generic capability result and adopted
  resolution; verify no public resolve lookup and no second read of the initial
  species. Observe synchronous abrupt steps directly by invoking saved wrappers.
- Publish with aliased wrappers, aliased value and throw continuations, and pending
  native reactions at separate checkpoints. Reopen in Memory and SQLite and
  transfer with real Chrome/Wasm in both directions. Exercise fulfillment and
  rejection of pending cleanup thenables, direct wrapped/continuation calls,
  custom then getter/call throws and generic resolver throws, including undefined
  rejection. Compare uninterrupted with restarted point effects, identity,
  exact fuel, explicit endowment bytes and FIFO order. Repeat with delayed reads
  and one credit short in nested calls, then retry at the exact budget.
- Save a wrapper and one continuation in local variables of an async function
  immediately before it awaits a pending gate Promise. Remove the temporary
  outer aliases to these two functions before publishing, with the suspended
  frame their only root. Reopen or transfer and fulfill the gate. Have the
  resumed body invoke the wrapper and continuation separately. Have the saved
  cleanup return a same-constructor Promise with an own then that returns a
  marker. Verify the wrapper returns that marker and the continuation returns
  its original argument by identity.
  Repeat for a throw continuation and catch the same marker after resumption.
  Check that each native built-in call loads only its required points and does
  not request an artifact for its body.
- Mutate record tags, bounds, missing captures, home, ownership and reference kinds
  independently. Reject a new manifest Value, capability record or native closure
  in an older profile. Read old checkpoints under their original profile and budget.
- Run all 14 catch and 29 finally cases under the pinned Test262
  `test/built-ins/Promise/prototype/` directories in the selected strict variant
  with original harness on native and real Chrome/Wasm. The six `prop-desc.js`,
  `length.js` and `name.js` variants check unlocked primordial attributes; report
  their results separately from locked-shape checks. Record any additional
  unsupported syntax, harness issue or locked primordial conflict per case,
  including tests that change immutable primordials. Keep the release denominator
  and existing exclusions intact.

[catch]: https://262.ecma-international.org/16.0/#sec-promise.prototype.catch
[finally]: https://262.ecma-international.org/16.0/#sec-promise.prototype.finally
[invoke]: https://262.ecma-international.org/16.0/#sec-invoke
[species]: https://262.ecma-international.org/16.0/#sec-speciesconstructor
[resolve]: https://262.ecma-international.org/16.0/#sec-promise-resolve
[capability]: https://262.ecma-international.org/16.0/#sec-newpromisecapability
