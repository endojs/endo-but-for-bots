---
id: script-native-errors
kind: registry
target: rust
depends: [language, realm, intrinsic-manifest-v12, script-set-composition, object-descriptors, heap, aot, meter, turn, test262, ecma262-native-errors]
affects: [LANG-PROFILE-1, INTRINSIC-SHAPE-1, REALM-DETERMINISM-1, HEAP-ROOTS-1, AOT-FORMAT-1, METER-SCHEDULE-1, METER-NATIVE-1, METER-BOUNDARY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Native Error construction and identity

This development profile uses the pinned ECMAScript 2025 [Error objects][error],
[NativeError constructors][native], [InstallErrorCause][cause] and
[Object.prototype.toString][tag] algorithms.
The [language contract](../nodes/language.md), [realm decision](../decisions/realm-capabilities.md)
and [intrinsic release inventory](intrinsic-release.md) require the standard Error family in
the release. A manifest declaration records shape and identity. The corresponding VM operation
must also execute.

[error]: https://262.ecma-international.org/16.0/#sec-error-objects
[native]: https://262.ecma-international.org/16.0/#sec-nativeerror-constructors
[cause]: https://262.ecma-international.org/16.0/#sec-installerrorcause
[tag]: https://262.ecma-international.org/16.0/#sec-object.prototype.tostring
[aggregate]: https://262.ecma-international.org/16.0/#sec-aggregate-error-constructor

## Profile and compatibility

| Profile | Wire | Goal | Required mask | Checkpoint | Work schedule | Manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Native Errors (26) | 1 | 1 | 67108863 | 26 | `pigiron-script-work-26` | `locked-realm-bootstrap-v12` |

Require exactly bits zero through twenty-five. Artifact header offsets 10 and 16 contain
`1a 00` and `ff ff ff 03`, respectively.
Inherit Set Composition (25) grammar, opcodes, framing, identities, and all debits except
where specified here. Keep the v12 manifest table and digest. Its canonical shapes, names
and roles already include the Error family.
Select this complete tuple at fresh lineage creation and enforce it for code verification,
grants, execution, checkpoint opening, publication and native/browser transfer.
The separately provisioned [consumer extension](consumer-message-delivery.md) uses
`26+consumer-invoke-1`, with Script work schedule `pigiron-script-work-26` and resolver
delivery schedule `pigiron-script-work-26+consumer-invoke-1`. Its pin codec is inherited.
Preserve prior tuple interpretation, descriptor semantics, dispatch and debits, including
the four older constructors' enumerable explicit message and ignored options.
Reject relabeling, mixed tuples and implicit migration.

## Development scope and release boundary

Activate direct call and construction for Error, EvalError and URIError. Apply the same
effective newTarget, message and options rules to the already callable and constructible TypeError, RangeError,
ReferenceError and SyntaxError. Aliases and already-admitted bound calls and construction
use the same native entry. Continue using the existing Error.prototype.toString identity
and qualify its behavior independently of the constructor changes.

The frozen constructor and prototype chains apply immediately.
The profile adds no public Reflect.construct, class syntax, general eval or stack support.
Standard guest-defined class extension and distinct newTarget supplied by
Reflect.construct are release requirements governed by the class and general construction
implementation. The internal native construct path in this profile accepts the effective newTarget explicitly
and implements ordinary prototype selection, so the future entry points can reuse it.
PigIron compartments in one isolate use the same shared intrinsic table.
The Error brand follows the resulting instance across prototype changes. A bound wrapper substitutes
its target when the wrapper is also newTarget under the existing bound construction rules.

The [AggregateError successor profile](script-aggregate-error.md) completes guest construction.
Its standard [constructor][aggregate]
performs prototype allocation, optional message conversion, cause installation, then
GetIterator and IteratorToList. It installs a fresh Array of the yielded values as its own
non-enumerable, writable, configurable errors data property. Preserve iterator side effects,
objects and abrupt completions in their specified order. Use the exact IteratorToList
algorithm, including its propagation of step failures. An array-only or Array.from shortcut
would give the wrong results for other iterables and observable iterator overrides.
In profile 26, its call and construction retain the inherited development disposition.
Promise.any and any other engine AggregateError producer have their own
algorithm and construction order. No stack or host data is needed for any of these milestones.

## Guest operations and identity

Direct call takes the active intrinsic as newTarget. The ordinary construct entry starts with the actual callee as newTarget unless the
internal caller supplies a distinct newTarget. At each bound layer, substitute its
target only when that layer is the current newTarget. A distinct newTarget survives
all other layers. Use the ultimate native constructor to select the Error kind.
Resolve Get(newTarget, "prototype") with the original newTarget as receiver before
allocating or accessing message or options. Use an Object result as the prototype,
otherwise use the active constructor's intrinsic default in newTarget's Realm.
Null, undefined and all other primitives take the fallback. A getter's abrupt completion
propagates immediately. The fixed intrinsics have an own data property for this lookup.
Each successful call or construct returns one fresh extensible ordinary object with the
Error brand and the selected prototype. In particular, the call receiver does not become the result.
Constructibility and prototype links are distinct from the Error brand. The intrinsic
prototype objects and ordinary objects inheriting them are unbranded. Object.prototype.toString
uses the Error brand as its built-in tag and applies the normal Symbol.toStringTag lookup.
Error.prototype.toString has generic Object receiver semantics and does not test the brand.

After selecting the prototype, allocate the instance before inspecting message or options.
For omitted or explicit undefined message, create no own message property.
Otherwise perform ToString with string hint, using ordinary guest coercions, and propagate
the exact abrupt value. Define an own writable, non-enumerable, configurable data property
named message. This definition does not invoke setters or ordinary assignment.
If options is an Object (including a function), use HasProperty(options, "cause").
When present, Get(options, "cause") with the original receiver, then define an own writable,
non-enumerable, configurable cause value without coercion. Inherited properties count.
An existing property whose Get returns undefined still creates the own property.
Primitive options are ignored without boxing or looking up cause. Omitted cause leaves no
own property. Callbacks happen in specification order: complete message conversion and
definition before checking cause, then invoke a cause accessor once. Later arguments have
only the caller's argument evaluation effects.

The generic Error.prototype.toString requires an Object receiver. Get name first, use
"Error" for undefined and otherwise perform ToString. Only then Get message, use the empty
string for undefined and otherwise perform ToString. Return message when name is empty,
name when message is empty, otherwise concatenate name, colon, space and message as UTF-16.
Symbol results in either conversion throw. Getter and conversion exceptions propagate
unchanged, and an earlier abrupt completion prevents later property accesses.

The constructor/prototype pair for each kind is canonical across compartments in an isolate,
including aliasing through globals, [[Prototype]], constructor descriptors and caught engine
exceptions. Error.prototype inherits Object.prototype. Each NativeError constructor inherits
Error and its prototype inherits Error.prototype. Engine-created TypeError, RangeError,
ReferenceError and SyntaxError keep their established kinds with no own default message.
An engine error is freshly materialized only when the existing abrupt-routing or Promise
rules need an object. It uses the fixed kind and shared prototype, with no guest constructor
call, newTarget lookup, message conversion or cause lookup. A preexisting guest thrown
object is preserved exactly wherever routing materializes a value.
Guest code can define an own stack or other property using ordinary descriptors. Guest
construction and engine exceptions expose no automatically created stack or host diagnostics.
The [prototype override decision](../decisions/prototype-overrides.md) continues to govern
strict assignment against frozen inherited descriptors. An instance initially lacking an own
message reads the frozen inherited empty string. Strict assignment to that inherited
nonwritable property (or the default inherited name or toString) throws TypeError and
creates no own property. A writable own message or cause installed by construction can be
assigned. Deleting that own message reveals the frozen inherited property again.
Explicit Object.defineProperty can shadow an inherited data property on an extensible
instance. The same ordinary rules apply to a guest-selected prototype, including inherited
accessor setters for later ordinary assignments. Constructor initialization bypasses them.

## Canonical encoding and dispatch

The object header is the complete record value at the Heap key `01` followed by
the object identity as u64 big-endian. The bytes in the last column below are in
that namespace. The Heap point-key prefixes `17` (dynamic-Symbol property) and
`18` (Set membership), Set and Set Iterator object headers `14` and `15`, and
the inherited Execution-space continuation codecs keep their existing meanings.
Value records nested in continuations or Set keys still encode an Error object as
`06` followed by its object identity. Dispatch by store space, record class and
position before interpreting any tag.

The existing four compact constructor/prototype Value encodings stay
`07 0f kk` and `07 10 kk`. The object header stays `08 kk`, where `kk`
is exactly one of the four established selectors.

| Error kind | Existing selector `kk` | Profile 26 object header bytes |
| --- | --- | --- |
| TypeError | `01` | `08 01` |
| ReferenceError | `02` | `08 02` |
| RangeError | `03` | `08 03` |
| SyntaxError | `04` | `08 04` |
| Error | — | `16` |
| EvalError | — | `17` |
| URIError | — | `18` |

Values for the three new constructors and prototypes remain exactly the existing
`07 11` followed by the UTF-8 bytes of the frozen manifest name. The six names are
`Error`, `Error.prototype`, `EvalError`, `EvalError.prototype`, `URIError` and
`URIError.prototype`. Keep historical name-backed alias decoding for older compact
intrinsics as currently accepted, canonicalizing to the older compact identity on
re-encoding and as map keys. There is no new compact constructor/prototype selector,
and `07 0f kk`, `07 10 kk` and `08 kk` reject all other `kk` values.
The new single-byte object headers reject trailing bytes and are valid only under
profile 26, including its consumer variant. This is an object schema extension,
separate from Value selectors. Check its profile at storage/execution boundaries
before locating prototype or property records. Earlier profiles can read the same
six existing manifest Value identities where their manifest already admits them.
They cannot decode or allocate the three new Error object headers or acquire their
new operations.

Route both intrinsic Value representations to the same profile-26 rules without
changing their identities. Carry distinct newTarget through legacy compact natives
as well as manifest-reference natives. Use the ordinary own descriptor codec and
the existing prototype override record for a non-default prototype. Omit that record
when the selected prototype equals the kind's intrinsic default. The override uses
the existing Heap key `07` followed by the object identity. An override to a
heap object uses a `06` reference. An override to a frozen intrinsic uses
`07 11` plus its manifest name, including when the intrinsic uses a compact
selector in ordinary Value records. An explicit null override written by a later
prototype mutation stores `01`. Store and trace the
prototype and descriptor Values by canonical references. Restore object ID, kind,
prototype and descriptors without new allocation, guest calls, coercions or recomputing
cause. The VM reads canonical manifest references rather than copying a prototype into
each compartment. Malformed or out of profile records fail the existing storage or
incompatible-format boundary and run no guest code.

## Work schedule

The preceding profiles keep their existing allocation and lookup debits. In profile 26:

1. Charge the inherited guest Call or Construct opcode and native entry work, including one
   native entry credit. Retain the bound-wrapper, depth and operand work before native
   entry; calling and constructing with matched operands have the same constructor-local work.
2. For the effective newTarget prototype Get, charge one credit per followed prototype edge,
   including an edge to terminal null on a miss. An own data descriptor costs zero dynamic
   credits. Charge any getter through ordinary Call. Fallback and comparing to the selected
   kind's canonical default add zero credits. A thrown getter prevents all later phases.
3. Debit one allocation credit before reserving the Error identity. For a non-default
   prototype, charge one additional credit before writing its override record.
4. A non-undefined message uses inherited ToPrimitive with string hint and ToString.
   Ordinary coercion lookups use their inherited lookup policy and invoke accessors and
   methods through the existing call and depth debits. String ToString copies cost
   ceil(length in UTF-16 units / 64); inherited canonical spellings of null, booleans and
   numbers add no conversion copy debit. Symbol conversion throws TypeError before any write.
   For the successful message definition, charge one before staging the descriptor plus
   ceil(stored UTF-16 units / 64). Conversion-copy and storage work are separate.
5. For an Object options value, HasProperty follows the metered prototype chain, with
   one credit per followed edge including terminal null after a miss. It invokes no
   accessor. When present, Get starts again from the original options receiver and pays
   the same edge schedule plus ordinary getter execution if applicable. Then debit one
   for the cause descriptor write, plus the same string storage surcharge if the value
   is a String. Cause values have no conversion debit. Primitive options do no lookup
   or write. The fixed literal property keys are included in the descriptor debit.
6. Returning the new object incurs no extra native work. Error.prototype.toString keeps
   its inherited native, lookup and conversion debits and adds its existing concatenation
   debit ceil(result UTF-16 units / 64) only when both converted strings are nonempty.
   Check the length limit before allocating the concatenation. A generic brand tag
   observation continues to use Object.prototype.toString accounting.

Apply inherited call-depth, prototype lookup, UTF-16 string, descriptor and
object-identity bounds. Each newTarget Get, cause HasProperty and cause Get starts
a separate bounded walk. A descriptor hit ends the walk without reading the next
edge. Prototype selection only reads the constructor's chain as needed for Get.
Use the selected object directly, with the inherited override reference checks.
Exhausting fuel or a resource rolls back the active delivery and is uncatchable.
Storage corruption follows the inherited group invalidation rules. A guest throw
enters the existing guest abrupt channel with already-performed guest effects.
An engine-created Error does not enter this schedule's constructor phases. Keep its
existing protected-region/Promise routing and allocation behavior (zero new native
construction credits). An unhandled typed runtime error may still reach the engine
boundary without materializing any object. An explicit throw of an existing Error
has only the inherited throw/routing cost.

For a Promise capability using one of the seven constructors, or a constructible wrapper
targeting one, the current NewPromiseCapability emulation passes the actual guest-visible
executor function object as message and no options. Perform the ordinary Error Construct
phases including newTarget and message coercion, then the inherited capability verification.
The executor is converted through normal coercion and is not invoked by the Error
constructor. If its conversion completes without invoking the executor indirectly, no
resolve/reject was captured, so the capability operation throws TypeError after
construction. If guest conversion invokes the executor or throws, retain the ordinary
resulting captures or abrupt value under the inherited rules. This path must never
replace the executor with a preformatted string or route through the earlier
CapabilityExecutor sentinel used by older schedules.

### Relative numerical vectors

The following are profile-26 constructor-local totals after operand preparation, excluding
the bytecode opcode, wrapper work, abrupt routing, and guest callback work. Count one
native entry credit in each row. Use a canonical newTarget with an own prototype unless
the row says otherwise. Run each row with exact credits and one short, testing the precise
failure phase independently of the eventual abrupt-routing cost. Compare equal cold and
warm totals and add callback/guest setup work when measuring whole scripts.

| Inputs at native entry | Local credits |
| --- | ---: |
| Omitted message and options; explicit undefined for both; primitive options | 2 |
| Empty string message, absent options | 3 |
| Null message, absent options | 4 |
| 65-unit string message, absent options | 7 |
| Symbol message, any options, through creation of the TypeError stop | 2 |
| Omitted message, own undefined or object cause | 3 |
| Omitted message, own 65-unit string cause | 5 |
| Omitted message, inherited cause on immediate parent, scalar value | 5 |
| Omitted message, own accessor returning undefined | 3 plus accessor |
| Omitted message, immediate inherited accessor returning undefined | 5 plus accessor |
| Omitted message, own accessor throwing | 2 plus accessor through the throw |
| Omitted message, ordinary empty options with Object.prototype parent | 4 |
| Omitted message, distinct newTarget with own primitive prototype data | 2 |
| Omitted message, distinct newTarget whose own getter returns a non-default object | 3 plus getter |
| Omitted message, distinct newTarget with immediate inherited object prototype property selecting non-default | 4 |
| Distinct newTarget with own throwing prototype getter | 1 plus getter through the throw |

For the Error.prototype.toString terminal native body, count one credit for native
entry and exclude any enclosing Function.prototype.call and callback execution.
Both defaulted fields or both explicit empty strings cost one credit. Own strings
"x" and "y" cost four credits, and a 65-unit name with a one-unit message costs six.
A Symbol name fails at one credit before message access. These totals assume no
guest accessors and use the inherited unmetered Get prototype walk for this method.

For the non-default prototype cases, compare exact stored override bytes and cold reopen.
Verify the Promise path as a delta on existing NewPromiseCapability: executor allocation
and validation retain their inherited one-credit debits, the Error constructor pays its
ordinary local credits and the observable executor ToString costs, and no extra
constructor call or separately preformatted argument is charged. With the frozen built-in Function.prototype.toString and its native spelling
(fewer than 64 UTF-16 units), charge eight credits from capability executor creation
through verification failure: one for executor setup, two for Error native entry and
allocation, one for the Function.prototype.toString native entry, one conversion-copy
credit, two message-write credits, and one verification credit. There is no cause
lookup, prototype edge or override in this default path. The outer Promise method,
species lookup, caller opcode and abrupt routing are outside that total.
Verify an engine-error materialization and explicit rethrow retain the predecessor's
debit vector.

## Conformance adapter

The adapter preserves the existing outcome and evaluation rules. Keep the typed abrupt
channel's engine-supplied type for an unmaterialized runtime error.
For a thrown guest Value under profile 26, classify only a heap object with a recognized
Error header. Read its own constructor descriptor. On absence, follow its effective prototype
chain through stored overrides and manifest defaults, stopping at null or at the
first constructor descriptor found. Read native manifest descriptors directly and
normalize name-backed compact aliases to canonical identities.
A data descriptor counts only if its value is one of the seven canonical intrinsic
constructor Values in this profile. Report the name of that visible constructor even if
it differs from the object's header kind. If absent, shadowed by a nonstandard value,
or hidden behind an accessor, report runtime throw with type null. Frozen default
chains still classify to their known kind. Do not run accessors, guest functions,
brand stringification or guest code during classification. Treat corrupt/cyclic/bounded
lookup failure using the adapter's infrastructure error path, without changing the
guest result. This host diagnostic uses the existing prototype-depth bound and
consumes no Script fuel. Leave historical adapters' classification untouched for predecessors.

A thrown TypeError whose prototype is explicitly set to null is a regression vector:
the predecessor inferred TypeError from the header, even though observable constructor
lookup is empty. A thrown TypeError with a data-valued own constructor set to TypeError
now classifies TypeError, because that is the visible canonical constructor. A constructor
set to RangeError classifies RangeError. An accessor or unrelated value is unclassified
without any accessor effect. A thrown primitive, Error.prototype or ordinary object
forged with the same constructor stays type null. This retains the adapter's Error
brand restriction while aligning its reported standard type with trusted data lookup.

## Resolved examples

- Under profile 26, a Heap object header with value `18` represents URIError.
  A valid Heap Set member key beginning with `18` still addresses a member record.
  A continuation slot holding this Error records the `06` reference. Reject the
  header value `18 00` in every profile and the header value `18` in profile 25.
  Reject `07 0f 05`, `07 10 05` and `08 05` even in profile 26.
- In an internal Construct test, call TypeError with a distinct newTarget whose
  prototype getter returns RangeError.prototype. The getter observes newTarget as
  its receiver. The result has header `08 01`, its override is the name-backed
  reference to RangeError.prototype, its built-in tag is Error and the throw
  classifier reports RangeError. If that getter returns null, the selected
  prototype is TypeError.prototype and the override is absent.
- Let message conversion install a cause getter on the options object's
  prototype. The event trace is prototype getter, message conversion, cause
  getter, and cause Get receives the original options object. A throw at either
  of the first two events prevents every later event. Catch a VM-generated
  TypeError inside the same test and observe no event from its materialization.
- For Error.prototype.toString, a 65,534-unit name plus a one-unit message
  exceeds the 65,536-unit string bound once the separator is included. Fail
  with `string-code-units` after both conversions and before the concatenation
  debit. Using a 65,533-unit name instead reaches the exact limit and pays
  the 1,024-credit concatenation debit.

## Evidence

Use the pinned Test262 runner selection for test/built-ins/Error/,
test/built-ins/NativeErrors/ and test/built-ins/AggregateError/. Track the AggregateError
group separately when judging the direct Error milestone. Keep class, distinct newTarget
and iterator dependencies explicit in body diagnostics and preserve the canonical
denominator, exclusions and statuses. Error.isError and SuppressedError are outside the
ES2025 feature set under the pinned selector. Do not change the upstream harness.
The [resolved harness hole](../holes/test262-prototype-overrides.md) explains the
sta.js failure. Two currently selected unimplemented Error stack accessor cases carry the
post-2025 error-stack-accessor feature tag and need selector ledger review independently
of constructor work. Preserve the historical counts and document any reclassification
under a separate selector digest. The unclassified AggregateError newtarget-proto-fallback
case is already marked for runtime-compilation applicability review. The staging
AggregateError compartment fixture is outside the prefix totals. Separately report
isolated raw guest vectors and unchanged upstream
bodies with manually reduced harness dependencies as diagnostics only.

The frozen profile-24 raw probes reproduce unimplemented Error, EvalError, URIError and
AggregateError entry points, enumerable TypeError message and ignored options. They
also confirm the default TypeError chain, basic generic Error.prototype.toString, and
its instance's Error tag. The adapter formerly reported TypeError for both the null
and RangeError.prototype override examples above. It reported null for an own
constructor data property pointing to TypeError.

The frozen profile-24 full report in `/private/tmp/pigiron-durable-set-native.etpbhrr7`
gives the following baseline. Its selector SHA-256 is
`3594405c754571ebd72482fe8395ebf17ff4bd5a6dae52f0a722e0af3ea00a1b` and corpus tree
SHA-256 is `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Re-run with the immediate profile-25 predecessor build and identical selector/corpus
before qualification, and count stack-feature rows separately once the selector ledger
records their proposal status.

| Prefix | All variants | Selected | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: |
| Error | 186 | 78 | 75 | 3 |
| NativeErrors | 188 | 88 | 88 | 0 |
| AggregateError | 50 | 23 | 23 | 0 |

The same frozen report contains 70 variants tagged `error-stack-accessor` across
the full corpus (35 source files, each with one strict and one sloppy variant).
All 35 sloppy variants were excluded as non-strict Script.
Two strict variants were excluded for host capabilities, 31 strict variants were
harness errors, and two strict variants were unimplemented. The unimplemented strict
rows were `test/built-ins/Error/prototype/stack/getter-no-error-data.js` and
`test/built-ins/Error/prototype/stack/getter-subclass.js`. The selected third
unimplemented Error row is `test/built-ins/Error/prototype/toString/invalid-receiver.js`.
The stack accessor proposal is outside ES2025. Record that classification for the
33 otherwise-selected strict cases in an independent selector revision, retaining
prior reports and already applicable exclusions. No production stack property follows
from selecting or reclassifying those tests.

Qualify construction directly for every included kind with and without new and via aliases
and a bound constructor. Observe distinct object identities by === and map key lookup.
Check exact prototype and constructor links in two compartments, including engine-generated
errors and explicit construction, and across reopen. Verify frozen manifest descriptors and
that fake prototype-chain descendants and intrinsic prototypes have no Error brand.
Change an Error instance's prototype explicitly and check that its built-in tag survives.
Check descriptor flags, own-key order, omitted/undefined vs empty/null/numeric messages,
read-only inherited assignment versus writable own and explicit property definition,
lone surrogates and Symbol conversion, cause inherited from a getter, own undefined cause,
receiver identity, primitive options, and an exact thrown object. Check string and
non-string cause retention, including an error referring to itself through a later ordinary
property. Check Error.prototype.toString on other objects, all default and empty cases,
each abrupt conversion branch, overridden @@toStringTag and primitive receivers.
Use observable events to check prototype getter before message conversion, message
conversion before cause access, and name conversion before message access. Exercise
distinct newTarget, prototype getter failure, inherited and non-object prototype
fallback through internal VM vectors while public Reflect.construct remains deferred.
Check bound wrappers with a misleading own prototype, multiple nested wrappers, and
an intercepted distinct newTarget in internal Construct tests. Include Promise
capability executor argument identity and message-conversion behavior and a
failed capability with missing captures. Compare name, message, properties, brands and identities
before and after native SQLite checkpoint reopen, including async rejection caught after a
later delivery. Include a hardened object and its reachable cause. Tight-budget and reopen
vectors compare publication state and ordinary guest effects and cover at least the native
release runtime and focused browser parity after native qualification.
