---
id: script-arrows
kind: registry
target: rust
depends: [script-bindings-and-operators, script-async]
affects: [LANG-PROFILE-1, LANG-BINDINGS-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, LANG-ASYNC-1, LANG-COMPLETION-1, AOT-LOWERING-1, AOT-FORMAT-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-BOUNDARY-1, BROWSER-PARITY-1]
---

# Persistent strict Script arrow functions

## Contract

Use [ECMAScript 2025 Arrow Function Definitions](https://262.ecma-international.org/16.0/#sec-arrow-function-definitions),
[Async Arrow Function Definitions](https://262.ecma-international.org/16.0/#sec-async-arrow-function-definitions),
and [FunctionDeclarationInstantiation](https://262.ecma-international.org/16.0/#sec-functiondeclarationinstantiation)
for the forms admitted here.

### Source and lowering

Admit ordinary and async arrows as assignment expressions, with a single binding identifier or
a parenthesized list of zero or more simple binding identifiers, including an optional trailing
comma on a nonempty list.
A concise expression body is one AssignmentExpression and returns its value.
A leading brace instead starts a function body with its own declarations, explicit returns,
and implicit undefined at fallthrough.
In particular, `() => ({ x: 1 })` returns an object.
Lower the concise body as an empty declaration instantiation followed by the expression
and ReturnFunction.
Lower the block body with the same instantiation and statement/abrupt rules as the other
functions in this profile.

Apply the arrow and async arrow cover grammar and restricted productions.
There is no line terminator before the arrow token, and an async arrow has no line terminator
between its contextual `async` prefix and its parameter head.
A line terminator in a comment counts for these restrictions.
Recognize the async prefix in the async arrow production, preserving ordinary calls and
references to an identifier named `async`.
The modifier uses the literal spelling `async` without escapes.
A bare `async => async` is an ordinary arrow.
After recognizing the head, apply strict binding and duplicate-name checks and the
parameter/body lexical redeclaration rules.
Respect the grammar's Yield and Await parameters for parsing the head and validate the
async head's Await restrictions before emitting code.
The current arrow body establishes its own Return and Await contexts.
An ordinary arrow body nested in async code does not inherit Await-expression permission.
Distinct function bodies also establish separate break, continue and label contexts.
Apply normal assignment-expression precedence, including nested arrows and commas
outside the concise body.

Classify invalid arrow heads and strict early errors as syntax errors.
Default parameters, rest parameters and binding patterns in otherwise valid arrow heads
are unsupported in this slice.
Keep default/rest/destructuring semantics, full strict Arguments object reflection and
iteration, methods with a home object, classes, generator families, `super` and lexical
`new.target` on the adjacent release work list.
Apply the ECMAScript early errors for invalid uses of these spellings.
For example, `(() => new.target)` at Script top level is a syntax error, whereas an arrow
using lexical `new.target` inside an ordinary function requires support outside this slice.

### Callable behavior

Each evaluation creates a fresh function and captures the active lexical cells by reference.
It also records the active frame's effective `this` Value.
At Script entry this is the authorized global-this of that Script's compartment.
During an ordinary or ordinary async function call it is the strict incoming receiver.
During an arrow call or after an arrow resumes it is the value that arrow captured.
No normalization, boxing, or property access occurs at capture.
An arrow invoked as a property, by ordinary call, with Function.prototype.call or apply,
or from a builtin or job uses its captured receiver.
Use the callee's existing home and global authority rules in every case.
The receiver is a guest value and confers no new execution or admission authority.

Instantiate the arrow's own parameter, var and body lexical bindings, with missing arguments
initialized as undefined.
An arrow creates no implicit `arguments` binding or object.
Ordinary lexical identifier resolution therefore uses the nearest enclosing binding, including
the enclosing ordinary function's strict unmapped arguments object where present.
The enclosing arguments object and its elements retain their identity and values through
closure capture and restart, with parameter writes remaining independent of indexed values.
For enclosing ordinary and ordinary async activations, this slice requires the persistent
ordinary arguments binding and its one unmapped object with the supplied indexed values
and length.
An ordinary function nested inside an arrow creates its own ordinary arguments binding.
Without an enclosing function binding, the identifier follows the normal Script global lookup,
including an existing global property of that name or a ReferenceError if unresolvable.
A `typeof` probe on the unresolvable reference returns `"undefined"`.

An arrow is callable and lacks the Construct internal method.
Construction evaluates the callee and arguments in the inherited order, then fails with a
catchable TypeError before consulting the arrow's prototype property, allocating a receiver,
starting an async result capability, or entering the body.
Other operations requiring a constructor use the same constructibility decision.
The existing ordinary instanceof algorithm applies, including its normal prototype lookup.
Thus an object on the left and an unmodified arrow on the right reach a nonobject prototype
and throw, while a primitive on the left can yield false without reading that property.
A later guest-defined prototype property affects ordinary property lookup and can affect
instanceof, while constructibility stays fixed.

An arrow starts with no own `prototype` property.
The default internal prototype is the approved shared Function.prototype for ordinary arrows
and AsyncFunction.prototype for async arrows, with the inherited inert constructor links.
Materialize name and length through the existing metadata descriptor encoding and flags.
The arity is the number of simple parameters.
Apply NamedEvaluation in the admitted contexts, including var/let/const initializers,
identifier assignment, and value definitions of admitted object literal keys.
Grouping preserves anonymity for NamedEvaluation.
An ordinary member assignment, a direct call argument and a returned unnamed expression
supply no name.
Use the empty string in the absence of an inferred name, with no expression self binding.
The existing source-unavailable function stringification policy also applies to arrows.
An async arrow uses the existing Promise capability, Await and protected-completion rules.

### Artifact and verifier

Extend `strict-bindings-slice-v1` (wire version 1, profile ID 5, Script goal 1, required
feature mask 31, checkpoint format 5, schedule `pigiron-script-work-5`).
New readers accept earlier bindings artifacts and checkpoints unchanged.
Earlier readers reject the new function flag in an arrow artifact and cannot execute such
an artifact or resume its retained callables.
Use an arrow-capable reader for state containing this extension.
The tuples and interpretation of profiles 1 through 4 stay unchanged.

The function record's u16 flag word at offset 18 adds bit 2 for Arrow (value 4).
Bit 0 continues to mean Async and bit 1 continues to mean explicit expression self.
For an arrow, the only flag words are 4 (bytes `04 00`) and 5 (bytes `05 00`).
An arrow and expression self cannot coexist.
The Script entry continues to require zero and all unassigned bits must be zero.
Keep the existing arity, parameter index list, name operand and region encodings.
An arrow uses the existing MakeClosure opcode `30` with its nonzero function index.
An InstantiateBody hoisted-function entry cannot reference an arrow.
Use the existing This, ReturnFunction and Await instructions, with Await valid only when
the containing entry has the Async bit.
There is no extra immediate, instruction, stack input, or static encoding of the receiver.

Verify these restrictions for every entry and instruction, including unreachable code.
Apply the inherited bounds and checks for parameters (at most 1,024), names, artifact
and instruction counts, constant references, declaration consistency, lexical scope,
function returns, and protected control flow.
Require the normal function-entry InstantiateBody layout for both arrow body forms.
No new continuation layout is introduced.

### Closure and continuation storage

Use the existing Function object kind and closure point.
The closure record remains the 52-byte prefix (32-byte artifact address, function index
u32, home u64, global ID u64) followed by at most 256 nonzero u64 scope identities.
Integers in these dynamic records use big-endian byte order.
The function kind is obtained from the verified entry of the content-addressed artifact.

```rust
struct CapturedArrowThis<V> {
    function: core::num::NonZeroU64,
    receiver: V,
}
```

In Execution, write the literal ASCII key prefix `script-arrow-this/` followed immediately
by the function object's u64 identity in big-endian form.
The entire point value is one canonical bindings-profile heap Value, including the
one-byte `00` for undefined.
There is no count, optional-value marker, or redundant receiver type field.
Only an arrow closure owns this point, and every arrow closure has exactly one.
Its value is immutable for the closure's lifetime.
Stage the point with the closure, its metadata and allocation in the same delivery overlay.

Call and Resume use bounded point access to the arrow's receiver record after verifying
the callee's closure and its compatible artifact entry.
A missing, oversized, noncanonical record or an invalid reference is corruption before guest
work in that activation.
Check object kinds and native/endowment reference validity under the existing restored-value
rules.
There is one receiver point per closure, with at most 131,073 value bytes
(one tag and at most 65,536 UTF-16 units).
Keep the existing 256-scope capture quota, 1,024-value operand limit and 64-call-depth limit.
The captured receiver does not consume a scope or a parameter slot.

Slot zero of an existing async frame still stores the effective receiver.
For an arrow, verify that this slot and the closure's lexical receiver hold the same
canonical Value, preserving NaN, the sign of zero, and object identity.
Require the arrow parameter scope to lack an implicit arguments cell.
Continue to apply the existing checks of scope identities, binding layouts, result
capability, owner and protected resume state.
A nested arrow created after resumption captures the same effective receiver.
Consume or replace the frame using the existing async transaction rules.

Retain the captured receiver as an execution reachability edge of the function, alongside
its realm, code and lexical cells.
The record is hidden from guest property reflection.
Logical checkpoint transfer preserves this point and the related artifact and activation
records byte-for-byte under the existing lineage, admission and authority rules.
Validate point contents on use, with no dataset walk on open, ordinary invocation or wake.

### Work

Charge inherited closure, call, allocation, scope, parameter and metadata work.
Ordinary call argument evaluation and the admitted call paths keep their usual charges.
Skip the ordinary-function implicit arguments cell and arguments object work for arrow
invocation, including the per-element charge for copying values into that object.
Creating an arrow uses no ordinary function prototype allocation or descriptor writes.
Charge one unit for the receiver point write and one per started group of 64 UTF-16 units
when copying a captured String into the record.
Each Call or Resume receiver point read charges one unit before the read and the same
String copy surcharge before materializing the decoded value.
Resumption also keeps the existing charges for its frame receiver and other frame slots.
If both receiver values are Strings, charge one per started group of 64 UTF-16 units
of the shorter String before comparing.
Apply the existing rollback boundaries to fuel, quotas, and corruption.

## Vectors

| Requirements | Source or setup | Pass conditions |
| --- | --- | --- |
| LANG-PROFILE-1, AOT-LOWERING-1 | Compile `() => ({ x: 1 })`, `(a, b,) => a + b`, `a => b => a + b`, `async => async`, `async () => await 3` and an ordinary invocation of an identifier named `async`. | Expression returns and assignment precedence follow Script grammar, the bare `async` parameter produces an ordinary arrow, the async arrow uses Await, and the ordinary call retains its meaning. |
| LANG-PROFILE-1, AOT-LOWERING-1 | Compile `(x, x) => x`, `(arguments) => 1`, `(x) => { let x; }`, `x /*\n*/ => x` with a real line terminator, and `async function f(){ return () => await 1; }`. Compare with valid arrows using a default, a rest parameter or a binding pattern. | The first five fail syntax or early-error checks. The otherwise valid non-simple heads are outside this slice. No failed unit publishes an artifact. |
| LANG-FUNCTIONS-1, LANG-OBJECTS-1 | Store `let f = (x) => x;` and `let g = async (x, y) => x;`. Probe names, lengths, default prototypes, own descriptors and the identity of two arrows returned by the same factory. Try `new f(effect())` and `new g(effect())`, with an observable effect and an observable throwing getter installed on each arrow's `prototype`. | The names are `f` and `g`, the lengths 1 and 2, the prototypes the corresponding shared function prototypes, and the metadata descriptors nonwritable, nonenumerable and configurable. Fresh arrows initially have no own prototype. The two factory results differ by identity. Construction performs the argument effect before TypeError, with no getter call or async Promise allocation. |
| LANG-BINDINGS-1, LANG-FUNCTIONS-1, HEAP-EXECUTION-1 | Retain a top-level arrow and a factory `function make(x){let a = arguments; x = 9; return [() => this, () => () => this, () => arguments, () => a];}`. Invoke the factory at distinct bare, member and explicitly supplied primitive receivers. Publish and reopen, then invoke the saved arrows with different incoming receivers. | Script arrows return the creation compartment's global-this. Factory arrows keep bare undefined, object identity or the exact primitive, including nested arrows. The arguments getters return the same original object with the original element values, sharing later element writes. |
| LANG-BINDINGS-1, LANG-FUNCTIONS-1 | In a fresh Script probe `(() => typeof arguments)()` and separately `(() => arguments)()`. Add a global own property named arguments and retry. Call an ordinary function nested in an arrow and probe its argument. | The missing lookup gives `"undefined"` with typeof and otherwise throws ReferenceError. The global property supplies the value when present. The nested ordinary function reads its own arguments. |
| LANG-ASYNC-1, AOT-RESTART-1, BROWSER-PARITY-1 | In a member-called ordinary function create an async arrow that returns after a pending Await in finally and creates another arrow there. Keep the containing function's arguments object, receiver, result Promise and awaited resolver. Publish, reopen without a compiler, settle and call the new arrow. Repeat with rejection and in both directions of the native/browser transfer. | The resumption uses the same receiver and captured arguments object, and a newly made arrow inherits that receiver. Fulfillment preserves the earlier return and rejection replaces it. Result Promise identity, observations, ordered outputs and fuel match uninterrupted execution. |
| AOT-VERIFY-1, AOT-RESTART-1 | Flip the Arrow bit in Script entry or an earlier profile, combine Arrow with Self, make a hoisted declaration select an arrow, or introduce Await in a synchronous arrow. Separately remove, oversize or damage a captured receiver point, forge an arrow frame receiver or arguments cell, and try to transfer an arrow artifact through a reader that only recognizes the earlier flag mask. | Illegal artifacts fail verification even when unreachable. The old reader rejects the arrow artifact at transfer verification. Malformed points or continuation mismatches fail before guest body or resumed work. Old bindings artifacts still decode and execute with their original fuel. |
| METER-BOUNDARY-1, BROWSER-PARITY-1 | Use a String receiver and run the closure capture, cold call and async restore with the exact successful fuel and one credit below it. Retry with the full budget on each adapter. | Failure discards the affected delivery and its staged outputs, preserving the prior closure or pending frame where applicable. The retry has matching outputs, receiver identity or value, and fuel. |
