---
id: script-derived-classes
kind: registry
target: rust
depends: [derived-classes, derived-classes-profile, script-classes, script-base-class-abi, script-new-target, script-wire-evolution, heap-point-records, checkpoint-store, fuel]
affects: [DERIVEDCLASS-HERITAGE-1, DERIVEDCLASS-SUPER-1, DERIVEDCLASS-RECEIVER-1, DERIVEDCLASS-NATIVE-1, DERIVEDCLASS-VERIFY-1, DERIVEDCLASS-RECOVER-1, DERIVEDCLASS-COMPAT-1, DERIVEDCLASS-METER-1, LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, METER-SCHEDULE-1, STORE-COMPATIBILITY-1]
---

# Public derived class semantics

## Script profile

| Profile | Wire | Goal | Checkpoint | Script schedule | Realm manifest |
| --- | --- | --- | --- | --- | --- |
| 34, DerivedClasses34 | 2 | 1 | `34` | `pigiron-script-work-34` | `locked-realm-bootstrap-v15` |
| 34 with retained delivery | 2 | 1 | `34+consumer-invoke-1` | `pigiron-script-work-34+consumer-invoke-1` | `locked-realm-bootstrap-v15` |

The 12 bytes after the wire magic are `02 00 22 00 01 00 00 00 00 00 00 00`.
Admission, restart and transfer require exact row selection
before decoding body sections or heap points.
Keep the predecessor artifact and checkpoint formats, grants, schedules and
outcomes independently valid under their existing rows.
Use the [ABI registry](script-derived-class-abi.md) for function roles, private
operands, point layouts, and numerical debits before emitting profile 34 artifacts.
The [native qualification record](derived-classes-test262.md) covers the implemented
profile, official Test262 outcomes and cold SQLite restore.

## Grammar and definition

Admit ClassDeclaration and ClassExpression with a ClassHeritage whose
LeftHandSideExpression and public elements are independently admitted.
Keep separate gates on fields, static blocks, private names, async generators,
runtime compilation, public reflective construction and other release work.
Apply exact class early errors before execution, including wholly unreachable code.
Permit a direct SuperCall in the formals or body of the explicit derived constructor,
and in the formals or body of arrows lexically inheriting that context.
A nested non-arrow, including a method body, starts a fresh context.
A nested class heritage or computed member key evaluates in the surrounding
context, while the method it defines has its own.
Base constructors, ordinary nested functions, ordinary methods, and the Script
context reject an otherwise unowned direct SuperCall as a parse SyntaxError.
`super` property access uses the existing method-context rules independently.

Enter the named class's immutable inner lexical binding, initially uninitialized,
before evaluating its heritage.
Evaluate heritage and GetValue exactly once, before constructing the class objects
or running any computed key.
For null, use null as the parent of the instance prototype and the Realm's
Function.prototype as the parent of the constructor.
A missing heritage clause retains its base role and Object.prototype instance parent.
Otherwise check IsConstructor first, perform exactly one ordinary `prototype` Get
on that value with the superclass as receiver, and require an Object or null result.
A bound superclass does not supply an implicit `prototype` property from its target.
Reject an invalid heritage with TypeError and propagate abrupt completion from
evaluation or property access before touching any computed key.
A constructible native whose direct construction always throws can still be a legal
heritage value if its prototype is valid.

Create the constructor and instance prototype with the selected parents and the
existing class descriptors, name and length.
A default derived constructor has length zero.
The explicit constructor's method home is the newly created instance prototype.
Preserve class-name TDZ through computed keys, methods' homes, descriptor conflict
handling, and initialization of the surviving declaration binding only after success.
Both superclass links are live ordinary prototypes.
Either link can be changed independently after definition within the existing
prototype and integrity rules.

## Construction and receiver

An ordinary call of either derived role throws before evaluating formals or a body.
An explicit derived constructor starts with a fresh uninitialized receiver binding
and an authenticated effective new target before formal evaluation.
It does not allocate an ordinary receiver.
Read the binding at each evaluation of `this` and before evaluation of a computed
`super` property key, throwing ReferenceError while uninitialized.
Arrows created before binding may be called after binding and use that same
receiver, including arrows created by another arrow or from a parameter default.
Arrows requiring only `new.target` do not read the receiver.
Different invocations never share a binding.

For SuperCall load the effective target and snapshot the current internal
prototype of the active constructor before evaluating arguments.
This uses the active function identity, separate from the effective new target and
from the home used by super property access.
Evaluate the arguments once left to right, with the existing spread rules and
limits, then require the captured superclass to be a constructor.
Use profile 33 construction dispatch to forward the arguments and effective target.
At a bound hop substitute its target only when the effective target is the current
bound function.
After successful construction, bind the result exactly once and return it as the
SuperCall expression value.
Test for a duplicate bind after the superclass's successful return, so its effects
or abrupt completion retain priority over a duplicate-binding ReferenceError.
If superclass construction throws, keep the prior binding state.
A nested SuperCall while evaluating arguments or running the superclass may have
already initialized the shared binding.
Read its current state at BindThisValue.
The instance-element step is empty for this slice.

For the default derived constructor resolve its current superclass and require a
constructor.
Construct with the given target and the already evaluated actual argument list.
The synthetic path uses no formal rest array, Array iterator, spread or guest body.
For `extends null` the initial superclass is the nonconstructible Function.prototype,
so an unchanged default path throws TypeError.
An explicit `extends null` constructor can complete with an object before any bind.

Process constructor returns after the inherited catch, finally and IteratorClose
machinery resolves the body's actual completion.
An object return, including a function or admitted native object, wins even if
the receiver is uninitialized.
An explicit non-undefined primitive return throws TypeError.
Undefined or falling through reads the binding and therefore throws ReferenceError
if still uninitialized.
A guest throw propagates directly.
An already initialized receiver remains visible to its escaped arrows when the
constructor returns a replacement object.
An uninitialized receiver remains uninitialized after replacement or a caught throw
and can still be initialized by an escaped arrow's later successful SuperCall.

## Native distinct targets

Authenticate both constructor roles at entry and use the constructor's actual
algorithm with the supplied target.
Where required by that algorithm, do one ordinary target `prototype` Get at its
specified point and choose its Object result or the constructor-specific fallback
intrinsic in the target's Realm.
Use inherited Realm and compartment identity rules.
Treat a null or primitive allocation prototype result as fallback.
Class heritage accepts null as the actual prototype parent.
Retain the same-target native paths and their predecessor tariffs.
Preserve allocation brands and slots, internal element/byte/entry/reaction state
and normal key, integrity, and prototype behavior across restart.

| Constructor family | Distinct-target requirement |
| --- | --- |
| Object | Allocate a fresh ordinary object with target-derived prototype before inspecting the payload semantically. Ignore an object or primitive payload in this branch. |
| Array | Resolve allocation prototype before validating a single numeric length. Allocate an Array with its intrinsic index and length semantics. |
| Boolean, Number, String | Convert at the family-specific point before allocating the boxed brand with target-derived prototype. Preserve String's indexed properties. |
| Error and admitted subclasses, AggregateError | Allocate from the specific fallback before message/options processing, with inherited message, cause and AggregateError iterable handling in order. Preserve error identity/brand. |
| Map and Set | Allocate the branded collection with the target-derived prototype before resolving the live adder and opening a supported iterator. Inherit adder receiver, iterator closing and independent collection gates. |
| Promise | Validate the executor first, allocate the actual Promise with target-derived prototype, then invoke the executor with the inherited resolving pair and settlement rules. |
| ArrayBuffer and Uint8Array | Preserve overload-specific ordering of prototype Get, numeric conversion, view or backing allocation and iterable handling. Preserve the branded buffer or view and its backing relationship. |
| Symbol | Permit its constructor role in heritage. Construction throws TypeError. |
| Iterator | Reject same-target construction. Allow distinct-target construction as an ordinary object with the selected prototype and Iterator.prototype fallback. |
| Compartment | For a distinct target, select the allocation prototype before inspecting the endowment bag. Fall back to Object.prototype in the target Realm and preserve the existing compartment brand, isolated globals and endowment rules. |
| Other admitted constructible identities | Inventory every reachable identity, including admitted constructor roles implemented as heap objects. Qualify its own distinct-target algorithm or its prescribed rejection before enabling the row. |

Check IsConstructor independently of whether the body succeeds, including abstract
and disabled construction roles already represented by the governing manifest.
Do not grant authority from a public prototype, an existing function identifier,
or an inherited native method.
Any separate native activity already gated by the predecessor retains its own
disposition. The row grants no dynamic compilation.
Ordinary same-target Compartment construction uses the shared
Compartment.prototype. Distinct-target dispatch retains the existing construction
and separately authorized evaluation capabilities.
The prototype behavior follows from
[the pinned Compartment constructor](../upstream/ses-compartment-construction.md)
and [ordinary Construct](../upstream/ecma262-class-construct.md).
A post-construction prototype rewrite cannot implement the prototype-sensitive
algorithm, because guest accessors, adders, executors or conversion hooks can
observe prior stages and the result may be a preexisting object.

## Verification, recovery and work

Require distinct verified roles for explicit and synthetic default derived
constructors, and exact role-to-formation-site correspondence.
Prove the lexical owner of direct SuperCalls and receiver reads, including
transitive arrow creation and uses in formals or key expressions.
Class heritage and argument evaluation need sufficient private control proofs
to retain the correct scope, stage and captured superclass without guest
access to those operands.
Require consistent state at all branch merges and suspension/handler entries.
Reject forged creation sites, captures, builder stages, or escape of private
operands in dead code as well as reachable code.

Retain the actual scope and stage for a suspended class definition, including
heritage evaluation before any class objects exist and computed keys after the
prototype pair has been established.
Before formation, restore the uninitialized named binding, when present,
without a constructor or completed members.
After formation, restore the already allocated constructor and prototype.
In each stage continue from the recorded instruction boundary with the same scope.
Never repeat completed heritage evaluation, property access, key evaluation or
member installation. Unwind the private formation state on guest abrupt
completion and preserve the normal observable effects of code already executed.

Persist one shared receiver binding per activation when captured.
Record its uninitialized or initialized status unambiguously and retain the
authenticated active constructor, effective new target and receiver as needed
by all surviving arrows and their continuations.
A later bind updates the shared durable identity exactly once across all aliases.
Explicit transfer validates every owner and reference and rejects extraneous,
dangling, wrong-role or wrong-artifact points and contradictory stage or state.
Resume validates only selected state under inherited point, byte, depth and
quota limits without scanning unrelated closures or checkpoints.

Retain guest effects and queued work through normal completion and caught
exceptions, including Promise executor and iterator interactions.
On engine, fuel, resource or storage failure, use inherited delivery rollback,
including receiver state, pending continuations, newly allocated objects and
provisional results or effects.
A committed initialized receiver is visible after reopening and can no longer
be rebound. An uncertain publication is resolved under the existing exact
head and settlement protocol before deciding whether to retry.
Retries neither repeat settled inputs nor corrupt earlier quiescent deliveries.

Debit before class formation, role or prototype traversal, capture creation and
validation, receiver load or bind, and each dispatch or storage operation.
Charge arguments, prototype walk, native work and durable references by the
governing schedule and enforce bounded construction depth.
The ABI companion must fix exact work numbers, tariff composition and encoding
before implementation, including successful, abrupt and one-short fuel cases.
