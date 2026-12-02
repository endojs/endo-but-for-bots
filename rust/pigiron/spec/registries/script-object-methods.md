---
id: script-object-methods
kind: registry
target: rust
depends: [script-object-rest-spread, script-arrows, script-async, script-bindings-and-operators, script-binding-patterns, script-bound-functions, heap-point-records, fuel, test262]
affects: [LANG-PROFILE-1, LANG-BINDINGS-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, LANG-ASYNC-1, LANG-COMPLETION-1, AOT-FORMAT-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-BOUNDARY-1, BROWSER-PARITY-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Computed property definitions and object methods

Use pinned ES2025 [Object Initializer][literal], [Method Definitions][methods],
[MakeMethod][make-method], [SetFunctionName][name], [SuperProperty][super],
[GetValue][get-value], [PutValue][put-value] and
[OrdinarySetWithOwnDescriptor][set-descriptor] and [TypedArray [[Set]]][typed-set].

| Script profile and artifact ABI | Wire version | Goal | Required feature mask | Checkpoint format | Work schedule | Intrinsic manifest |
| --- | --- | --- | --- | --- | --- | --- |
| Object Methods (16) | 1 | 1 | 65535 | 16 | `pigiron-script-work-16` | `locked-realm-bootstrap-v6` |

Require bits zero through fifteen. Inherit profile 15, including its protected object
literal roles, descriptors and continuation ownership. Keep older selectors,
encodings, admitted code and charges. Select profile 16 on a fresh group at its
administrative safe point. Match profile across artifact admission, checkpoint and
transfer. The tuple identifies the encodings and fuel schedule below.

## Source and evaluation

Admit NumericLiteral and computed PropertyName in data definitions, ordinary concise
methods, async concise methods, and getter and setter definitions in object literals.
Continue to admit StringLiteral and IdentifierName in those positions. A numeric name
is the ECMAScript ToString of its literal Value, independent of the token spelling.
Use admitted numeric syntax and domains. A BigInt literal name depends on the inherited
BigInt admission. A computed name evaluates its AssignmentExpression with In enabled
and the enclosing Yield and Await grammar parameters, completes GetValue, and performs
ToPropertyKey once before evaluating the value or creating the method.
Keep the exact String code units or Symbol identity. Spreads and all ordinary object
definitions interleave in source order on the same private literal target.

Use the actual MethodDefinition grammar to distinguish `get`, `set` and `async` used as
property names, contextual prefixes or shorthand. Respect the async method's no-LineTerminator
restriction. The method body's own contexts set Return and the applicable Yield and Await
parameters. Property-name evaluation remains in the surrounding context.
A getter has zero formals. A setter has one formal binding element with inherited
pattern and initializer admission and no rest. Enforce UniqueFormalParameters and
the strict binding, local directive and declaration-conflict rules in all method forms.
Parse and classify early errors throughout unreachable source and after cover refinement.
Do not classify an otherwise valid excluded form as a certified parse error.
Generator and async-generator methods require the adjacent generator grammar, iterator and
suspension work. Class methods, constructors, super calls and private names require the
class slice. Applicable standard cases retain their strict release disposition.

For every computed data definition, create an ordinary own writable, enumerable,
configurable data descriptor. A directly anonymous function, arrow or async definition
uses NamedEvaluation with the computed key, including the inherited parenthesized cases.
Named expressions and values obtained from an ordinary evaluation preserve their names.
For static property names use the same rule with the computed canonical spelling.
For all function names derive the actual String with SetFunctionName. A String key
is used verbatim. Use bracketed Symbol description when present, and the empty String
for a Symbol without a description. Add `get ` or `set ` for the respective accessor.
Read the internal Symbol description, without looking up or calling a guest property.
Apply existing UTF-16 width and function metadata limits before allocation.

Method definitions create a fresh closure at their point of evaluation.
Define ordinary and async method values as writable, enumerable, configurable own data
properties. Define getters and setters as enumerable, configurable own accessors.
When defining one half, preserve the existing opposite half only if the current own
descriptor is an accessor. With an absent or data descriptor the other half is undefined.
A subsequent ordinary data definition, method or spread can replace an accessor.
A subsequent accessor can replace a data definition. Redefinition preserves the own
key's insertion ordinal. These are own definitions without inherited setter invocation.
Only the uncomputed colon special form from profile 15 sets the literal's prototype.
A computed name, method or accessor named `__proto__` is an ordinary own definition.

## Callables and lexical home object

Assign [[HomeObject]] to the literal target at method creation.
The closure captures the surrounding lexical environment and compartment by the
existing rules. [[HomeObject]] is a separate immutable identity.
It does not become the function's internal prototype, calling receiver, realm,
compartment or authority. Moving a method through aliasing, copies, accessors
or descriptor operations preserves its original home and function identity.
Bind creates a fresh wrapper retaining the exact method target. Its eventual call
uses that method's original home and the bound receiver under ordinary bound
dispatch. The wrapper does not acquire an independent method home.

Ordinary methods and accessors use the existing shared Function.prototype.
Async methods use the existing shared AsyncFunction.prototype and ordinary async
result capability and rejection paths. All receive the incoming strict receiver
verbatim and use the existing formals and body instantiation, including a strict
unmapped arguments object. A getter receives zero arguments and a setter one when
invoked by property access. Borrowing or calling one directly follows normal Call.
There is no implicit self binding. Length is the inherited
ExpectedArgumentCount, including truncation at the first default or rest element.
Retain the usual configurable, nonenumerable, nonwritable name and length descriptors.

Methods and accessors are callable and nonconstructible and start without an own
`prototype` property. Construction evaluates arguments as usual and then throws
TypeError without a prototype Get, body entry or async result allocation.
Adding an own prototype later does not change constructibility. Keep inherited
`instanceof`, bind, typeof, harden, property reflection and Function.prototype
behavior. These operations use the common callable/nonconstructible brand and
do not open the method's lexical metadata unless needed by normal dispatch.

SuperProperty is permitted in a method's admitted formal initializers and body and
in lexically enclosed arrows through any number of arrow boundaries.
Each method starts a new super context. An ordinary nested function, including an
ordinary async function, starts a new this environment and receives no inherited
super context. A new nested method establishes its own home.
A computed name is evaluated in the context surrounding the method definition.
Reject bare super, a super call in an object method or its lexical arrow, and a
SuperProperty without the required lexical context at the relevant early-error
boundary. Existing optional chaining, direct eval and new.target admission is
independent.

An eligible arrow retains the enclosing method's home identity and the existing
lexical this. It obtains neither from the arrow's later receiver, nor from an
invocation of a copied or rebound method. A verifier-eligible arrow captures
the home even when only a descendant arrow uses it.

## Super references

Evaluate SuperProperty with the effective this from the lexical this environment.
For the bracket form evaluate its key expression and GetValue before reading the
home object's current internal prototype. For the dot form use the exact
IdentifierName string. Select the base once per reference after the key expression
and before ToPropertyKey. Keep the selected base, which may be null, and raw key
together with the reference's effective receiver. A subsequent reference can see
a changed home prototype. Changes after this reference is made do not replace its base.

For GetValue or PutValue, check/convert the selected base with ToObject first.
A null base throws TypeError before key coercion. If conversion is needed,
canonicalize the reference's key with ToPropertyKey at its first GetValue or PutValue.
For a read, start the ordinary internal Get at the saved base with effective this as
receiver. For a call, capture the same effective this and retrieved callee before
argument evaluation, through parentheses and spread. A getter sees that same receiver.
Calls, including bound calls or async methods, use the inherited invocation dispatch.

For simple assignment, form the reference before evaluating the RHS. Delay base
error and key conversion until PutValue, after the RHS completes.
Compound assignment and prefix/postfix updates perform GetValue first and retain
its canonical key and saved base for the write. An admitted logical assignment
uses that same GetValue reference, omitting the RHS and write on its short-circuit
path. For a loop's admitted simple assignment target form the reference at the
iteration assignment site, after a value has been yielded.
Where admitted arithmetic or update operations use intermediate conversion, apply
their ordinary numeric and result rules. For delete, form the reference and throw
ReferenceError without a base ToObject, key coercion or Delete. Its bracket key
expression has already run.

PutValue uses the base's admitted [[Set]] with effective this as receiver.
Reuse existing descriptor and prototype semantics with separate base and receiver.
An inherited accessor setter is called on that receiver even if it is primitive.
A missing setter or nonwritable data rejects. For a writable data descriptor or
the ordinary absent-descriptor default, a primitive receiver rejects. An object
receiver is checked for its own descriptor and extensibility according to
OrdinarySetWithOwnDescriptor. A writable own data descriptor is updated without
changing its other flags. An incompatible own accessor or readonly property rejects.
Absent receiver properties are created through that receiver's own DefineOwnProperty.
Honor admitted exotic internal methods and immutable native metadata.
For a Uint8Array base, apply its integer-indexed [[Set]] before ordinary fallback.
A canonical numeric key and a receiver identical to the base use the normal byte
element operation. With a separate receiver, an invalid integer index returns
true without a receiver property write, byte write or numeric conversion of the
assigned value. A valid index follows OrdinarySet with the indexed data descriptor
on the base and the separate receiver. In particular, a fresh ordinary receiver
gets its own ordinary data property, retaining the supplied Value without numeric
conversion or changes to the base's bytes.
A false internal Set result becomes strict TypeError. Preserve guest throws and effects.
No operation implicitly treats the home, base or receiver as the same identity.

ES2025 is the ordering authority here. V8 12.4 experiments with an effectful computed
key and changing home prototype selected the post-coercion base on a read and write,
coerced a key on a null-base read, and coerced a compound key again for the write.
The same V8 build coerced the assigned value for invalid canonical typed-array
indices with a separate receiver. Use the pinned algorithms for these
distinguishing probes. V8 agreed on
ordinary method home, name, strict receiver, accessor merging and delete behavior.

## Wire and verification

Use the existing u16 function flag word. Reserve bit 6 for Method, bits 7–8
for accessor subtype (0 ordinary, 1 getter, 2 setter), and bit 9 for an arrow
inheriting a method home. Preserve bits 0–5 for Async, explicit expression self,
Arrow, extended formals, parameter expressions and formal rest, in that order.
Accept method with optional Async for subtype 0 and without Async for getter/setter.
A method has neither Arrow nor explicit expression self. The lexically homed bit
requires Arrow and is exclusive of the method/accessor bits. A getter has zero
syntactic formals, a setter exactly one non-rest syntactic formal. Check the
inherited formal-layout metadata even for defaults with length zero.
Reject any new flag in earlier profiles, reserved subtype 3, and illegal combinations.
The Script entry remains flag zero.

Replace the profile 15 direct-item requirement for an object literal interval:
each interval must directly own at least one ObjectLiteralSpread (5d),
ObjectLiteralSetPrototype (5e), ObjectLiteralDefineComputed (61), or
ObjectLiteralMethod (63). Descendant items do not satisfy this condition.
The interval, its begin/end matching, at-most-one direct ProtoSetter, item
ownership and fixed instruction placement are checked across the complete decoded
stream, including dead code. No branch may bypass the opener or enter a different
literal owner, its End, or the second instruction of an inseparable pair.
Apply existing nested interval and protected-phase ingress restrictions. The following u32 immediates are little-endian. The table
describes only evaluation operands. Private roles cannot be named by guest code.

| Hex | Instruction | Immediate | Contract |
| --- | --- | --- | --- |
| 60 | ObjectLiteralKey | None | Consume one raw Value above the literal target and convert it to a typed pending PropertyKey. |
| 61 | ObjectLiteralDefineComputed | None | Consume the target's pending PropertyKey and one ordinary Value above it. Define the computed own data property and retain the target. |
| 62 | ObjectLiteralMakeNamed | Function index u32 | Read the current literal's pending PropertyKey and push a fresh directly anonymous callable named from it. Keep the key for the following computed data definition. |
| 63 | ObjectLiteralMethod | Function index u32 | Consume the pending PropertyKey, create a method from the indicated entry with this literal's target as home, and define the descriptor from the entry subtype. |
| 64 | SuperReference | Mode u8 | Consume one ordinary raw key and push a private pair of saved base and raw key, tied to this preparation site. Mode 0 prepares an expression reference. Mode 1 prepares a matching super loop-head reference. |
| 65 | SuperGet | Mode u8 | Mode 0 consumes pair and pushes result. Mode 1 consumes pair and pushes receiver then callee for a call. Mode 2 retains the pair with its canonical key and pushes the value. |
| 66 | SuperFinish | Mode u8 | Mode 0 consumes pair and replacement Value and performs Set, yielding the replacement. Mode 1 consumes pair and one ordinary result and leaves that result without Set. Mode 2 consumes pair and throws the delete ReferenceError. Mode 3 consumes the protected iteration yield and matching pair, performs Set and leaves no result. Mode 4 consumes pair, prior numeric result and replacement, performs Set and yields the prior result. |
| 67 | SuperHeadBegin | None | Protect the incoming yielded operand for a super member assignment head. Valid only as the first instruction of the successful yield edge of its owning for-in or for-of step. |

A static method key can be loaded as a canonical String constant before ObjectLiteralKey.
ObjectLiteralMakeNamed may instantiate a directly anonymous ordinary function,
async function, arrow or async arrow. Its target entry must be non-method, with
empty static name and no expression self. An arrow carrying lexical-home eligibility
obeys the same enclosing-method or homed-arrow check as an ordinary MakeFunction.
The next instruction must be the matching ObjectLiteralDefineComputed in the same
owner and must have no other ingress. Validate this adjacent pair in every decoded
interval, including dead code. Ordinary MakeFunction and hoist instructions cannot
create a method entry. Only ObjectLiteralMethod may create one.
Lexically homed arrows may be created only in methods or lexically homed arrows.
Check these creation edges and Super opcodes' containing function flags even in dead
code. Require all other combinations to conform to the ordinary arrow/closure rules.

Track private literal and pending key roles and Super pair identity and state in
operand dataflow. Each role has the inherited hard-floor protection against ordinary
stack reads, replacement or peeks. Authorized consumers can access only their matched
roles. Above an arbitrary protected prefix, use these exact bottom-to-top item
transitions, where T is the current literal target, K is its pending canonical
PropertyKey, V is an ordinary Value and F is the newly named function:

| Opcode | Exact input suffix | Exact normal output suffix |
| --- | --- | --- |
| 60 | T, V | T, K |
| 61 | T, K, V | T |
| 62 | T, K | T, K, F |
| 63 | T, K | T |

The suffix starts at the current literal's verified target position. Each pending K
records its literal owner and preparation site. No second key may be installed in
that literal before the first is consumed. Inherited static definitions, spread and
ProtoSetter require exactly T and one ordinary input, with no K. End requires only T
at its base and exposes it as an ordinary result. A normal item or End must not
strand K, F or another private result. Nested evaluation above a pending key preserves
the entire parent group. Check both owner and stack shape at every reachable join
and keep the fixed item ownership and ingress checks in dead code.

SuperGet mode 2 changes Raw to Canonical before its normal edge, retaining the same
reference identity. SuperFinish mode 1 requires Canonical. Mode 4 also requires
Canonical and the verified prior/replacement ordinary suffix. SuperFinish mode 2
requires Raw. A simple write consumes Raw and read-modify-write consumes Canonical.
Check operand access before outputs on every reachable instruction and exceptional
edge. Retire abandoned roles through ordinary unwinding, including Await rejection.
No role may escape into an ordinary Value result or property.

For a super assignment loop head, the step's successful yield edge goes directly
to SuperHeadBegin. No other ingress can create that head role. Protect the actual
yielded operand before evaluation of the bracket name or loading the dot name.
Tie the role to the active for-of or for-in acquire and step, its yielded operand
and saved completion slot, and the protected phase of the head. Follow the inherited
ForOfSetMember head contract (also reused by for-in) for the normal completion and
post-consume Throw paths. Only SuperReference mode 1 can prepare a mode-3 pair.
It requires this head's exact protected yield as the operand immediately below the
new pair. A nested reference
in the key expression uses mode 0 and never takes the head role, even if it occupies
the same stack positions. Only SuperFinish mode 3 may consume the matching
head-owned Raw pair and protected yield.
It requires the same active loop and yielded head, with the same protected
completion and operand ownership. On normal completion it leaves no head role,
pair or yielded operand and enters the rest of the yielded path. On a leaving
abrupt edge drop all departed roles and yield state before inherited loop/protected
cleanup, with iterator close following the enclosing consumer contract.
No branch can bypass head completion while retaining the role or enter the body
with a live head role. At Await the verifier also records any live head role and
its exact ordinary yield slot. Restore that slot and ownership using the inherited
loop and frame evidence, with no new record type. Require a String Value for a saved
for-in yield and an admitted ordinary Value for for-of.

## Durable homes and suspension

Use one new exact one-byte Heap metadata record `0x10` at the inherited object key for a
method closure. It denotes a callable, nonconstructible Function kind.
Async methods use the same brand. Keep arrow kind and Value tags unchanged.
Check the method brand ahead of other constructor classifiers, including the
compartment constructor marker. The method brand never confers native endowment
authority. Share the callable and constructor classification with inherited
bound-function, Promise and logical transfer consumers.
Use the existing closure artifact/home-compartment/scopes record, and a separate
point in Execution space. The key is ASCII `script-method-home/` followed by the
closure's nonzero u64 ID; the record is the nonzero u64 HomeObject ID.
All persisted integers here are big-endian. This immutable point is mandatory for
a method or lexically homed arrow and absent for other functions.
Persist closure allocation, properties and home point in the same delivery overlay.
Store a reachability edge to the actual home, even if its method property is later
overwritten. Keep the inherited lexical-this point for arrows.

On Call or async resume, use verified closure metadata and read the home point
with an eight-byte limit for either authorized home flag. Validate exact record,
nonzero ordinary home object identity earlier than its closure, and compatible
function kind. Check both directions: the method tag requires a verified method
entry and every verified method entry requires the method tag. A homed arrow
retains the inherited arrow brand and requires its arrow flag and home point.
Use these checks at invocation and async resume, and validate both directions in
logical import. An added own prototype property cannot change the tag or
constructibility. A bound wrapper keeps the separate bound tag, and its captured
method target is validated through ordinary method dispatch. No home record can
confer cross-compartment authority. A normal
async restore uses the original callable and saved receiver with the inherited
checks, then restores the immutable home from that callable's point. No new frame
count or home Value slot is needed. Borrowing a closure for instanceof or any
noninvoking brand check needs no home read or artifact load.

When Await occurs with a pending literal PropertyKey or Super reference, retain the
existing ordinary Value slots for the key or base/key pair at their exact verified
positions. The saved frame already retains effective this. Check PropertyKey
types and the base value at restoring sites, with native enrollment and ordinary
identity validation. A Raw pair admits a canonical ECMAScript Object or null base
and an ordinary Value key. A Canonical pair requires a nonnull ECMAScript Object
base and a String or Symbol key, since GetValue has already checked the base.
Object admits validated heap references, canonical intrinsic objects and enrolled
native callable object references. Restore the saved reference without re-reading
the home prototype or re-coercing its key.
Both routine resume and explicit logical import validate every saved frame's
verified Await path for pending PropertyKey, Super and head roles. In profile 16
this check applies even when the frame has zero literal and spread owners. A
standalone method suspended in a simple or compound super assignment still
validates its exact saved operand role positions and representations before
resumption or import. Use the profile 15 ownership evidence for live literal targets.
A pending key uses that target's verified interval and needs no ownership sidecar.
A method whose defining literal is still suspended can be reached only by ordinary
permitted references. In-progress literal targets remain private.
Explicit logical import checks new method brands and home records against their
closure entries and references, rejects missing or orphan points, a compartment
constructor marker on a method, and any new brand, flag or home point in a
predecessor image. Ordinary checkpoint reopen
loads only the selected records. No scan, clone or re-parenting of a home object
is part of call or restore.

## Native schedule and limits

Charge each instruction under the inherited schedule. Computed keys pay inherited
GetValue and ToPropertyKey work once. Static numeric names are compiler-derived
constants. Before defining a computed ordinary field, method or accessor, pay
one fixed own-definition credit. Apply the existing String Value copy surcharge
to a stored String Value and the inherited key cost for the converted key.
This debit covers fixed descriptor, key index and Enumerable projection changes,
including replacement and preservation of the other accessor. Existing guest
lookup or conversion callbacks pay normal charges.

Use existing closure allocation, capture and metadata costs, computing the
function-name code-unit surcharge once for its completed name including brackets
or accessor prefix. Pay one before writing each immutable home point, and one
before the bounded home read at Call or resume, covering its canonical length,
identity and kind checks. Creating an eligible arrow copies the active home
identity without reading the home graph or re-reading the method closure.
No method pays ordinary constructor-prototype allocation or definition costs.
For one method or lexically homed arrow with no super operation at entry, the
new home overhead is one point write at creation and one eight-byte read per
normal invocation or compatible async resume. For each later SuperReference
there is one selected home prototype metadata read and no home point re-read.
The inherited prototype accessor can perform its bounded identity and enrollment
validation. Unrelated object properties incur zero point reads or debits.

For each SuperReference pay one before the home prototype read. Pay normal
property conversion, Get, Set, inherited prototype traversal, callback and write
charges at their actual semantic points. A Canonical reference pays no second
ToPropertyKey charge. SuperDelete pays no Get/Set charge. Failed null-base check
precedes any potential key charge of that Get or Set.
Use inherited bounds on 1,024 ordinary operand slots and 256 active protected
regions, counting private literal roles, and the inherited function/closure/name
limits. Pending keys and reference operands occupy their ordinary bounded Value
slots, not uncapped extra activation state. Existing literal ownership records and
operand encoding charges suffice at Await. Require fixed-point work to be
independent of unrelated bindings and home object property count.
Rollback and exact retry use existing stage/publication boundaries.
Native Memory and SQLite are the first targets; browser parity uses the same
record and charge contracts without adding scheduling semantics.

## Acceptance

- Compare String, numeric forms such as `1e0`, computed String and computed
  Symbol keys, key-before-value effects, anonymous names including surrogate code
  units, and generator/class dependency classification. Check method/getter/setter
  name, length, flags, getter/setter replacement order, ordinary field or spread
  replacement, no inherited setter for own definitions, and no implicit self.
- Check ordinary, async and accessor method construction rejection after
  argument effects, `arguments`, strict primitive receivers, and homes of
  copied, rebound, detached and accessor functions. Invoke a saved method after
  replacing its home object's prototype. Repeat through nested lexical arrows
  and a separately homed method nested in the first method.
- Trace getter/setter receiver and obvious prototype selection. Give the key
  expression, ToPropertyKey, getter, RHS and setter distinct effects.
  Use both a key expression and a coercion that mutate the home prototype.
  Cover simple versus compound writes, a later Get after mutation, null base,
  delete, missing and readonly descriptors, successful writes on a separate
  receiver and duplicate writes to its own existing data property.
- Evaluate this strict Script with a Uint8Array base and a separate ordinary
  receiver. Expect `[true, true, true, true, true, 23, 0]`.

  ```js
  var bytes = new Uint8Array(1);
  bytes[0] = 23;
  var home = { __proto__: bytes, setAt(k, v) { return super[k] = v; } };
  var conversions = 0;
  var value = { valueOf() { conversions++; return 7; } };
  var receiver = {};
  var inside = home.setAt.call(receiver, "0", value);
  var outside = home.setAt.call(receiver, "1", value);
  var negativeZero = home.setAt.call(receiver, "-0", value);
  [inside === value, receiver["0"] === value,
   outside === value && negativeZero === value,
   Object.getOwnPropertyDescriptor(receiver, "1") === undefined,
   Object.getOwnPropertyDescriptor(receiver, "-0") === undefined,
   bytes[0], conversions];
  ```

- Distinguish source suspension positions. In `{[await k]: value}` and
  `super[await k]`, key evaluation has suspended before the pending key or
  Super pair exists. In `{[k]: await value}` the key is Canonical.
  In `super[k] = await value` the prepared pair is Raw, and in
  `super[k] += await value` it is Canonical. A call such as `super.m(await arg)`
  saves the ordinary resolved receiver and callee, with no live Super pair.
  Any artificial suspension between SuperReference and SuperGet belongs to wire
  fixtures if admitted by verification, not a source-lowering expectation.
- Compare uninterrupted calls against Memory and SQLite restart without
  recompilation. Park the activation with no runnable jobs, publish and reopen
  quiescent, then settle the awaited Promise in a separate authorized delivery.
  Change the selected home object's prototype while suspended. A reference made
  before suspension retains its base; a later reference reads the current
  prototype. Use several callbacks with observable FIFO output and compare
  fulfillment and rejection, point reads, terminal values and exact fuel to
  uninterrupted controls. For each outcome run one credit short of the measured
  control, assert rollback and no published staged effects, then retry at the
  exact bound and verify the same committed FIFO trace. A long unrelated
  property graph incurs no re-read or copy.
- Preserve predecessor function bytes and formals, expression and rest bits.
  Exercise ordinary and async methods with defaults, binding patterns and rest,
  and getter/setter formal-layout limits, including a defaulted setter of length
  zero. Reject malformed flags, creation sites, same-shaped role overwrites,
  dead-code owner ingress and invalid resume operands. Check loop-head effects,
  repeated normal cleanup, abrupt close, and rejection of mode 3 outside a
  protected matching head or with a same-shaped ordinary operand in place of the
  protected yield in AOT. For import and routine resume mutate one saved operand at
  a time: a pending computed key to a Number, a Raw base to a non-object primitive,
  a Canonical base to null, a Canonical key to a Number, and a protected for-in yield
  to a non-String. Include standalone super assignment Await sites with no live
  literal or spread owners. Corrupt immutable home records and literal ownership and require failure before
  credited guest work. Exercise checkpoint transfer in both directions when
  browser execution admits the profile, including predecessor absence checks.
- Run pinned [Test262][test262] strict Script cases for object definitions,
  accessors, computed names, ordinary and async methods and object SuperProperty.
  Select applicable cases in `test/language/expressions/object/` and
  `test/language/expressions/super/` plus adjacent async method cases by metadata
  and production. Rerun the 19 earlier object-literal companion cases impaired by
  these grammar gaps and report their individual disposition using the same case
  paths. Preserve source, required harness, phase and strict selection.
  Report independently missing companions and distinguish native measured cases
  from browser parity work, or from focused V8 observations.

[literal]: https://262.ecma-international.org/16.0/#sec-object-initializer
[methods]: https://262.ecma-international.org/16.0/#sec-method-definitions
[make-method]: https://262.ecma-international.org/16.0/#sec-makemethod
[name]: https://262.ecma-international.org/16.0/#sec-setfunctionname
[super]: https://262.ecma-international.org/16.0/#sec-super-keyword
[get-value]: https://262.ecma-international.org/16.0/#sec-getvalue
[put-value]: https://262.ecma-international.org/16.0/#sec-putvalue
[set-descriptor]: https://262.ecma-international.org/16.0/#sec-ordinarysetwithowndescriptor
[typed-set]: https://262.ecma-international.org/16.0/#sec-typedarray-set
[test262]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735/test/language/expressions
