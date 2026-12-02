---
id: script-promise-combinators
kind: registry
target: rust
depends: [script-generators, script-aggregate-error, script-promise-methods, script-promises, script-iterators, ecma262-promise-combinators, ecma262-promise-combinator-iteration, intrinsic-manifest-v14, heap-point-records, aot, meter, turn, browser, test262]
affects: [LANG-PROFILE-1, LANG-ASYNC-1, INTRINSIC-SHAPE-1, REALM-DETERMINISM-1, HEAP-RECORDS-1, HEAP-ROOTS-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, STORE-COMPATIBILITY-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-RESOURCE-1, METER-BOUNDARY-1, TURN-ORDER-1, TURN-EFFECT-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Persistent Promise.any and Promise.allSettled

## Profile and history

| Script profile and artifact ABI | Wire | Goal | Required mask | Checkpoint | Work schedule | Manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Promise Combinators (29) | 1 | 1 | `0x1fffffff` | 29 | `pigiron-script-work-29` | `locked-realm-bootstrap-v14` |

Require exactly bits zero through twenty-eight. Artifact offsets 10–11 are `1d 00`
and offsets 16–19 are `ff ff ff 1f`. Inherit profile 28 grammar, bytecode, verifier,
protocol and checkpoint framing. Add the manifest entries and ordinary native calls,
with no new grammar, opcodes or resumable script sites. The
[consumer delivery](consumer-message-delivery.md) table includes
`29+consumer-invoke-1`, base 29, Script schedule `pigiron-script-work-29` and delivery
schedule `pigiron-script-work-29+consumer-invoke-1`. Inherit pin and issuance codecs.

Provision the tuple at the administrative safe point for a fresh lineage. Require it
exactly at compile, verification, admission, grant lookup, execution, publication,
runtime-only reopen and transfer. Inherit distinct `admit:` and `admit-guest:`
Execution keys with the target compartment u64 big-endian and source digest, and the
artifact digest pointing to Code space. Even the same source bytes under any predecessor
tuple or another compartment or grant namespace confer no profile 29 authority.
Preserve every historical tuple, including both profile 28 variants and their availability
and fuel semantics. No relabeling, fallback, mutation of the existing v13 table or upgrade
of a committed history occurs. The two new methods use name-backed references `07 11`
followed by the exact corresponding UTF-8 canonical name. Neither has a compact selector.
An older profile rejects both new names and all new private record kinds.

## Static entry and iteration

Run ES2025 [Promise.allSettled][settled] and [Promise.any][any] with the original
receiver as constructor C and the first argument as iterable, defaulting to undefined.
Use [NewPromiseCapability][capability] first, including generic, bound and admitted
native constructors. Its abrupt completion throws directly and precedes any resolve or
iterator lookup. Use its constructed Object as the normal result, including any generic
non-Promise object. Next apply [GetPromiseResolve][get-resolve] once, then acquire a
synchronous iterator. Use ordinary receivers, accessors and prototype search. After
capability construction succeeds, an abrupt resolve lookup, noncallable result or abrupt
iterator acquisition takes the [IfAbruptRejectPromise][abrupt-reject] path and calls
capability reject with undefined receiver and the exact reason as sole argument. A normal
reject return is discarded and the result Object is returned. A reject throw escapes the
static call unchanged. No method-specific species lookup occurs on C. Ordinary lookup,
Promise.resolve behavior and native Promise.prototype.then calls retain their own
constructor and species semantics.

Start the input list empty and the remaining count at one. Acquire and use the iterator
and its saved next under the [shared synchronous protocol](script-iterators.md).
Step in order, including on generators, primitive Strings, native collection iterators
and custom iterables. Done skips value Get. Append a private unfilled slot for each
yield before calling the captured resolve with receiver C and the sole yielded value.
After that call returns normally, create the current slot's callbacks, arm the slot and
increment remaining before the ordinary [Invoke][invoke] of `then` on the result of
resolve. This uses GetV, including primitive prototype lookup with the original primitive
receiver and the TypeError path for null or undefined, then calls the retrieved method
with the original result as receiver.
For allSettled create two distinct callbacks, fulfillment first. For any create only the
reject-element callback, passing the actual capability resolve function as the first
`then` argument. Invoke with precisely these two arguments. Normal Invoke results are
discarded. Guest callbacks can run immediately and reenter either method, so reload
current shared state after guest work where needed. There is no array-like shortcut,
brand shortcut for Invoke, or short circuit of iteration after any fulfillment.

If per-element resolve or Invoke throws, abandon enumeration with the sentinel still
counted, close while the record is open, then call capability reject. IteratorClose
observes the iterator's return lookup and any call with its receiver and zero arguments.
The original guest throw takes precedence over an absent, invalid, primitive-returning
or throwing close, while the close's guest effects occur. If step throws from next,
result validation, done or value, the record is already done, so reject without close.
Normal exhaustion removes the sentinel and marks the aggregate exhausted before zero
is tested. On exhaustion with a nonzero count, return the capability result. At zero,
allSettled creates its result Array and calls capability resolve. A normal resolve
completion returns the capability result, and a resolve throw calls capability reject
without close. At zero on the any enumeration path, create the AggregateError and
route it through the outer reject path, also without close. Rejection on this path
calls capability reject once even if that call throws. Engine, storage and resource failures
leave through the inherited uncatchable channel, with no close, reject or guest unwind.

## Element calls and materialization

Each callback is an initially extensible ordinary nonconstructible Function in the
creating builtin's active compartment. Its shared prototype is Function.prototype.
Its initial own keys are length then name, with values 1 and the empty string, both
nonwritable, nonenumerable and configurable. There is no own prototype. Use normal
property, prototype, binding and call machinery. The body has no source or artifact,
ignores its receiver and uses only the first argument, defaulting to undefined. The
callback enters its saved home; other functions enter their own home under ordinary
authority. Existing thenable adoption, reaction registration, jobs, resolver gates and
FIFO scheduling apply unchanged.

A filled slot is the already-called flag. An attempted callback on a filled slot returns
undefined before reading the filled Value point, creating a new snapshot or calling a resolver. For allSettled
the two callbacks share the very same slot and gate. On the first call to that slot,
create a fresh ordinary Object with the shared Object.prototype and own data keys
`status`, then `value` or `reason`. Status is the exact string `fulfilled` or
`rejected`, respectively. Both descriptors are writable, enumerable and configurable.
For any store the reason itself and preserve undefined as a real filled value. Fill and
decrement as one staged transition before ensuing guest work. Snapshot construction,
the value write and the count update run without guest calls between gate check and the
transition. The sentinel blocks completion while enumeration is in progress or
abandoned. An abandoned aggregate continues honoring retained callbacks and their
gates, with no materialization or additional aggregate settlement.

If the decrement reaches zero, create the result and call the selected capability
function with undefined receiver and the one result. A callback returns that call's
exact normal completion or throws its exact guest reason. This callback path makes no
secondary reject call and does not reopen or close an iterator. Other first calls return
undefined. In any, calls to the separately supplied capability resolve function are
normal calls on that function and have no per-element gate; later reject elements still
run, even if a branded result is already fulfilled. A custom capability can observe
both its earlier resolve calls and an eventual aggregate reject. Existing intrinsic
resolver gates independently determine intrinsic Promise settlement.

Materialize ascending indices into a fresh intrinsic extensible Array with final length
and ordinary dense index descriptors, independent of Array or species constructors and
inherited setters. For any, first allocate a fresh branded AggregateError with its
shared intrinsic prototype in the operation's home. Its only initial own property
`errors` is writable, nonenumerable and configurable and contains the fresh Array of
exact reasons. There is no own message, cause or stack. Use the existing AggregateError
brand, object encoding and adapter classifier. Use the internal result builder, with no
guest AggregateError call or iteration of the collected list. Arrays, snapshots and the
AggregateError retain ordinary mutation, identity and integrity semantics.

## Profile 29 persistent points

At Heap key `01` plus function object ID use exact metadata value `1b` for a combinator
element function. This is a metadata **value**, distinct from the `1b` Heap key family
for Set iterators. These functions use ordinary Function properties and prototype
overrides. The records below are in Execution space, with ASCII prefixes. Integers are
unsigned big-endian, IDs are u64, and counts and indices are u32. Zero IDs are allowed
only for compartment zero, absent callback IDs or absent filled ValueIds where specified.
Allocate aggregate IDs in the existing auxiliary Promise identity domain. Use the
inherited Promise Value points for captures and filled values.

| Key after ASCII prefix | Exact value |
| --- | --- |
| `script-promise-combinator/` + aggregate ID | kind byte (`00` allSettled, `01` any), home, result ValueId, resolve ValueId, reject ValueId, admitted count u32, armed count u32, remaining count u32, phase byte (`00` enumerating, `01` exhausted, `02` abandoned). Exactly 46 bytes. |
| `script-promise-combinator-element/` + function ID | role byte (`00` allSettled fulfill, `01` allSettled reject, `02` any reject), home, aggregate ID, index u32. Exactly 21 bytes. |
| `script-promise-combinator-slot/` + aggregate ID + index u32 | fulfillment function ID, rejection function ID, filled ValueId. Exactly 24 bytes. |

Slots start with three zero fields and keep that encoding until armed.
An armed slot has two distinct nonzero callback IDs for allSettled, or zero fulfillment ID
and a nonzero rejection ID for any. Each filled ValueId
is nonzero, even for undefined. AllSettled filled values denote the original ordinary
snapshot identity. Materialization validates that kind without consulting its current
descriptors. The gate check uses only the filled field's zero or nonzero status.
All indices below armed count denote armed slots. The admitted count equals armed count
except for an optional final unarmed slot after append and before arm, or following an
abrupt resolve call. Exhaustion requires equality. The remaining count equals armed
slots unfilled plus the sentinel for phases enumerating and abandoned; it ranges from
the sentinel to armed count plus sentinel. Zero is reserved for an exhausted,
fully filled aggregate. Exhausted phases, including zero, and abandoned phases can be published.
Phase enumerating exists in the running delivery only. A failed publication or reopen
must not expose partial phases as committed state. A normal guest throw along an open
enumeration path stages abandonment before guest close or reject, retaining any
callbacks already given to guest code.

Read and bound each point before interpreting it. Reject missing points, wrong sizes,
tags, count bounds, inadmissible homes, invalid captured result or callables, or mismatch
between role, header kind, home, index and slot's owning callback ID. Require the
callback object kind and matching payload kind by ordinary bounded validation, with no
guest validation calls. Validate every scanned slot at materialization and require it
armed and filled. Individual callback validation reads only its object/element record,
aggregate, addressed slot and the required bounded metadata and captures. It does not
scan the input, load an artifact for the builtin body or validate mutable guest
properties. Reject inconsistent counts encountered at transitions, including a decrement
below the phase's sentinel or an unfilled slot at zero. The append, arm and fill
transitions maintain whole-list consistency for publication. Materialization checks
the scanned slots during its metered walk. Neither callback entry nor maintenance
of a valid transition requires a whole-list read.

Reachable saved functions, including those reached only through jobs, reactions or
suspended guest frames, trace their aggregate, list and capture points. Keep identities
and home references with normal heap rules. A duplicate call must still validate its
fixed records. The running call roots its capability, captured resolve, iterator
including its saved next, aggregate, current slot and live operands until no longer
needed. Backend waiting resumes the same phase without replaying earlier guest effects
or debits. No native loop or materializer becomes a persisted guest continuation.
Keep new allocations, descriptors, slot writes, counters, output, iterator advances and
job cursor in the inherited atomic delivery overlay. Publish only at quiescence under
the existing trusted consumer boundary. Fuel exhaustion, engine failure and resource
failure discard the entire delivery, permitting retry from the identical frontier.

## Work schedule

Inherit all profile 28 work for ordinary calls, new capability creation, cursor
acquisition, step and close, guest getters, followed prototype edges and Promise
operations, including callback-triggered jobs. Use one credit before each C.resolve
Get and one before each Invoke's then Get, plus inherited followed-edge and getter work.
Apply the [Promise retention tariff](script-promises.md) once per explicitly preserved
Value below, one plus ceil(String UTF-16 units / 64) for a String. Indices and IDs count
as fixed metadata. The following additional phases include logical record accesses even
when cached. Debits precede their associated reads, allocation, reservation or write.

| Phase | Additional credits and order |
| --- | --- |
| Start aggregate after acquisition | One for header creation, then preserve result, resolve and reject in that order, then stage the header. |
| Append a slot | One before checking the per-aggregate element limit and reserving the unarmed slot. |
| Capture an element function | One per function before allocating it, fulfillment before rejection where applicable. Then one before arming the slot and incrementing remaining. |
| Enumeration ends | One before removing the sentinel and marking exhausted on done, or before marking abandoned after a guest per-step or per-element throw. |
| Native element invocation | One before retrieving and validating private records and checking the slot, including duplicates. |
| allSettled first call | One before allocating the snapshot and one before each descriptor, status then payload. Apply the String surcharge for the payload before staging that descriptor. Then preserve the snapshot reference before staging fill and decrement. |
| any first call | Preserve the reason before staging fill and decrement. |
| Result creation | For any, one before allocating the branded error. For both, one before Array allocation, then one per index before reading and staging that descriptor, plus String surcharge for a String slot before staging it. For any, one before defining errors. |

Use the established Promise.all cap of 65,536 admitted inputs per aggregate, justified
by the same independently addressed dense output and bounded u32 index geometry.
At the cap, attempt the next step normally. Done and guest step throws keep their
usual effects. A further yield pays the append-attempt credit before reporting
`promise-combinator-elements`, without reserving a new slot or calling resolve for it.
An insufficient append debit takes precedence. Use inherited staged delivery and
allocation limits across all aggregates, and inherited String, job, reaction and
identity bounds. Slot append and ordinary callback processing use bounded records and
constant metadata work independent of aggregate size and call depth. Check the raised
counts against their bounds using checked arithmetic before staging any change. The
largest valid admitted or armed count is 65,536, and remaining can reach 65,537 while
the sentinel is present. Inherit checked object and Promise auxiliary ID allocation.
Array materialization uses a metered ascending point walk, with no unmetered list scan,
proportional copy or allocation prior to its per-index work.

For a comparison starting after successful iterator acquisition, exclude ordinary
protocol/call work, lookup prototype edges, resolver work, and outer rejection routing.
Use a preexisting own-data thenable and a generic capability that makes no guest effects
on settlement. The table includes the new Invoke Get debit and new phase charges.

| Scenario | Credits |
| --- | ---: |
| Empty allSettled | 6 |
| Empty any | 8 |
| Single allSettled input, then call fulfills synchronously with a non-String | 17 |
| Single any input, then call rejects synchronously with a non-String | 15 |
| Repeated saved element callback before or after materialization | 1 |
| Single any input, synchronous reject with a 65-unit String | 19 |

For a codec fixture, let aggregate ID be 9, home 0, captured ValueIds 1, 2 and 3,
one armed and filled allSettled slot at index 0 with function IDs 16 and 17 and
filled ValueId 4, and no sentinel. The header and associated points use these complete
values. Spaces mark field boundaries only.

| Point | Hex value |
| --- | --- |
| Aggregate 9 | `00 0000000000000000 0000000000000001 0000000000000002 0000000000000003 00000001 00000001 00000000 01` |
| Element 16 | `00 0000000000000000 0000000000000009 00000000` |
| Element 17 | `01 0000000000000000 0000000000000009 00000000` |
| Slot 9, index 0 | `0000000000000010 0000000000000011 0000000000000004` |

## Native acceptance vectors

Use native PigIron with verified artifacts and ordinary guest entry first. Where a vector
inspects internal bytes or exact debit phases, use the corresponding trusted native
point-store or meter boundary. Compare results by identity and event order. Exercise
the same successful and failing operations with host-backed wait and transfer after
the native controls pass.

| Probe | Required observation |
| --- | --- |
| Inspect both constructor methods, aliases, ordinary binding, excess arguments and attempted construction of either method. | Exact v14 graph. A bound receiver is used by capability creation. Additional arguments have their evaluation effects only. Construction takes the inherited nonconstructor TypeError path. |
| Invoke either method with a primitive, a nonconstructor object, a throwing constructor and a constructor whose executor fails callable validation. Poison C.resolve and the iterable in each usable variant. | Capability failure throws synchronously. Earlier construction effects survive a caught throw. Neither resolve nor iterator runs. |
| Use an ordinary C which captures the executor and returns an unrelated ordinary Object. Supply distinct or identical resolve/reject functions. A getter for resolve changes the iterable method; each captured resolve replaces C.resolve. | Trace is construct/executor, one C.resolve Get, iterator acquisition and alternating steps and resolve/then. Each corresponding original receiver, argument count and identity is observed. Normal return is the constructed Object. An own C Symbol.species poison is untouched by the static when resolve returns custom thenables. |
| Resolve returns an object with a then getter that saves both arguments. Also have resolved branded Promises with a constructor/species getter, and a thenable obtained through intrinsic Promise.resolve. | Custom then lookup and call use the resolved object as receiver and two arguments. A native then observes its ordinary species path. Intrinsic thenable adoption preserves inherited getter, enqueue, call and reaction order. |
| allSettled custom then calls fulfill(a), reject(b), then fulfill(c) for index 0, and calls reject(undefined) first at index 1. Repeat with detached callbacks after enumeration. | Only first calls fill. Array has two own entries in input order, with exact snapshot descriptors, identity of a and own reason undefined. Zero-argument calls use undefined. Both callbacks have length one, empty name, no own prototype and independent function identities. Duplicate calls return undefined. |
| any custom then saves each fulfillment argument, calls it twice, then runs both rejection callbacks in reverse index order and calls one twice. Generic resolve and reject log their arguments and return markers. | Fulfillment arguments are both the capability resolve itself, called twice. All reasons contain first rejection values in input order. Exactly one aggregate rejection occurs on exhaustion. Brand, own errors flags, and absent message/cause/stack hold. Generic reject's normal return is discarded by the static, which returns C's result. |
| Invoke both statics with an empty iterator, with all callbacks synchronous, and with thenables settled on separate deliveries in reverse order. Include any with a fulfillment followed by further iterator steps and rejecting inputs. | Empty allSettled sends a fresh empty Array; empty any sends a fresh AggregateError with a fresh empty errors Array. Sentinel prevents settlement during enumeration for the element-count path. First ordering at intrinsic any is by fulfillment arrival, while final collected arrays use iterator order. All entries continue to be acquired. |
| Throw distinct markers from resolve Get, iterator Get/call, captured next Get, next call, result validation, done Get, value Get, resolve call, then Get and then call. Give return a logging getter and logging method; repeat with throwing getter/method and primitive returns. | No close during acquisition or step failure. Resolve/then failures following a yield close once even after then ran a callback. Original error wins close, and the reject receives it after close. Malformed results use the protocol TypeError with the same routing. With truthy done there is no value Get. |
| Synchronous or empty allSettled final resolve throws r. Separately throw r from delayed final resolve, from any's final reject on exhaustion and from any's delayed final reject. Have reject throw s in the allSettled exhaustion case. | allSettled exhaustion calls reject once with r, then propagates s, with no close. Direct delayed allSettled callback throws r with no reject. Both any paths call reject exactly once and propagate r. A delayed callback with normal resolver return instead returns that exact marker. Duplicate calls remain inert after any of these guest completions. |
| Save callbacks from a then method that subsequently throws. After caught rejection, invoke those callbacks from iterator.return, from generic reject and after the static has returned. | Phase is abandoned, operations retain their once-only behavior, and aggregate settlement cannot run again. A next/resolve callback reentering either combinator uses independent gates and counters. |
| Set a setter on an alternative prototype used by input or custom C and poison C species/constructor getters wherever ordinary resolution does not require them. Collect from a String, a Map, a Set, a guest generator, and an object with distinct index/length getters and iterator. | Arrays and snapshots use only intrinsic allocation and own definitions. The actual synchronous protocol and values govern the result. The inherited prototype and species reads only occur at the ES2025 phases that specify them. |
| Publish a mixed allSettled aggregate with one filled slot and one pending pair, and an any aggregate whose reject callbacks are still reachable on a pending reaction and through a saved alias. Delete separate aliases in a control so one function is rooted only in a suspended guest frame. | SQLite reopen in independent processes resumes at the same logical frontier. Invoke retained closures from another compartment and through native reactions. Verify duplicate/cross-branch gates, home, exact payload and result identity, order, descriptors and unchanged consumed inputs. |
| Publish again after completion with aliases to result Arrays and the any error. Mutate a snapshot via a result alias, add a cycle or harden a result, then reopen and repeat duplicate callback calls. | IDs, aliases, cycles, integrity and descriptors persist. The callback's duplicate check never reads mutable snapshot properties. Reopen performs no enumeration, setter or resolver effects and native element bodies require no Code lookup. |
| Mutate a single metadata byte, record length, phase, home, role, index, matching callback ID, filled ID or capture kind at a time. Inject one absent or wrong-kind materialization slot. Read the new references in 28. | Reject through inherited storage/compatibility gates before dependent guest settlement. Check corrupted records against bounded point reads. Compare with old histories, grants and 28 schedule under their own tuple. |
| Step past exactly 65,536 inputs with a custom C and thenable that invokes callbacks synchronously or holds them without attaching jobs, avoiding independent queue limits. Try done, a step throw and a further yield, with each fixture provisioned enough inherited work and space. | Done succeeds, step throw keeps its normal routing, and further yield reports the named limit at the append attempt. Try an exact append credit and one short to distinguish resource from fuel. Check both methods. |
| Fail by one credit at each of header, append, arm, close, callback entry, snapshot, payload, count update retention, result index and errors-definition debit points. Repeat in a separate delivery for final settlement. | The triggering operation has no effect before its credit. Failed delivery leaves the prior state, outputs, identities, gates, iterator cursors and jobs together. Compare exact-budget retry and continuous run across native store/cache variants. |
| Exercise fresh plain and consumer profile 29, then cross profile, manifest, grants and transfer identities with plain/consumer 28. Transfer quiescent profile 29 state native to browser and back. | Exact tuple and namespace gates apply before published effects. Real Wasm preserves saved functions and arrays and agrees on logical credits and successful export/import frontier. |

## Test262 qualification

Use corpus revision `380d42b73e4b386bdd4364655ca130b03c3ba735` pinned in
[sources.json](../sources.json) and the existing [selector and runner](../nodes/test262.md),
with the selector's corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Register the
`promise-combinators-development` shard with all selected IDs in
`test/built-ins/Promise/allSettled/` and `test/built-ins/Promise/any/`.
Use the existing selector dispositions without adding exclusions. The sorted 198 IDs
in `path#strict` form, each followed by LF, have SHA-256
`0d89d535c1941b411f97d1e5db849c108b3931a57ab332b32fde33bdfd4620d3`.

| Prefix | All variants | Selected strict | Existing exclusions | Unclassified | Native 28 harness errors | Native 28 unimplemented |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Promise/allSettled | 208 | 104 | 104 | 0 | 78 | 26 |
| Promise/any | 188 | 94 | 94 | 0 | 73 | 21 |

Run the official native shard and full strict candidate and predecessor reports with
one effective selector and pinned corpus. Require the shard records to match those
from the full reports and review newly unblocked cases outside these roots that
exercise either method. Preserve corpus bytes, test phase and asynchronous harness
behavior. Report runner, corpus, effective selector and native artifact digests plus
the exact changed case IDs and diagnoses. Keep unlocked primordial descriptor or mutation
assumptions, harness failures, unrelated unsupported grammar/operations, and genuine
combinator discrepancies individually identifiable. Any change to a case's applicability
requires separate selector review. Report unchanged test bodies under any documented
reduced harness separately. Neither that diagnostic nor a raw guest vector changes
the official result.

Use the pinned native controls for capability, resolve and step order, duplicate
callbacks, return/throw ordering and both result shapes. Useful exact strict case
names within the two prefixes include `capability-executor-called-twice.js`,
`invoke-resolve-get-once-multiple-calls.js`, `invoke-resolve-error-close.js` and
`invoke-then-get-error-reject.js`. Add phase-specific controls for remaining cases
from the native acceptance vectors. Run the matching official browser subset and
separate transfer/persistence vectors after native qualification. No external engine
run supplies conformance or compatibility evidence.

### Frozen native results

The native release build used Rust 1.91.1 on arm64 macOS and Node v22.23.4 for the runner.
The [replay commands](../../conformance/README.md#profile-29-native-promise-combinators)
use the checked-in runner and pinned corpus.
The archived working tree is based on `f55fe49a0507b8d0889f19e0497c7403db027d68`.
The archive, read-only native executable, case comparisons, controls and complete reports
are in `/private/tmp/pigiron-promise29-native-final.gGku95Xm`.
The archived runner and both profiles use the same effective selector and verified corpus tree.

| Scope | Profile | Attempted | Passed | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: | ---: |
| Official full | 28 | 38,163 | 558 | 20,974 | 16,631 |
| Official full | 29 | 38,163 | 558 | 20,974 | 16,631 |
| Official shard | 28 | 198 | 0 | 151 | 47 |
| Official shard | 29 | 198 | 0 | 151 | 47 |

All 103,719 official full records match between profiles, including dispositions and adapter
replies.
Profile 28 also matches all records in the prior [frozen native profile 28 run](generator-test262.md#frozen-native-profile-28).
All 198 official shard records match their full-run records at each profile.
After `assert.js` runs, all 151 shard harness failures throw TypeError during the unchanged
`sta.js` assignment to inherited frozen `toString`.
The other 47 stop at unsupported body syntax before harness evaluation.
The only selected strict source outside the shard with a direct reference to either new method
is `test/staging/sm/Promise/for-of-iterator-uses-getv.js#strict`.
Its official row still stops at `sta.js`.
With the own-method diagnostic on either profile it throws TypeError while adding
`Symbol.iterator` to frozen `Number.prototype`, before any Promise combinator call.
The official full and shard runs exited with status 1 and recorded zero timeouts at 5,000 ms per
case.
The conformance gate remains unsatisfied.

#### Own-method diagnostic

The runner preserves the pinned bodies, `assert.js`, async completion harness and prescribed
includes.
It only replaces the inherited-property assignment in the evaluated copy of `sta.js` with a
definition of the same function as an own property.
The corpus tree is verified before the diagnostic runs.
The results are in `diagnosticCases`; the runner omits the official release totals.

| Profile | Attempted | Passed | Failed | Harness error | Unimplemented |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 28 | 198 | 4 | 112 | 12 | 70 |
| 29 | 198 | 74 | 42 | 12 | 70 |

Both runs match their independently assembled local comparator's 198 IDs, normalized
outcomes and exact adapter replies.
The [case ledger](../../conformance/promise-combinators-diagnostic.tsv) gives all strict IDs,
outcomes and profile 29 diagnoses.
Exactly 71 unchanged bodies newly pass, and `allSettled/ctx-non-ctor.js` moves from pass to
failure.
On profile 28, accessing `call` on the missing method throws the TypeError expected by
`assert.throws` before the expression evaluates `eval`.
On profile 29, evaluating `eval` throws ReferenceError inside `assert.throws`, which reports
the mismatch as a thrown `Test262Error`.
The two `ctx-non-object.js` cases also pass on both profiles, with the same early missing-method
TypeError on profile 28.
`any/reject-ignored-deferred.js` uses `Promise.all` and passes both profiles.
Three remaining failures change their adapter reply from TypeError to ReferenceError when the
new method reaches the callback prototype check and the body references the absent
`Function` global.
The phase control that derives the shared prototype from an ordinary Script function passes
each of those three checks.

| Profile 29 blocker | Cases | Earliest identified dependency |
| --- | ---: | --- |
| Unimplemented syntax | 38 | The body contains an interpolated template literal |
| Unimplemented include | 23 | `promiseHelper.js` contains interpolated templates |
| Unimplemented syntax | 9 | Class declaration in the body |
| Harness initialization | 12 | `propertyHelper.js` references the absent `Function` global while initializing `__join` |
| Frozen primordial mutation | 22 | Reassigning or redefining `Promise.resolve` |
| Frozen inherited property mutation | 7 | Assigning a Promise instance's inherited `then` |
| Frozen primordial mutation | 3 | Adding a setter or `then` to `Array.prototype` |
| Absent globals | 5 | Two `eval` references and three `Function` references in test bodies |
| Absent methods | 5 | Three `Array.prototype.indexOf` calls and two `Object.defineProperties` calls |

The `promiseHelper.js` control reproduces the unsupported syntax separately from the body.
All 23 bodies compile with this include omitted.
The three property-order controls pass with a local index lookup in place of
`Array.prototype.indexOf`.
The two static `prop-desc.js` bodies and the four static `length.js` and `name.js` bodies
behind `propertyHelper.js` also expect unlocked primordial flags.
The six callback descriptor cases behind the same include inspect newly created guest
functions.

| Input or report | SHA-256 |
| --- | --- |
| Pinned Test262 tree | `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0` |
| Runner file | `76671f1d5367dec161d5546ece3462bdba8797425d9a0b1010b8804103eb7758` |
| Selector file | `2b532d7d98a8dfd06a1a86316a0bb52d97f08c6f994f2a398786fbb64e897744` |
| Effective selector | `798969285dd5754446e189cab3a23c6d239661523a8df9f0f9ef1dc0024b6c9a` |
| `source.tar` | `6b0e650ac6fdaa60e46ee8e8fa9c407352062372412d0c7f53b9e38757ca5e3c` |
| `native` | `95918e165420d0f7df9cd594435988152addfbaf1b45168449b6e8aea7130e59` |
| `full-28.json` | `4887fede2ef95e201b43a16f2eda492f64745b773201c918ce51f23e90418c2d` |
| `full-29.json` | `40a45b5e2d7a2eb6109f7731258ff29b21c94d592731b6e97889bbac0d6d2e6d` |
| `shard-28.json` | `c920f6d5a3f318129633749ce6d18cff8550ebb510472888f87c3e41115e646a` |
| `shard-29.json` | `bf3f27899e3b1fe6d4d00804f9ebcdac9373efc604bb811ae4e5ba25efc987e1` |
| `diagnostic-28.json` | `ae4bc4d99f92c6e2d6c48b2eb3a44c343998b47db3992cb5dbb8974d80d6d10e` |
| `diagnostic-29.json` | `6604d740597922f79d0bcd7c1ad81f31dcb98c8033f41f2d8f7b57f9ad8a5f95` |
| `case-comparison.json` | `9b525cb4e8575eb883dda1a0f8b73920ca8e0811d82e861d54260f89b089f41d` |
| `phase-controls.json` | `f15ae0a4bcddde43bd965d1631c6adc20097e07a6cf79319106057ff8af12171` |
| `promise-combinators-diagnostic.tsv` | `9d77547a63ed6c52b05fcea440cbd9b676f9ecd1c5e26175a69110156414d44c` |


## Native Rust checkpoint qualification

The full native all-features suite on the frozen profile 29 sources ran 91 Cargo test
and doctest targets, with 647 passed, zero failed and 14 ignored by the default run.
The million-entry Map cold lookup, object-key identity and point update cases ran in this
suite. The separately invoked optimized aggregate-cap test covers the 65,536/65,537
boundary omitted from the default debug run.
The full native log has SHA-256
`95561475a448ef20e46d735db891d08fadebf646edb51621a7676d80ccfaa353`.

The original native build used a host-seeded hash set for active aggregate identities.
Revision `066a46d0b` uses ordered identity membership and removes the WebAssembly
binary's dependency on a WASI entropy import.
The five targeted native suites on the corrected sources passed 14 tests with two ignored.
The corrected and original native checkpoint controls produced identical results and
charges. The ordinary fixture consumed 397 credits for setup and 201 for settlement.
The retained consumer reply consumed 1,106 credits.
Chrome 158 reproduced the native controls when transferring in both directions with
SQLite and IndexedDB. The cross-target checkpoint fixtures are in
[the native test host](../../browser/main.rs) and [browser transfer runner](../../browser/test-vm.mjs).

[settled]: https://262.ecma-international.org/16.0/#sec-promise.allsettled
[any]: https://262.ecma-international.org/16.0/#sec-promise.any
[capability]: https://262.ecma-international.org/16.0/#sec-newpromisecapability
[get-resolve]: https://262.ecma-international.org/16.0/#sec-getpromiseresolve
[abrupt-reject]: https://262.ecma-international.org/16.0/#sec-ifabruptrejectpromise
[invoke]: https://262.ecma-international.org/16.0/#sec-invoke
