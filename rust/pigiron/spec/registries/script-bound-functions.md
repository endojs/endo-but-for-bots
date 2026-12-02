---
id: script-bound-functions
kind: registry
target: rust
depends: [script-reflection-keys, script-arrows, script-promise-methods, heap-point-records, fuel, test262]
affects: [LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, BROWSER-PARITY-1, TEST262-RUN-1]
---

# Persistent strict bound functions

Use pinned ES2025 [Function.prototype.bind][bind], [Bound Function Exotic Objects][exotic],
[OrdinaryHasInstance][instance] and [GetFunctionRealm][function-realm] with the
[pinned SES compartment model](../upstream/ses-compartment-model.md).

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Bound Functions (13) | 1 | 1 | 8191 | 13 | `pigiron-script-work-13` | `locked-realm-bootstrap-v6` |

Require bits zero through twelve.
Inherit profile 12 source admission, instructions, verification, manifest and wire framing.
The existing canonical Function.prototype.bind identity and descriptors serve both profiles.
Only profile 13 enables its bound-function dispatch and admits the new heap records.
Require exact profile agreement across compilation, installation, grants, reopen and transfer.
Select the successor for a fresh group at an administrative safe point.
Predecessor histories use their original dispatch, record admission and work schedules.

## Creation and ordinary properties

The method receives the target as its receiver. Reject a noncallable receiver with a
catchable TypeError before prototype or metadata lookup.
Admit every existing callable brand, including ordinary and async closures, arrows,
bound functions, manifest callables, Promise callbacks, compartment-associated natives,
and authorized callable endowments. Use the existing native identity checks.
A callable with throwing Call behavior remains callable. A target has construction
behavior precisely when its admitted internal Construct exists, even if it throws.
Capture the first argument as exact `this`, defaulting to undefined.
Capture the remaining arguments in order, preserving object and native identity,
signed zero and exact UTF-16. No boxing, property access or copying of referenced
object graphs occurs during capture.

Read the target's internal prototype once before examining length or name.
The fresh function starts extensible and has this prototype, including an explicit null.
A subsequent target prototype change has no effect on the wrapper's internal prototype.
Determine constructibility from the target's internal brand, independent of its
`prototype` property. Use the immutable constructor metadata path for a guest target.
A fresh wrapper has only own `length` then `name`, with nonwritable, nonenumerable,
configurable data descriptors. It has no own `prototype`, `arguments` or `caller`.
These are ordinary dynamic descriptors, separate from the immutable capture slots.
Changing the wrapper's own properties or prototype does not change call or construct
dispatch or the captured arguments. Use the inherited callable behavior for typeof
and Function.prototype.toString. Native harden follows visible own descriptors and
the prototype and leaves the wrapper callable. Private captures are absent from its
descriptor traversal, as for ordinary function captures.

Check HasOwnProperty(target, "length") once. On success, perform one ordinary Get
of "length" with target as receiver, including its getter. Otherwise use positive
zero without reading inherited length. Non-Numbers, NaN, negative infinity and all
finite outcomes below zero give positive zero. Preserve positive infinity.
For a finite Number truncate toward zero, subtract the number of bound arguments
as mathematical integers, clamp at zero and encode the result as a binary64 Number.
Apply binary64 rounding only to the final nonnegative result.
The new wrapper's length uses the full Number value rather than the ordinary
closure arity field.
Then read "name" once with ordinary Get and the target as receiver, including an
inherited accessor. The new name is the six code units of `"bound "` followed by
the exact returned UTF-16 String, or the prefix alone for any non-String.
The length and name getters run in this order and any guest throw propagates unchanged.
Mutations made by a getter before a guest throw follow the enclosing guest exception
rules. The half-built wrapper is private. Commit its identity, prototype, descriptors
and captures together after both getters return successfully and quotas pass.

## Call, construct and target identity

Call ignores the incoming receiver. Invoke ordinary Call on the immediate target
with the captured receiver and bound arguments followed by the incoming arguments.
Each nested wrapper prepends its own captures. For example, if `f.bind(a, 1)`
is bound again with `b, 2`, calling that result with `3` invokes `f` with receiver
`a` and arguments `[1, 2, 3]`. An arrow still uses its own lexical receiver.
The ordinary receiver and argument evaluation order at the call site is inherited.
The target's completion and effects pass through without alteration.

Construct on a wrapper without Construct throws TypeError after inherited operand
evaluation, before reading bound arguments, a prototype property, or invoking the target.
Construct ignores the bound receiver. Prepend bound arguments as for Call and delegate
to the immediate target's Construct. The internal construct path carries callee and
newTarget separately. An ordinary `new F(...)` supplies `F` as initial newTarget.
At each wrapper layer, if newTarget is that wrapper's identity, replace it with the
immediate target, otherwise forward it unchanged. At the terminal constructor use
the resulting newTarget in the inherited construction rules. In the admitted ordinary
source path the chain of substitutions gives the terminal target, so use its current
prototype and the inherited target-realm fallback and object-return behavior.
Delegation itself reads no wrapper `prototype` property.
If another admitted operation supplies a distinct newTarget, any necessary prototype
lookup follows the terminal constructor's rules for that newTarget.
Use existing native constructor dispatch and its target-specific semantics.
The internal forwarding rule introduces no new source syntax or public construction
entry point.

InstanceofOperator retains the normal Symbol.hasInstance lookup on the right operand.
If that invokes the intrinsic Function.prototype algorithm, or uses its ordinary
fallback, the bound case runs before the primitive-left shortcut. Perform
InstanceofOperator on the immediate target with the same left operand. This does a new
Symbol.hasInstance lookup on that target and preserves guest callbacks, return-value
coercion and exceptions. An explicit method on the wrapper still takes precedence.
Check bounded delegation and use the target capture alone. Adding an own
`prototype` to a wrapper never changes this ordinary bound-instance path.

A bound function is a callable in every existing consumer, including callback jobs,
iterators and accessor descriptors. Its stored constructibility participates in ordinary
Construct and all existing constructor predicates, including Promise species validation.
Resolve its GetFunctionRealm and callable-home queries by following the target chain
with existing terminal target rules and fallback.
Calls use the existing target home and captured capabilities. Bound dispatch has no
independent compartment admission, artifact authority or ambient endowment.
A captured object receiver cannot change the target's home. A captured endowment
retains its identity and authorization checks, using the inherited staged-effect path.
A wrapper around an ambient native retains the current compartment and cannot select
a different evaluator. The authorized receiver of a compartment operation still
determines that operation's scope.

## Point records and bounds

All integers are unsigned big-endian. The existing Heap object metadata key
`01 || object-id:u64` has the exact two-byte record `0f || constructible:u8`.
The last byte is 0 or 1. This brand is callable and has ObjectKind Function.
Use the existing prototype override point to store the saved prototype, including
null, explicitly. Allow ordinary later prototype changes through that same path.
All remaining new keys are in Execution space, prefixed by ASCII
`script-bound-function/` and the wrapper object ID as u64.

| Key suffix after wrapper ID | Exact record |
| --- | --- |
| `00` | Bound argument count u32, then total encoded argument bytes u32 |
| `01` | One canonical Value for target |
| `02` | One canonical Value for receiver |
| `03` and index u32 | One canonical Value for the bound argument at that zero-based index |

Each Value point has the inherited 131,073-byte maximum.
Use existing profile-aware Value encodings. Store native names or assigned compact
selectors according to the existing canonical rules, and store callable endowments
using their authorized identity and tag. A target Value is a callable identity.
A target that is a heap object predates its wrapper, so require a strictly smaller
object ID. References in receiver and argument points use the ordinary Value and
authorization rules, including object aliasing and cycles through object properties.
Never use raw host references, executable bytes, language closures implemented in
Rust, or duplicated guest closure records for captures.

Cap bound argument count and the combined argument count at each forwarded call at
65,536, matching the inherited maximum array-like argument collection.
Cap encoded bound argument bytes per wrapper and across the active delegation
chain at 8,388,608. The byte cap bounds capture materialization independently of the
number of maximum-width Values, and leaves the full count available for short
arguments. Incoming arguments still obey the admitting caller's existing limits.
Check counts and byte sizes with checked addition before reserve, copy or argument
point reads for that layer. A zero-count header has zero encoded argument bytes.
For positive counts the header claims at least one byte per argument and at most
count times the maximum Value size, within the aggregate cap. A header outside its
per-wrapper bounds is invalid persisted state. A valid chain exceeding the combined limits stops for resources.
Check actual canonical argument widths against the claim when loading the arguments,
with checked running sums and a failure before retaining a value that exceeds the claim.

Inspect a wrapper's brand for callability, constructibility and ordinary reflection
without fetching its capture points. Read only the target capture for home and instanceof
delegation. For each delegated Call or Construct, read and validate the header exactly
once, even when its count is zero.
Call reads the innermost receiver point exactly once and skips every intermediate
receiver point. Construct reads no receiver point. Read each argument by its bounded
point key exactly once.
Use per-layer lists or an equivalent linear assembly strategy so rebinding cannot
multiply copies of a previously assembled prefix.
Use the inherited maximum call depth of 64 for bound dispatch, including delegated
operations which might otherwise loop through native frames. Preserve existing
callee depth charges and reject a failed depth reservation before reading capture
points at that layer. Keep all wrapper depth reservations live through terminal Call,
Construct or delegated target use and through any guest or native callbacks reached
during that operation. This includes reentry through a target's Symbol.hasInstance
handler. Release them on completion or abrupt exit. An iterative implementation must
hold the same reservations as the corresponding nested operations.

Validate new records on demand using expected brand, key, record length, header
bounds and Value encodings. A missing required point, malformed or dangling
admitted reference, disallowed native identity, or violated target-order invariant
uses the inherited invalid persisted state outcome. On target use, verify current
target callability and agreement of the stored Construct bit with its internal
constructibility by brand. At dependent use of a captured ByteOut Value as target,
receiver or argument, validate its exact identity and tag against the inherited
endowment enrollment. Resolve its registered home through the enrollment and validate
the compartment and its global using the existing home checks before that Value
participates in dispatch. Use the enrolled home and retain the normal native invocation
checks. An unused receiver stays unread and unchecked during Call or Construct.
Full logical image validation also rejects orphan headers, captures outside the
recorded argument range, missing receiver or target, mismatched total byte
counts, and any new record or tag in a predecessor profile.
Treat target, receiver and argument references as ordinary persistent reachability
edges, along with the explicit prototype and ordinary own descriptors.
A cold reopen uses bounded lazy point access. It needs neither a full capture
scan nor an unrelated artifact read. Explicit logical image validation can scan
the supplied image and checks every new record and its referenced identities.

## Schedule 13 debits

Use the existing native-call debit and inherited charges for property lookup,
accessor calls, ordinary construction, native invocation and effects.
After callability and capture quota checks, pay one credit before reading the
target internal prototype and one before the own-length presence probe. Apply
the usual Get charges for the length and name reads, in their semantic order.
Check the resulting name against the 65,536 UTF-16-unit String limit, then pay
ceil(result name units / 64) before constructing it.
Pay one credit before allocating the wrapper and one each before staging its
prototype, length, name and each Execution point (header, target, receiver and
each argument). For every staged capture String pay an additional
ceil(UTF-16 units / 64) before writing. The point debit includes fixed metadata,
index changes and bounded canonical encoding work for its non-String fields.

Pay one credit before reading the brand and target for each delegated wrapper
layer after reserving its depth. This covers the immediate target identity check
and delegation. For Call or Construct, pay one additional credit before the header
read at every delegated layer, including a zero-count layer, and one before each
argument read. For Call, pay one before reading the innermost receiver. Intermediate
receivers and all Construct receiver points incur zero reads and zero debits.
The debit for a capture includes its bounded Value and native enrollment validation. For each String receiver or argument read, pay
ceil(UTF-16 units / 64) before retaining it in the call assembly.
Pay one credit per final assembled argument before constructing a combined
argument vector when the captures are nonempty. Reuse caller arguments directly
when no bound arguments exist. Guest getters, body code and terminal dispatch
pay their inherited charges. No guest charge depends on the storage backend,
physical memory copies, or CPU representation of the capture list.
Resource stops and failed debits follow the same delivery savepoint as all
other state and staged effects. Retry starts from the committed frontier.

## Acceptance

- Check strict bound undefined, null, primitives and object identity. Check call,
  apply, nested binding and an arrow's lexical receiver. Check native, ordinary
  and async function targets and native Promise callback registration. Exercise
  bound Array construction, bound ordinary constructor replacement returns,
  target prototype mutation after binding, explicit wrapper prototype mutation
  and TypeError constructing a bound arrow or nonconstructible native.
- Verify typeof reports `"function"` on a bound callable. Borrow the settled native
  Function.prototype.toString and require `"function () { [native code] }"`.
  Apply native harden and check own metadata and prototype integrity, no private capture
  traversal, and unchanged callability, captured identity and invocation results.
- Probe descriptor order and flags, own versus inherited length, getter receiver,
  getter ordering and throw propagation. Cover NaN, infinities, fractional and
  non-Number length, a 2^54 length reduced by three, and UTF-16 names including
  lone surrogates. Check positive zero and the trailing space for a missing name.
- Exercise target and wrapper Symbol.hasInstance methods, including a target method
  called for a primitive left operand. Use a persisted closure and a callable
  endowment across compartments, observing enrolled homes and staged effects. Corrupt the
  enrollment for a captured ByteOut in each used slot and require an invalid persisted
  state before terminal dispatch. Exercise depth exhaustion and unwind with a reentrant
  target Symbol.hasInstance callback and with reentry through ordinary guest and native
  calls. Check that reentry counts the still-live wrapper reservations.
- Compare native budgets for a terminal native call and the same call through one wrapper
  with zero bound arguments and undefined bound receiver, after setup and equal caller
  work. The bound dispatch costs three additional credits for target, zero-count header
  and receiver. At its exact budget it succeeds. With one credit fewer it stops before
  the final unpaid operation, with effects rolled back. Compare an analogous pair of
  native constructions. The wrapper adds two credits for target and header and never
  reads or charges for the receiver.
- Use the actual native compiler, artifact verifier and VM. On Memory and SQLite,
  publish a named root containing wrappers, checkpoint and reopen without source
  compilation. Verify identity, captures, calls, construction, observable effects
  and fuel against uninterrupted execution. Trace point reads for metadata,
  instanceof, constructor predicates and calls with increasing capture counts,
  oversized records, corrupt headers and skipped intermediate receiver points.
  Inject interruption at creation and dispatch, check atomic rollback and retry.
  Exercise native/browser logical transfer and deterministic replay with the same
  portable record format when the browser target admits profile 13.
- Run the unchanged strict-applicable cases under pinned
  [Function.prototype.bind Test262][test-bind], including the focused strict
  receiver, arguments, length, name and construction paths where the case's
  dependencies are admitted. Use focused Script vectors for
  `Function.prototype.call.bind(Object.prototype.hasOwnProperty)` and the
  uncurried TypedArray byteLength getter. Keep separate the independent intrinsic
  and harness dependencies listed in [reflection keys](script-reflection-keys.md).
  Report the first official harness failure from unchanged sources and retain the
  strict release denominator under the established Test262 policy.

[bind]: https://262.ecma-international.org/16.0/#sec-function.prototype.bind
[exotic]: https://262.ecma-international.org/16.0/#sec-bound-function-exotic-objects
[instance]: https://262.ecma-international.org/16.0/#sec-ordinaryhasinstance
[function-realm]: https://262.ecma-international.org/16.0/#sec-getfunctionrealm
[test-bind]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735/test/built-ins/Function/prototype/bind
