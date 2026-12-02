---
id: script-generators
kind: registry
target: rust
depends: [script-aggregate-error, language, realm, heap, aot, meter, turn, test262, intrinsic-manifest-v13, script-object-methods, script-for-of, script-binding-patterns, script-spread, script-for-in, script-async, ecma262-generators, ecma262-generator-objects, ecma262-generatorfunction-objects]
affects: [LANG-PROFILE-1, LANG-BINDINGS-1, LANG-OBJECTS-1, LANG-COMPLETION-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, AOT-FORMAT-1, STORE-COMPATIBILITY-1, REALM-DETERMINISM-1, INTRINSIC-ID-1, INTRINSIC-SHAPE-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, TURN-QUIESCENCE-1, TURN-REPLAY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Persistent synchronous generators

## Profile and authority

Select profile 28, wire 1, Script goal 1, feature mask `0x0fffffff`,
checkpoint format 28, work schedule `pigiron-script-work-28`, and
`locked-realm-bootstrap-v13`. The artifact profile and mask fields are
`1c 00` and `ff ff ff 0f` at offsets 10 and 16.
Inherit profile 27 except for the deltas here. Its consumer extension carries
forward as format `28+consumer-invoke-1`, with delivery schedule `pigiron-script-work-28+consumer-invoke-1`.
The consumer pin codec is inherited.
Select the whole tuple at fresh lineage creation, and use it for grants, artifacts,
reopen, publication and transfer. Earlier profiles retain their contracts.
Reject mixed tuples and implicit migration.

The source controls are [Generator Function Definitions][definitions],
[GeneratorFunction Objects][functions], [Generator Objects][objects] and
[Operations on Iterator Objects][iterators] from the pinned ECMAScript edition.
The frozen manifest and the persistence and resource contracts govern the embedding.
The profile admits ordinary synchronous generator declarations, expressions and
object literal methods in the inherited strict grammar.
Classes and their generator methods, async generators, modules, dynamic generator
compilation and unimplemented Iterator helper methods have separate release work.

[definitions]: https://262.ecma-international.org/16.0/#sec-generator-function-definitions
[functions]: https://262.ecma-international.org/16.0/#sec-generatorfunction-objects
[objects]: https://262.ecma-international.org/16.0/#sec-generator-objects
[iterators]: https://262.ecma-international.org/16.0/#sec-operations-on-iterator-objects

## Grammar, closure creation and invocation

Use the pinned grammar parameters, early errors and precedence. Generator parameters
enable the Yield grammar but reject contained YieldExpression. Adopt the inherited
strict parameter forms, conflicts, declared binding layout, limits and length rules.
A generator body enables Yield and disables Await. Nested functions use their own
grammar, including arrow restrictions and ordinary Await and Yield boundary rules.
Check the line terminator restriction between yield and its operand or star, and
apply the normal restricted-production and semicolon-insertion rules.
Outside the eligible body, strict reserved-word rules still apply.
A computed generator method key uses the surrounding grammar, and its parameters and
body use the generator method grammar. The no-LineTerminator condition applies before
the star or plain operand. A line terminator after the star is allowed. Keep the inherited computed key coercion,
home-object, receiver and super rules. Reject direct super calls in methods and
super references in standalone generators, subject to ECMAScript's nested-function
boundaries. Treat an object method named `__proto__` as a normal method definition.

Use the existing declaration instantiation and named-expression self environment.
An anonymous generator expression follows inherited NamedEvaluation, including
computed names, without introducing a self binding. Each closure is callable and
nonconstructible. It inherits GeneratorFunction.prototype. Following the pinned
ECMAScript generator creation steps, it defines its own `length`, then `name`,
then `prototype` in that order. The `length` and `name` use the inherited
descriptor form. The `prototype` property is writable, nonenumerable and
nonconfigurable.
The value is a fresh extensible ordinary object inheriting the shared
Generator.prototype, initially with no own keys. A method has the same property
and retains its exact defining object as its home. The home is independent of
the function's own prototype property and of the prototype selected for its result.
Bound calls use the inherited receiver and argument handling. Binding a generator
function does not make it constructible.
Ordinary `instanceof` uses the function's current public prototype.
A generator initially passes this check against its creating function.
Replacing that prototype can change the result for an existing instance, and a
primitive prototype makes the check on an object throw TypeError even when
generator creation with the same function uses the shared fallback.

Call performs strict receiver binding and FunctionDeclarationInstantiation in
the closure's home, including strict unmapped arguments where required, formal initializers,
iterator consumption, parameter
environment creation and hoisted body declarations. These effects occur on the
call, even if the result is never resumed. A guest error in instantiation escapes
directly. After instantiation perform ordinary Get of `prototype` on the actual
generator function, with that function as receiver. An object result becomes the
new generator's initial prototype. Every primitive, including null, takes the shared
Generator.prototype fallback. A Get failure escapes the call with no generator result.
Allocate a fresh extensible ordinary generator object with its source-generator
brand, selected prototype, no own keys, and a suspended-start activation.
A later change to a function's prototype property affects only subsequent creations.
The body starts on the first next operation. Reentry in an initializer can call
the generator function again and obtains an independent invocation.

## Resume and exit

The receiver's internal source-generator brand controls all three prototype methods,
including borrowed calls after prototype replacement. Prototypes, ordinary lookalikes,
and builtin iterator brands such as Array Iterator fail with TypeError.
A genuine executing generator also fails with TypeError, leaving its running activation
in place. A different generator may run synchronously on the same stack.
There is no method receiver coercion. Omitted arguments supply undefined and only the
first argument supplies the completion.

| Receiver state | next(v) | return(v) | throw(v) |
| --- | --- | --- | --- |
| Suspended start | Enter body, ignoring v | Become completed and return fresh result (v, true) | Become completed and throw v |
| Suspended yield | Resume with Normal(v) | Resume with Return(v) | Resume with Throw(v) |
| Completed | Fresh result (undefined, true) | Fresh result (v, true) | Throw v |

Resume validates the retained activation, installs it under the saved home authority,
and marks the generator executing before any resumed guest work, including delegate
accessors, calls, and iterator closing. Use the current delivery overlay, fuel and
stack limit. The execution is synchronous, with no promise, queue entry or wake event.
A plain yield evaluates its operand once, using undefined for the bare production.
It creates a fresh result (value, false), sets suspended-yield and returns directly
to the caller without unwinding the generator's handlers, iterators or scopes.
On resume, Normal becomes the value of yield and Return or Throw enters the
ordinary abrupt transfer at the saved yield site. Use exact guest value identity.
No suspension retains the caller stack, prior
fuel, runtime callback or prior delivery association.

Fallthrough or an uncaught Return ends in completed with a fresh result, done true
and undefined or the return value respectively. An uncaught guest Throw ends in
completed and throws the original value. Completion discards the execution state.
The state is permanent. Fresh result objects have the shared Object.prototype and
own writable, enumerable, configurable value and done keys, in that order.
They belong to the shared isolate realm. Mutating a prior fresh result has no effect
on the saved state.

The existing abrupt routing orders intervening finally regions, catch regions and
live iterator/statement intervals, including closes during an injected transfer.
A pending Return, Throw, Break, Continue or Normal from entry into finally survives
a yield there, with its original value or Empty and target. Normal completion of
finally reissues it. An escaping abrupt completion from finally replaces it.
A locally caught throw can leave an earlier pending completion intact.
A suspended yield inside a loop head retains precisely the reached private state.
Closing a generator through ordinary IteratorClose calls its return with zero
arguments, accepts an object result without consulting its done and value, and
can leave that generator suspended in finally. Any later direct resumption observes
that suspension. Engine failures escape the delivery, including when a guest catch,
finally or iterator close would handle or replace a guest throw.

## Delegation

Evaluate the operand and acquire its synchronous iterator record once.
Keep the original iterator object and its captured next Value. Its done bit stays
false for purposes of IteratorClose in this algorithm.
Begin dispatch with Normal(undefined), regardless of the value of any preceding
next on the outer generator. Each later resumption replaces the received completion.

| Received | Method resolution and call | When result.done is truthy |
| --- | --- | --- |
| Normal(v) | Call captured next on iterator with exactly one argument v | Return Get(result, "value") normally to the yield expression |
| Throw(v) | GetMethod(iterator, "throw"), then call on iterator with exactly one argument v if present | Return Get(result, "value") normally to the yield expression |
| Return(v) | GetMethod(iterator, "return"), then call on iterator with exactly one argument v if present | Inject Return(Get(result, "value")) at the delegation site |

For Throw with no throw method, perform IteratorClose with Normal(Empty). It
gets return and calls with zero arguments if present, requiring an object result.
If close succeeds, throw TypeError for the missing throw method. A failed close
propagates its failure. For Return with no return method, inject the original
Return(v) directly. GetMethod treats null and undefined as absent and rejects
other noncallable values. Throw and return lookups are live on every dispatch.

For each called method require an object before Get(result, "done") and ToBoolean.
For false done, expose the exact result object to the caller and keep the iterator
record for the next resumption. Do not read value, clone the result or synthesize
a replacement in this branch. For truthy done read value exactly once and apply the
table. If that read throws, inject Throw. Acquisition, lookup, call, object check
and done getter failures propagate at the delegation site and discard the delegate.
In this delegation algorithm, apply only the explicit close for the missing-throw branch; outer live consumers
unwind according to their own rules. In particular a false-done return result leaves
delegation suspended, and the next received completion determines the next method.

## Artifact and verifier

Reserve function flag `0x0400` in the existing little-endian u16 field. It is
incompatible with Async, Arrow, Getter, Setter and InheritsHome on the same record.
It may coexist with the existing ordinary Method flag, or the ordinary
standalone self flag under inherited rules, and with permitted formal metadata.
It is invalid on Script entry zero. Generator closures and methods use the
inherited creation opcodes and home checks. Method installation accepts only the
existing ordinary method role with this added callable kind.

| Opcode | Instruction | Immediate and control effect |
| --- | --- | --- |
| `6b` | GeneratorStart | None. End the declaration-instantiation prologue. Capture suspended-start, return the object to the caller, and let first next enter the immediately following instruction with the same activation state. |
| `6c` | Yield | None. Consume one ordinary operand. Suspend; Normal pushes one ordinary value at the immediately following instruction. Return and Throw route from the post-pop state. |
| `6d` | YieldDelegate | None. Consume one ordinary operand on first execution. Initial acquisition and dispatch, plus subsequent delegate resumes, end in suspension or take the Normal/Return/Throw continuation from the post-pop state. Normal pushes its value at the immediately following instruction. |

The compiler emits exactly one GeneratorStart per generator entry after the
ordinary declaration-instantiation prologue and before any body statement
evaluation. It emits Undefined before a bare Yield. Function-body normal exit
returns undefined even if a final expression has a statement completion.
The start prologue uses the inherited formal, binding and declaration setup
grammar and can complete by throwing. No guest completion can return a normal
result from the prologue without reaching GeneratorStart.

Decode and reject illegal placement and roles even in unreachable code.
Partition each generator at its unique start opcode. Ordinary entry and prologue
branches may target only the prologue and its corresponding start. Body branches
and protected-region edges stay strictly after start. No fallthrough from a body
instruction enters prologue. Require a reachable start and reachable body successor
from start, allowing prologue guest throws. The start state has the ordinary
instantiated body-entry lexical layout, zero operand and saved completion depths,
Empty current completion, and no live protected or private intervals.
All other function kinds reject these instructions. Predecessors reject the flag
and opcodes. Yield opcodes are body-only with a valid in-range successor.
Keep existing formal-flow, lexical, interval and protected-edge verification.

At each reachable site derive exact capture state and exact continuation relations
from the verifier. Use the post-pop role layout, including saved super-reference,
literal key, pattern, loop and expression roles. Verify the normal edge with one
ordinary result slot and both abrupt edges with the operand removed, including all
possible catch/finally transfers and iterator-close replacement by Throw. The
return path may escape the function. Saved state is a tuple of reachable correlated
paths, rather than a product of independent allowed values. Reject private values
in guest result positions. A delegate resumption is a private entry at the recorded
site that bypasses initial operand evaluation and iterator acquisition. Its cached
iterator record exists only on a delegated suspension. A bytecode jump to the
ordinary YieldDelegate instruction starts a fresh evaluation as verified, with its
ordinary operand present.

## Checkpoint records

Use the inherited one-byte Function object header `04` for a standalone
generator closure and one-byte method header `10` (hex) and home point for a
generator method. Neither owns an arrow receiver point or a compartment constructor
marker. Check this correspondence against the verified entry on logical import,
including closures with no live generator frame. The verified entry supplies the
generator function kind on dispatch.
Use the ordinary explicit prototype reference for the function's
GeneratorFunction.prototype link and for its fresh default prototype's
Generator.prototype link. Object header kind and closure flags must agree on
callability, constructibility, method role and home evidence. Constructibility
checks use the corresponding ordinary nonconstructible brands without executing
code or consulting the function's public prototype property.

A generator uses the normal object identity allocator and ordinary explicit
prototype and property records. Store the selected prototype explicitly, including the
shared fallback. At its Heap object key `01 + object identity`,
the content is exactly `1a ss`, with status byte `00` suspended-start, `01`
suspended-yield or `02` completed. Executing exists only in the active delivery
and can never appear in a checkpoint record. The committed frame is rooted by
reachability of its generator object through ordinary guest or runtime roots.
It has no separate queue, reaction, Promise continuation ID or public root.
An executing activation is rooted by the VM stack. Freeze and property integrity
operations do not alter this internal state. Reflection, property traversal,
descriptor copying and object spread have only the ordinary visible object
surface. No frame handle, suspended flag, verifier operand or delegation slot
appears as a guest property or a separately accessible capability.

In Execution space use ASCII `script-generator-` followed by the suffix below,
including its final slash, then the generator's nonzero u64 object identity.
For indexed records append a u32 slot index. All keys and fixed integer fields
here use big-endian, and Values retain the complete canonical point encoding.
Counts and indices count slots, not encoded bytes.

| Suffix | Record |
| --- | --- |
| `frame/` | 32-byte artifact digest, u32 function index, u32 function-relative suspension opcode byte offset, u64 callee closure, u64 home compartment, u64 authorized global, then nine u32 counts in indexed table order. Exactly 100 bytes. |
| `delegate/` | u32 length of iterator Value, that many bytes of its complete canonical object Value, then one complete canonical captured next Value. Present only for a suspended YieldDelegate. The done bit is implied false. |

The following indexed suffixes use the stated inherited **payload**, with the
generator key format above. Use identical limit, canonicality and slot semantics
to the corresponding async payload, replacing the verifier's Await origin with
the saved GeneratorStart, Yield or YieldDelegate.

| Indexed suffix and count order | Contents |
| --- | --- |
| `scope/` | Optional nonzero scope identity, outermost to innermost |
| `value/` | Receiver, optional current statement completion, operands bottom to top, then optional saved statement completions oldest first |
| `pending/` | Protected pending Completion Records in inherited order and encoding |
| `for-of/` | Live for-of records in inherited order and encoding |
| `for-in/` | Live for-in records in inherited order and encoding |
| `binding-iterator/` | Live binding-pattern iterator records in inherited order and encoding |
| `binding-reference/` | Live resolved binding records in inherited order and encoding |
| `spread/` | Live spread builder records in inherited order and encoding |
| `object-literal/` | Live object literal records in inherited order and encoding |

For the value count record the total including receiver and statement completion.
Derive operand and saved completion counts separately from the verifier, and reject
their mismatch or the overflow of either inherited limit before reading value points.
Use the inherited suspension upper bounds for values, scopes, operands, completions,
private slots and site-specific counts. For the delegate record the point limit is
four bytes plus twice the inherited continuation Value bound. Reject invalid lengths,
partial or trailing payloads and invalid reference kinds. The captured next may be any
canonical Value. Reuse the inherited [async frame], [for-of frame], [for-in frame],
[binding frame], [spread frame] and [literal frame] contracts for payloads and
retention. In-progress literal owner keys retain the existing shared prefix
`script-object-literal-owner/` and the target object ID. The inherited async
owner payload is unchanged. The generator payload is `01` followed by the
u64 generator object identity and u32 literal slot index, exactly 13 bytes.
A retained spread builder or for-in cursor uses owner tag `02` with the same
big-endian u64 identity and u32 slot fields as its inherited async owner tag
`01`. The tag appears at byte 5 in the spread header and at byte 4 in the
for-in cursor record. These owner tags identify separate domains even when
the numeric IDs coincide. Profile 27 and earlier reject tag `02`.
Check the matching owner domain, identity and slot on restore. A literal can
have only one owner at any time.

[async frame]: script-async.md#frame-and-root-records
[for-of frame]: script-for-of.md
[for-in frame]: script-for-in.md
[binding frame]: script-binding-patterns.md
[spread frame]: script-spread.md
[literal frame]: script-object-methods.md

A start or yield frame must match its status, verified opcode, reachable site
and exact saved layout. Verify content-addressed code and tuple before restoring,
including the actual closure's generator entry, home and capture prefix.
Check authorized global, function environment layout, scope identities, exact
private roles, pending Completion Records with correlated targets, and all
required reference kinds before resumed guest code. Obtain the home object for
a method through the closure and the existing validated home point.
Preserve effective this, retained super base and canonicalized key, environment
cells shared with closures, argument bindings, array holes and aliases.
Do not reevaluate previous work or re-coerce a saved key.
A start frame is checked even on return or throw before start, before its state is
discarded. Validate all required references in that path without executing guest code.
A completed object has no frame, indexed slots or delegate. Its explicit prototype and
ordinary properties remain independently accessible.

Before executing a resumed activation, remove its old frame, exact indexed records,
delegate and literal owner points in the current overlay. The executing brand and
the in-memory activation preclude observing temporarily removed state. A subsequent
suspension stages one replacement under the same generator identity. Completion
removes state even if it propagates a guest Throw. Each transition and all
dependent effects roll back on infrastructure, fuel or resource failure under the
existing delivery boundary. Retrying starts from the last committed snapshot.
Publish only at quiescence, with no executing generator. Resume itself creates no
syscall or effect record. Ordinary guest side effects and jobs initiated by
resumed code keep their inherited scheduling and publication rules.
An ordinary reopen does not enumerate generators. Use bounded point reads for the
selected receiver and selected frame. Explicit logical import/export validates the
object/frame relation, reference targets, generator-specific owner records and
absence of stray generator or frame points, including for completed objects.
Predecessor images reject these shapes.

The name-backed intrinsic reference encoding is `07 11` followed by the
exact UTF-8 canonical name in the selected manifest, with its existing bounds.
All six v13 additions use this form. There are no extra compact selectors.
Both Heap prototype records and ordinary Values resolve the same identities as
manifest property lookup. Reject the alias spellings
`GeneratorFunction.prototype.prototype` and `%GeneratorPrototype%` as serialized
names. Keep the earlier canonical compact selectors and reject alternate encodings
under their existing rules. No shared intrinsic consumes a dynamic allocation.

## Work and failure

Inherit profile 27 work for every retained operation, using the same logical
order and debit at cache hits. All three generator opcodes have the ordinary
instruction debit, including GeneratorStart on call. A resumed delegate dispatch
has the debit below rather than charging its opcode again. Guest calls, property
accesses (including prototype traversal), closure setup and fresh iterator result
allocation use their inherited paths and debits. Materializing the generator
function's default prototype and fresh generator object uses the inherited
ordinary object-allocation debit. Defining the writable prototype property
uses the inherited own-data-definition debit.

At a generator method entry, pay one local credit before brand and status access.
For a receiver with a frame, pay one further dispatch credit before reading the
frame or verifying its site. On capture, pay one local credit before writing the
header and any slot records. For restore or discard, validate the fixed header
and counts at the dispatch debit before processing slots. Read and validate each
slot in table order, increasing index, and only then stage deletion of the validated
frame and points. Capture uses that same order for point preparation.
Each fixed or optional slot costs one local credit plus the inherited string
surcharge for each present Value in record order. A delegate slot follows all
indexed slots and costs one local credit plus the iterator and next Value
surcharges in that order. Include the existing owner-point bookkeeping in its
literal slot debit. Reference validation and record housekeeping share the slot
debit. Frame sizing and point access use verifier bounds; there is no charge
proportional to unrelated suspended generators.

For each delegated dispatch, including the first after successful acquisition,
pay one local credit before selecting/computing its method. Charge acquisition,
GetMethod, Call, result object validation, done and value access and IteratorClose
using their inherited iterator and ordinary operation debits.
A single next, return or throw call can complete several successive yield*
expressions before yielding or exiting. Debit each dispatch, including when an
abrupt transfer reaches another delegation inside finally. Nested calls charge separately.
Paths without a frame use only the method entry credit and inherited observable
operations. A start-discard path pays restore and deletion but no guest body
instructions or capture. A debit precedes its work. Failure uses the engine channel
and rolls back the entire delivery, independently of cache or backend.

## Qualification

Use the [pinned Test262 qualification plan](generator-test262.md) and graph requirements for admission, values, completion, restart, cold reads,
manifest dispatch, accounting and native/browser parity. Exercise these boundary
scenarios against both live and reopened generators.

- An initializer logs or throws before any body step. A body declaration is hoisted
  before start. First next ignores its value. Return and throw before start
  complete without entering a try or running finally.
- Have a parameter initializer replace the function's prototype. The new instance
  inherits that replacement, even when it lacks next and Symbol.iterator.
  Resume it with a borrowed next. Replace the function's prototype again and
  compare instanceof before and after, including the primitive fallback case.
- Suspend in nested try/finally with a retained return, labelled transfer or
  original throw. Resume through a locally caught throw and through an escaping
  replacement. Verify value identity, targets, close order, and exactly-once effects.
- Suspend between computed-key evaluation and property definition, in an active
  pattern default, in a switch test, and with a partially evaluated super
  reference after changing the home object's prototype. Preserve all private roles
  and the original binding cells.
- Use getters on all delegate methods and result fields. Mutate next after
  acquisition. Return a false-done proxy-free ordinary object with a throwing
  value getter and verify identity and no value read. Then test truthy done,
  original exception propagation and missing throw with absent, invalid and
  throwing return. Verify the first next argument is present and undefined and
  the missing-throw close call has no arguments.
- Use next, return and throw reentrantly from a delegate callback, and interleave
  two generators including across compartments. Borrow methods onto wrong brands,
  change an actual generator's prototype and freeze it before resuming.
- Resume an inner generator from an outer delegate callback, mutate a shared
  captured cell, then exhaust fuel after the inner suspension. Retry the delivery
  from the preceding checkpoint and compare both generators' positions, the cell
  and the observable effects to an uninterrupted run.
- Exercise for-of early break, spread, array binding, Map/Set construction,
  Promise combinators and AggregateError with ordinary protocol hooks.
  A consumer close may leave a generator suspended in finally. Compare full
  guest effects and object identities, including results across logical transfer.
- Corrupt header, counts, opcode offsets, closure/global ownership, role slots,
  iterator references and literal owners. Reject before dependent guest work.
  Cross fuel exhaustion at each capture, dispatch and delegate slot boundary,
  and compare retry, snapshot, debits and effects across native and browser.

### Independently checkable units

The [manifest v13 node](../nodes/intrinsic-manifest-v13.md) is a self-contained
generated unit with an exact predecessor bridge, identity ordering, descriptors
and checkable lookup boundary.
Two further boundaries can be generated without guest execution or a store.

- A finite resume and delegation dispatcher takes a receiver classification,
  received completion, and symbolic replies to requested iterator protocol
  actions. Its output is the next action and state. Treat guest values and
  object handles as opaque tokens, so equality checks detect substitutions,
  cloning and dropped completion values. Check the complete state/input table,
  all three method branches and each protocol failure position. Check absence
  versus noncallability, the zero-argument close, done coercion as an explicit
  action, and passthrough of the original false-done result.
- A generator frame codec takes the status and verifier-derived site layout,
  and reads or writes the bounded frame header and indexed points without
  invoking guest operations. Check exact canonical bytes, paired slot bounds
  and role counts, signed zero and canonical ordinary Values, old tuple
  rejection, inconsistent status/site, and owner domains. Use a synthetic
  point reader to assert rejection before dependent reads and exact
  point sequences. VM integration still checks actual artifact authority and
  lexical layout, injects abrupt transfers and stages atomic publication.

Use independent oracle checks at these boundaries before trusting a generated
implementation. Native and browser integrations still require the vectors above.
