---
id: script-binding-patterns
kind: registry
target: rust
depends: [language, aot, heap, meter, turn, browser, test262, script-map-profile, script-for-of, script-iterators, script-bindings-and-operators, script-exceptions, script-arrows, script-async, heap-point-records]
affects: [LANG-PROFILE-1, LANG-BINDINGS-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, LANG-ARRAY-1, LANG-ASYNC-1, LANG-COMPLETION-1, AOT-FORMAT-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-ROOTS-1, HEAP-RECORDS-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-BOUNDARY-1, BROWSER-PARITY-1]
---

# Strict Script binding patterns

The language contract uses the pinned [ECMAScript 2025 baseline](../upstream/ecma262.md)
and its [edition source at the recorded commit][pinned].
The controlling sections are [destructuring binding patterns][patterns],
[parameter lists and IteratorBindingInitialization][formals],
[FunctionDeclarationInstantiation][fdi], [for-in and for-of][loops],
[try statements][catch], [iterator records and operations][iterators], and
[CopyDataProperties][copy].

## Admission and staging

The binding-pattern development profile covers declarations, synchronous for-of declaration
heads, catch parameters and the formal parameters of admitted function forms.
Implementations may land in that order under the profile's development gate.
Admission requires all four contexts and the execution and portability gates below.
The profile applies inherited expression and function-form admission inside patterns.
Destructuring assignment expressions and assignment loop heads use the separate
AssignmentPattern grammar and require their own increment.
For-in, for-await-of, and currently excluded function forms retain their existing admission
status. Their applicable binding semantics come from the same ECMAScript baseline as they
are admitted. These staging boundaries leave the [release conformance scope](../nodes/test262.md)
and denominator intact. An applicable unsupported test remains a gap.
The v3 manifest has no String Iterator provider. Array patterns over a String use ordinary
GetIterator and expose the inherited missing-method TypeError in this profile. The expected
strict release result requires the [String iterator](script-string-iterators.md) addition. Object
patterns over strings use existing property coercion and string indices.

Parse ObjectBindingPattern and ArrayBindingPattern in their binding grammar positions.
Support empty patterns, property aliases and shorthand, string and numeric property names,
computed names, nested patterns, elisions, trailing commas where permitted, and initializers
on binding elements. Object rest takes a final BindingIdentifier. Array and formal rest take
a final BindingIdentifier or BindingPattern. Rest takes neither an initializer nor a trailing
comma. A leaf binds an identifier. A member expression, parenthesized binding target, or
method definition in a binding pattern is invalid. Distinguish delimiters from elisions.
Apply the grammar's In, Yield and Await parameters at the production that controls each
expression, including +In for computed names and nested binding defaults in an otherwise
~In classic for declaration. Use cover grammar refinement for arrows. Check the whole source
for strict early errors before feature admission, including patterns in unreachable code.

Compute BoundNames from identifier leaves in source order, retaining duplicates for checks.
Property names, elisions and expressions contribute no names. Collect all var leaves for the
enclosing Script or function declaration-instantiation pass, including those in unreachable
heads and branches. An ordinary pattern declarator needs an initializer for var, let and const.
A synchronous for-of declaration head admits exactly one binding with no initializer.
Use the existing declaration and scope conflict rules with the complete name lists.
Repeated var leaves are legal and perform separate writes. Reject duplicate lexical, catch
and strict formal names, lexical conflicts with var names, and a formal name colliding with a
direct body lexical. A lexical loop head's names must be disjoint from VarDeclaredNames of
its body in both classic for and for-of. A catch pattern's names must be disjoint from both
LexicallyDeclaredNames and VarDeclaredNames of the catch block.
Apply strict BindingIdentifier restrictions to leaves after escape decoding.
In profile 61, a decoded name prohibited in a strict BindingIdentifier produces a parse-phase
SyntaxError in a recognized binding position, including binding leaves in declarations,
loop heads, catch parameters and formals.
A property key before a colon is an IdentifierName, while a shorthand property
supplies a BindingIdentifier.
Profile 61 also certifies a parse-phase SyntaxError for a missing required initializer
in an ordinary declaration or a classic for declaration once its declarator boundary is
established.
An initializer is required for every const declarator and for every var or let
declarator with a binding pattern in these positions.
The for-in, for-of and for-await-of declaration heads use their own initializer rules.
A local Use Strict Directive in a function with a non-simple parameter list is an early error
even when an enclosing unit is already strict. Apply the formal-list YieldExpression and
AwaitExpression early errors, with the specified Contains traversal boundaries.
A valid pattern in an excluded context yields unsupported-profile-feature.

The compiler certifies a parse-phase SyntaxError when it parses a complete array
BindingRestElement and encounters a comma immediately afterward.
This applies in the parser's binding grammar for declarations, loop heads, catch
parameters and formals, including after the arrow token resolves the cover grammar.
Profile 62 also certifies a parse-phase SyntaxError when a complete
BindingRestElement is followed by an equals sign.
The rule applies to an array binding's rest element and to a FunctionRestParameter.
Only an ordinary BindingElement may carry an Initializer.
A completed rest BindingPattern can still contain ordinary binding elements with
their own initializers.
The existing generator-specific diagnostics and predecessor classifications are
preserved.
Array expressions and call arguments use their expression grammar.
The compiler also certifies a parse-phase SyntaxError for an exact local Use Strict
Directive in a recognized function body's Directive Prologue when its formals are
non-simple.
The directive proof requires an unescaped, unparenthesized string expression in
the leading directive sequence.
The Test262 host reports these certified errors before any harness evaluation.
Unclassified parse and lowering failures remain unsupported unless an independent
recognized rule proves an early error.

## Binding initialization

Evaluate each declarator's initializer and GetValue once before entering its pattern.
Initialize lexical cells, including immutable const cells, or perform strict PutValue for
var in pattern order. Reuse the existing Script preflight and lexical/var declaration state.
Script var leaves use the global environment and its property aliases.
Declarations retain Empty completion and do not precompute later reads.
Block and switch lexical cells exist before any pattern initializer in that scope.
Classic for uses the existing initial and per-iteration lexical environments with all the
pattern's bound names in the appropriate layout. Each let loop copy includes all let leaves.

At a single-name element, select the reference using ResolveBinding at the point specified by
ECMAScript. Object keys are evaluated before leaf resolution, which precedes GetV. An array
leaf resolves before its iterator step. Rest identifiers resolve before collecting rest.
Keep the selected base across getters, iterator calls, initializers and suspension.
A declarative operation uses its explicit binding environment. Var uses ordinary current
environment resolution and strict PutValue. In particular, if a previously existing configurable
global var property is deleted by a callback after resolution, the write still uses the selected
global record. An unresolvable base stays unresolvable even if that callback creates a property.
A selected cell stays the same across callbacks.
For a Script lexical declaration, mode 0 selects the compartment's Script lexical cell
identified by name, including an uninitialized cell distinct from a global object property.
This cell has no function scope ID. A strict Script cannot suspend at Await, so a saved
mode-0 reference in an async function can only designate a retained declarative scope.

Evaluate a default only for undefined, including an exhausted step or missing property.
Use NamedEvaluation with the binding identifier for a directly anonymous function definition
in a single-name default. A default for an entire nested pattern uses ordinary Evaluation and
GetValue. Initialize the leaf or enter its child pattern before moving to its sibling.
Previously initialized cells are visible. Other lexical or formal cells are still in TDZ,
including under typeof. Each guest throw skips remaining siblings. Already completed effects
remain observable through ordinary protected-region handling.

### Object patterns

RequireObjectCoercible before any property-name expression, including for an empty pattern.
Visit explicit properties left to right. Evaluate a computed property expression, GetValue and
ToPropertyKey once. Use the canonical string or Symbol key for GetV and, if there is rest,
retain the same key for exclusion. Use the original source as the property receiver, including
primitive receivers under GetV. Inherited getters and supported exotic properties participate.
Duplicate explicit keys read separately and may bind different names.

For object rest allocate a fresh ordinary object with the executing realm's approved Object
prototype. Use CopyDataProperties. Convert the source to an object and take one
[[OwnPropertyKeys]] snapshot in ECMAScript order at the start of copying, after explicit
properties and their defaults have finished. Compare each candidate with the retained keys
using property-key SameValue, including Symbol identity and all string code units.
For a key that survives exclusion, read its current own descriptor. Skip absent or
nonenumerable descriptors. Get the value using the source object receiver and create an
ordinary writable, enumerable, configurable own data property on the result. Deletion or
attribute changes by an earlier getter can affect a later candidate. Additions after the
snapshot do not add candidates. Inherited properties, setters on the result's prototype
and the special object-literal prototype spelling have no role in copying.
Use the existing own-key and descriptor interfaces for ordinary, intrinsic and admitted
exotic objects, including indexed string wrapper properties and symbol keys.
Install the finished object in the rest binding only after copying succeeds.

### Array patterns

Acquire the existing synchronous Iterator Record for every array pattern, including empty
and nested patterns. Read next once at acquisition and use the captured value with the
iterator as receiver. For each elision while open perform IteratorStep (next and done only).
For each regular element while open perform IteratorStepValue (including value only for a
non-done result). A done result yields undefined to an element, and subsequent elements and
elisions do no protocol work. Use the existing protocol's done marking on step throws,
including errors checking the result object, looking up done or looking up value.
Never read value for an elision, even if that getter would throw.

For array rest allocate a fresh ordinary Array of length zero in the executing realm.
While open, read each remaining value with IteratorStepValue and define it as the next
consecutive own data element, even for undefined. Terminate on exhaustion and then bind
the identifier or initialize the nested rest pattern with the Array.
No-rest patterns finish without reading an additional result to test exhaustion.
Close on normal completion if still open, including for an empty pattern.
Also close on an escaping guest throw if still open, including from defaults, computed
keys, child initialization and strict writes. A failed acquisition installs no record.
Done or failed step in this record suppresses its close, even if an enclosing record is open.
Use the shared IteratorClose completion precedence. A pending guest throw survives a
throwing return getter, throwing return call or primitive return result. Normal completion
propagates a return getter or call error, or TypeError for a nonobject return result.
Absent return succeeds and Promise-valued return results are objects. Close does not await.
Close nested records innermost first. Each acquisition owns a separate record even when
two records refer to the same guest iterator. Completion and done state belong to the record.

## Context integration

A lexical for-of declaration with at least one bound name creates the temporary uninitialized
RHS environment with all BoundNames, then restores the outer environment before GetValue as in the
[loop registry](script-for-of.md). RHS-created closures can retain those original TDZ cells.
For an empty BoundNames list, evaluate the RHS in the existing environment.
No temporary RHS scope, scope debit or ForOfHeadName instruction is needed in that case.
Each yield creates fresh mutable let or immutable const cells and runs the binding pattern
before the body. Var reuses existing bindings. Pattern throw follows the loop's abrupt head
path, so any open inner pattern iterator closes before the outer for-of iterator.
The pattern contributes no yielded statement completion. Preserve the loop's saved V,
scope trim and same-loop continue behavior.

A patterned catch entry consumes the incoming throw as its input Value, creates all catch
names as fresh mutable uninitialized cells, then initializes the pattern before the catch
block instantiates its own lexical declarations. The active phase is already catch during
binding. A guest throw from binding bypasses the same catch and uses the existing finally
and parent dispatch. Leave the catch scope on both normal and abrupt exit. The catch block
starts with Empty completion.

For non-simple formals, create all formal cells uninitialized in the call's parameter
environment before evaluating the first parameter. Bind the ordinary receiver as usual.
Create the ordinary strict unmapped arguments object from the original arguments before
initialization, with the existing immutable arguments binding. An arrow retains lexical
receiver and arguments lookup. The formal cursor consumes the internal supplied arguments
list left to right, yielding undefined for a missing entry, and does no guest iterator
lookup. Rest formals copy the remaining supplied arguments into a fresh dense Array.
Array patterns within a formal take the ordinary guest iterator path.
Length is ExpectedArgumentCount, counting each top-level formal up to the first with a
top-level initializer or the rest formal. A nested default does not shorten length.

Compute the parameter ContainsExpression bit recursively according to the grammar, including
computed property names and nested defaults. If false, share parameter and var cells as in
the simple case, creating missing var cells only after parameter initialization succeeds.
If true, create a separate child variable environment after parameter initialization.
For each distinct var-scoped name, initialize from the parameter binding of the same name
when one exists and the name is not a selected function name. Initialize other names to
undefined before installing hoisted functions. Run body lexical and function instantiation
only after formal initialization succeeds, using the existing verified body lexical opener
and hoisted-function rules. Functions created in a default capture the parameter environment
and its outer environment. Body var and lexical cells are outside that capture.
An ordinary call or construct propagates a parameter throw through its normal guest-throw
edge. An async call creates its result capability first, runs parameter work synchronously,
and rejects that result with the exact thrown value on failure. Formal initialization creates
no Await site in that activation. A nested async function invoked by a default may independently
suspend. Accessors retain their grammar-specific arity, and setters may use an admitted binding
pattern subject to the setter grammar.

[pinned]: https://github.com/tc39/ecma262/blob/84b38ad852ff426795fa29cebc06949027336c64/spec.html
[patterns]: https://tc39.es/ecma262/2025/multipage/ecmascript-language-statements-and-declarations.html#sec-destructuring-binding-patterns
[formals]: https://tc39.es/ecma262/2025/multipage/ecmascript-language-functions-and-classes.html#sec-parameter-lists
[fdi]: https://tc39.es/ecma262/2025/multipage/ordinary-and-exotic-objects-behaviours.html#sec-functiondeclarationinstantiation
[loops]: https://tc39.es/ecma262/2025/multipage/ecmascript-language-statements-and-declarations.html#sec-for-in-and-for-of-statements
[catch]: https://tc39.es/ecma262/2025/multipage/ecmascript-language-statements-and-declarations.html#sec-try-statement
[iterators]: https://tc39.es/ecma262/2025/multipage/abstract-operations.html#sec-operations-on-iterator-objects
[copy]: https://tc39.es/ecma262/2025/multipage/abstract-operations.html#sec-copydataproperties

## Proposed profile tuple and lowering

Reserve wire version 1, Script profile ID 8, goal 1, mask 255, checkpoint format 8, and
work schedule `pigiron-script-work-8`. Require feature bit 7 along with the preceding bits.
Inherit the v3 intrinsic manifest and format 7 heap properties, Map records and native
dispatch. Select format 8 for a fresh group at an administrative safe point. Artifact
admission, closure dispatch, grants, continuation reads, and transfer require the exact
profile and verified artifact identities. Profiles 1 through 7 retain their byte layouts,
admission and fuel. Migration of an existing group requires a separate decision and contract.
The format tuple, encoding choices and resource boundaries below require review before
profile admission.

Keep four-section framing and function-relative u32 offsets.
Use the following new instructions in profile 8. Artifact multibyte fields are little-endian.
Stack groups appear from bottom to top. Each throwing instruction takes its abrupt
edge with its consumed operands gone and with none of its outputs pushed.

| Hex | Instruction | Immediate and effect |
| --- | --- | --- |
| 46 | PatternAcquire | End offset u32. Pop input and acquire a synchronous record. The end offset names PatternEnd. |
| 47 | PatternNext | Mode u8. Mode 0 pushes the next element Value or undefined. Mode 1 consumes an elision and pushes nothing. |
| 48 | PatternArrayRest | No immediate. Drain the innermost pattern record into a fresh Array and push it. |
| 49 | PatternEnd | No immediate. Remove the innermost pattern record and close it with Normal if open. |
| 4a | PatternObject | No immediate. Check the top operand for coercibility and leave it in place on success. Consume it on failure. |
| 4b | PatternKey | No immediate. Pop the key expression Value and push its ToPropertyKey result. Use the same opcode for literal names. |
| 4c | PatternGet | Retained key count u32, retain flag u8 (0 or 1). Above the specified input object and previously retained keys, pop the new converted key. Read through GetV and push the result, preceded by that converted key if retained. |
| 4d | PatternObjectRest | Key count u32. Consume source and that many converted keys and push the object rest result. |
| 4e | PatternResolve | Mode u8 (0 for lexical initialization, 1 for strict PutValue), name constant index u32. Resolve and retain the base in private activation state. Zero operand effect. |
| 4f | PatternBind | No immediate. Pop a Value and consume the most recent resolved binding. Initialize or assign per its resolve mode. |
| 50 | FormalValue | No immediate. Read and advance the private arguments cursor, pushing a supplied Value or undefined. |
| 51 | FormalRest | No immediate. Consume the remaining arguments list and push a fresh dense Array. |
| 52 | FinishFormals | No immediate. End the formal prologue and discard its arguments list and cursor. |

Keep non-rest object patterns as a source operand plus individual reads with zero
retained keys, then pop the source. Keep the source under the excluded-key group for
a rest pattern and consume the whole group at PatternObjectRest. A default lowers
to a strict undefined test and a branch using the existing expression instructions.
PatternResolve wraps the extraction and default for a leaf, with PatternBind at its
completion. A patterned catch uses `0xffffffff` in the region's catch binding field,
permitted only with a present CatchEntry. That entry pushes the thrown Value without a
simple catch binding. Its immediate successor must be EnterScope, creating that catch's
TDZ cells. Begin binding with this scope as the explicit environment. An empty pattern
can use an empty catch scope. Widen ForOfHeadName's temporary-scope check to an EnterScope
with one or more mutable bindings. The scope must be the lexical head's TDZ scope, as
in the original lowering. Its leaving GetValue retains its selected reference.

Reserve bit 3 of the function flags for a non-simple formal prologue and bit 4 for
ContainsExpression. Bit 4 requires bit 3. Both are clear on the Script entry.
For bit 3, the fixed record's arity is ExpectedArgumentCount. In place of the inherited
arity-sized name list, write u32 fixed formal count, u32 formal BoundNames count, then that
many u32 name constant indices in BoundNames order. Reserve bit 5 for a final rest formal,
valid only with bit 3. The fixed formal count excludes that rest formal.
All counts and arity obey the inherited parameter limit of 1,024, counting the rest formal
against the top-level limit. Arity cannot exceed the fixed formal count.
Functions without the new prologue keep their original record interpretation.

A non-simple call starts at offset zero with its initialized call receiver, all formal cells
in TDZ and the private arguments cursor at zero. Lower one FormalValue per fixed formal,
each followed by its initialization, then FormalRest and its initialization if present.
Require exactly one FinishFormals, immediately followed by the inherited InstantiateBody.
For this function alone, that pair replaces the requirement for InstantiateBody at offset zero.
This instruction does the var and body instantiation described above using verified function
metadata. The lexical lookup order from body is body, separate var environment if present,
parameter environment, then captures. Count the separate scope against inherited scope
and capture quotas, and extend verified opener paths to account for it.
The formal prologue has no regions, transfer sinks, Await or ordinary return. Only
its successful FinishFormals edge enters InstantiateBody. Failures follow function exit.

## Verification and resume

The trusted compiler supplies source-dependent facts such as valid formal grammar,
ContainsExpression, name order, inferred function names and declaration selection.
Verify the complete wire independently, including malformed unreachable instructions,
constant types and uses, flags, layouts, offsets, scope paths and instruction tails.
Each PatternAcquire must name a unique, later PatternEnd, and each PatternEnd has one
acquire. The live interval runs from acquire fallthrough through PatternEnd inclusive.
The acquire and end have the same protected and for-of path. Pattern intervals can nest
with other patterns and must lie in one protected phase or yielded loop path when enclosed
by one. A structured statement region may enclose a whole pattern. PatternNext and
PatternArrayRest use the innermost pattern record. No external edge enters a live interval
and its only ordinary exit is through PatternEnd. Forbid structured statement transfers
from within a pattern interval. Instruction fallthrough, skip-default joins and nested
pattern initiation preserve the inherited operand, scope and saved completion prefixes.
PatternEnd must match the acquire's post-pop base layout, including the private
reference prefix. Verify abrupt trimming and
routing in the same combined ordered path used for for-of and protected phases.
A normal-close failure takes the throw edge after removing that pattern record.

Track each record's possible open and done state, including done on the throwing step edge.
A failed result or getter marks the current record done before routing, allowing an open
parent to close. PatternArrayRest is done on successful output and on a guest step throw.
On any guest throw unwind in path order and close an open pattern before proceeding to an
enclosing pattern, for-of or protected phase. Trim the record's private expression state
at its base and pass through the completion returned by close.
A pending statement completion outside the pattern follows its original rules.
A pattern with no open record contributes no protocol debit on exit.
A quota, fuel or infrastructure failure follows the engine failure path and never runs
guest cleanup.

Track checked object-pattern sources and converted key slots separately from unrefined
operands. Require PatternGet and PatternObjectRest to consume the specified checked source
and converted-key layout, and require any restored checked source and key to satisfy those
kind restrictions. Track a stack of outstanding PatternResolve instruction identities separately from guest operands.
Track the exact private stack and kinds at joins and verified continuation sites.
A PatternBind must match the most recent outstanding resolve. Require a valid current
declarative cell for mode 0. A mode-1 name must appear among this activation's body
function or var declarations, even when an intervening cell is selected by resolution.
Bind only after evaluating its extraction and default,
consuming the reference before writes and on a throwing write. Discard outstanding
references when their binding evaluation is exited abruptly, before invoking outside code.
Private references are neither JS Values nor forgeable operands.
Require matching cursors and formal prologue phase at reachable joins. A successful
FinishFormals has consumed exactly the declared fixed count and the final rest when
present, initialized all formal cells and has an empty operand and private binding stack.
Verify CatchEntry's only ingress, the immediate EnterScope and associated scope trim even
for an empty catch pattern. Verify the widened ForOfHeadName as a specialized scope exit,
including the existing consumed-input throw path.

An Await in an admitted async body can occur in a declarator, catch or for-of binding,
including in computed keys and nested defaults. Extend the verified site with the ordered
pattern path and pending reference layout. Retain original ordinary Value operands
(including object sources and converted keys), selected references, iterator object and
captured next, done state, scope identities, initialized cell flags and the inherited
operand, completion, loop and finally state. Await in a nested pattern's input expression
does not acquire that child early. Restore at the verified point and resume once.
An injected rejection unwinds with the same close and protected-phase ordering as a
synchronous guest throw. Storage polling resumes an in-flight engine operation without
replaying guest work or its debit. It adds no committed Await site.

In format 8 keep the 105-byte base header for a site with no live loop, pattern or reference,
and the 109-byte header for a site with live loops alone.
For a site with any live pattern record or pending reference, append the big-endian u32
loop, pattern, and reference counts to the 105-byte base in that order, giving 117 bytes.
Only the last form permits a zero stored loop count. Derive exact counts and allowed
record states from the verified Await before allocating state or reading slots.
Keep the existing loop point encoding.
Use Execution keys `script-async-binding-iterator/` and `script-async-binding-reference/`,
each followed by the continuation u64 and its zero-based slot u32, both big-endian.
Store pattern slots outermost first and references oldest first.
An iterator slot begins with the acquire u32 offset and a state byte. State 0 is open
and has the length and two Values encoded as in a for-of slot, using format 8 Value admission.
State 1 is done and has no suffix or retained iterator or next edge.
Reject other states, unverified offsets, invalid Value bounds and kinds, and extra bytes.
A reference slot has resolve u32 offset, base tag byte, and only for tag 0 a u64 scope
identity. Tag 0 selects the cell for the verified name in one retained scope, tag 1 the
frame's home global environment, and tag 2 an unresolvable base. Recover name and mode
from the verified instruction, and validate scope identity against the verified frame
path and binding for the name. Require the explicit declarative environment for mode 0,
and the nearest eligible declarative scope for mode 1 when one exists. Only PutValue may
carry tags 1 and 2, and neither is valid when the verified path has an eligible cell.
Do not recompute global resolution on restore, since properties may have changed.
All offsets and lengths in slot records are big-endian.
Keep loop, pattern and reference paths in verified order without serializing trim targets.
Track these points and their referenced Values and cells in the existing execution root,
overlay, fanout ownership, pop and transfer machinery.
Malformed records fail before dependent guest work. An open record roots object and next
even if the iterator's guest next property has changed. A done record has no such edge.

## Work and acceptance

Inherit schedule 7. Use the standard instruction debit for each new instruction.
Acquire, an open step or elision, and close (including absent return) pay the existing
protocol debits. Debit one dispatch credit before examining each pattern in abrupt dispatch.
Use normal scope, declaration, resolution, property, coercion, guest call, allocation
and own data property creation debits at their ordinary phases.
Do no step debit for a done record. Array rest allocates before its first step and pays
ordinary Array allocation and one element definition per appended value. Bound its length
using ordinary Array and allocation limits before the corresponding definition.
Formal cursor reads pay their instruction debit. FormalRest uses ordinary Array allocation
and element definition charges. The additional variable environment and copies pay existing
scope, name, cell and initialization costs before the corresponding operations.

Object rest pays ordinary allocation before enumerating the source and reuses the bounded
own-key collection phase of normal own-key reflection, including virtual key enumeration,
with no reflection result Array. Apply the existing 65,536 stored own-key limit and its
`own-properties` failure before reading variable key bodies.
Pay one credit before each exclusion comparison in source order until the first match.
When both keys are strings, charge one credit per started group of 64 code units of
each operand, candidate first, excluded key second, before comparing either string.
Pay these logical lengths even for different lengths or a mismatch in the first unit.
An empty string has zero groups. A symbol comparison or a mixed pair pays the single
comparison debit. Repeating a candidate in a new comparison charges it again.
Use ordinary descriptor-read work for each surviving candidate, then the usual Get and
property definition work for an enumerable live own descriptor.
An excluded candidate performs neither descriptor access nor Get.
Use the same charges and checks across cache states and adapters.
A failed delivery discards partial bindings, allocations, cursor changes, queued work,
and staged effects. An authorized retry from the previous frontier observes the same
work as an uninterrupted execution with that budget.

For capture and restore, finish all inherited frame slots including loops first.
Then visit pattern iterator slots outermost first and pending references oldest first.
Debit one credit before the work for each slot, including its point access, fixed framing
and eventual deletion during consumption. For an open iterator, process iterator then
cached next and debit one credit per Value plus the inherited String surcharge.
A done iterator has no Value fields. Reference slots have only fixed fields.
Debit one additional credit when capturing or restoring a scope identity in a reference.
On restore, check the selected initialization cell directly. To validate an assignment
reference, visit retained declarative scopes from innermost outward and debit one per
scope probed, stopping at the first binding. Retain the selected global or unresolvable
base when no retained scope has the binding. These debits depend on guest scope structure.
Host cache hits, delayed-read retries and physical page accesses add no debit.
During abrupt unwind, debit one per discarded pending reference, newest first, after trimming
ordinary scope, operand and completion slots and before running the escaping pattern's close.
Keep the existing dispatch debit for each examined pattern, including a done pattern.

Count pattern intervals in the inherited combined unwind limit of 256. Bound outstanding
private references at 256 and count ordinary source/key operands against the existing
1,024 operand limit. Apply the inherited source nesting limit, function and binding limits,
artifact framing and reachable-state caps. Check relevant bounds before expanding
verifier states, staging allocations or reading variable frame fields.
Treat verification, source-size and runtime resource failures at their existing boundaries.

Vectors below use fresh strict Script environments. For interoperability, exercise equivalent
programs with independently supplied native and browser adapters.

| Probe | Observation |
| --- | --- |
| Evaluate `let {a: x = 1, b: [y = x]} = {b: []}; [x,y];`, then separately `let [a=b,b=1] = [];`. | The first result is `[1,1]`. The second throws ReferenceError. |
| Evaluate `let a; var [b,b] = [1,2]; b;` then compile `let [x,x]=[];`, `const [...x,]=[];`, `var {};`, `function f({x}){"use strict";}`, `try {} catch ({x}) {var x;}`, and `for (let [x] of []) {var x;}`. | The result is 2. Each subsequent source is a syntax or early error, including with unreachable enclosing code where allowed. |
| Evaluate `const [,...xs] = [,undefined,3]; [xs.length, Object.hasOwn(xs,"0"), xs[1]];`. | `[2,true,3]`. A custom first result's value getter is skipped by elision. |
| A custom iterator logs lookup and calls of next, done, value and return. Run empty, one-element, trailing-elision and rest patterns. Make value and return throw distinct strings, in separate runs. | Empty acquires then closes. Elision steps without value. A failed value getter skips close for that record. Normal early close propagates a return throw. Rest runs to done without closing. |
| In for-of, yield a custom inner iterator. Let the head default throw a marker through a nested call. Both return methods log and throw distinct markers. | The inner return runs before the outer return, and catch receives the default's original marker. The body does not run. |
| For object rest, exclude a runtime Symbol and a string whose computed name logs coercion. The first copied getter deletes a later key, redefines another as nonenumerable, and adds a new key. Include an enumerable own data property named `__proto__`. | Key coercion runs once. Exclusions perform no copy-time reads. Deletion and the descriptor change suppress their keys. The new key is absent. The result retains its ordinary prototype and owns a normal data property called `__proto__`. |
| Evaluate `let outer=7; function f([x=outer], get=()=>x){var x=9; var outer=10; return [get(),x,f.length,arguments[0].length];} f([]);`. | `[7,9,1,0]`, with parameter and var environments distinct. |
| Evaluate `const f=({x=1}, [y], ...z)=>[f.length,x,y,z.length]; f({},[2],3,4);`. | `[2,1,2,2]`. |
| Force a failure in an ordinary call, an ordinary construct, and an async call's parameter pattern. Then fail catch binding with a separate marker while a finally records a trace. | Ordinary call and construct throw synchronously. Async call returns a Promise rejected with the same thrown value. Catch binding failure enters finally and escapes as the new marker. |
| Suspend at a pending default while an open inner pattern and enclosing for-of are live. Repeat with a done inner record. Retain observable next and return methods and a closure reading a later name in TDZ. Replace next before settling. Reopen natively and across both native/browser transfer directions without recompilation. | Fulfill and reject branches match continuous runs, including captured next, done-specific close behavior, cell identity, ordered effects and fuel. A rejection closes inside out. Acquisition and earlier work happen once. |
| Perturb interval nesting, prologue metadata, branch ingress, reference tags/scope identities, and continuation count, done byte or order independently. Include v8-only artifacts in a v7 history. | Reject malformed wire or stored state through its designated failure channel before dependent guest work. Compatible v1 through v7 fixtures keep their original results and budgets. |
| Fail a debit during iterator advance, normal close, object rest copying or prologue instantiation after a callback has staged an output. Retry with the control budget. | The failure publishes no provisional output or state. The retry matches the continuous run, including logical debit order, in memory, SQLite, and browser stores. |
| Compare object rest using two equal 64-unit string keys, then two equal 65-unit keys. Capture and restore with a done iterator, then with an open iterator and a pending cell reference. Try one credit below and exactly at each control's cost on native and browser. | The string comparison costs three and five credits respectively, apart from surrounding operations. Capture and restore charge exactly the documented slots and Values, preserve aliases, and retry without repeating guest effects. |

Require independent verifier mutations, observable protocol and own-key ordering checks,
one-below and exact-budget boundaries and restart comparisons before enabling admission.
Record newly passing applicable tests against the original Test262 profile and pinned
corpus. Preserve profile- and phase-specific distinctions between source early errors,
unsupported features, guest exceptions, and engine failures.

### Profile 61 original Test262 comparison

Use Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735` with corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Both reports use selector SHA-256
`3e2e9f6e1fb669a2335a0fd2361c92ce7f9e148475bca9e5673537cf126fd4f6`.
The control is the frozen profile 61 adapter and its timeout-free full report from the
[JSON qualification](json-guest-qualification.md#full-original-comparison).
Run each adapter with the original harness and compare the complete ordered `cases` records.

~~~sh
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" \
  --engine "$adapter" --script-profile 61 --timeout 5000 --report "$report"
~~~

| Native artifact | SHA-256 |
| --- | --- |
| Frozen control adapter | `791c3cb4664d08632a528a36f516db21e5fe04bff8d7f4d7683cb60f1ba5034c` |
| Frozen control full report | `006dd57a611774cce4d1f302940ae71bac5b0209fc06de5de3fde9149479cf3b` |
| Candidate adapter | `f2c14f578878f65a5883890537915a99e0ceb4976b6c3f32fedbb2936aef9a66` |
| Candidate full report | `cfddeed9367350da14d964f2a0058eda3408dfffa64d300ec522cf0ab5f66e1d` |

Of 103,719 ordered records, 185 change from unimplemented to passed.
Each changed variant expects a parse-phase SyntaxError and now reports that error with
`harnessEvaluated: 0`.
The total rises from 3,130 to 3,315 passes, and unimplemented results fall from 1,107 to 922.
All other records match, including the JSON-family originals.
The comparison adds parse-negative coverage and records no new positive execution coverage.

### Profile 62 original parse-negative comparison

Replay the 3,954 parse-negative variants with native adapter replies in the
profile 62 [hashbang comparison](script-hashbang-comments.md#native-conformance-evidence).
Use the same pinned Test262 revision and runner request shape, including the
strict directive prefix for non-raw variants and an empty harness list.
The binding-rest initializer rule changes 59 replies from unimplemented to
parse-phase SyntaxError with zero harness evaluations.
Of these, 54 use array binding rest and five use a top-level formal rest parameter.
The other 3,895 replies match the control report.

### Original-harness native replay

The optimized profile 62 adapter at `907f51d78` had SHA-256
`3b71879557483574b4a1abd9f9b47456b62703dffdb91e46d50189b6317c2dc2`.
Against the same pinned selector and corpus as the [applicability
baseline](../../conformance/README.md#profile-62-exact-applicability), exactly 59 of
103,719 case records changed. Each changed from unimplemented to its required
parse-phase SyntaxError before evaluating a harness script. The remaining 103,660
records matched. There were 3,535 passes, 702 unimplemented cases, 33,903 harness
errors, 568 unclassified variants and 65,011 exclusions. No executed original was
classified as a failure. The full report SHA-256 was
`8becffb054505aeff148b1a99cacbf0b58921e10cd6e7aef6438d92ad7591873`.

## Choices for profile review

ECMAScript determines the ordering, scope boundaries, descriptor copying, iterator close
precedence and exceptions specified above. The format, fuel and rollout choices belong to
PigIron.

- A separate profile keeps old code, grants and checkpoint histories usable under their
  original tuples. Reusing format 7 would require a compatibility rule for old readers
  and saved work. The proposed format 8 has no migration path.
- Structured array intervals and typed temporary operands let the verifier derive the close
  order and frame shape from bytecode. A recursive pattern-plan encoding would instead need
  verified subexpression entries and a persisted interpreter cursor. Both must retain early
  selected binding bases.
- Charge object-rest exclusion by comparisons in list order. A keyed set could reduce
  large exclusions, with a different schedule for canonical key insertion and lookup.
  Confirm the schedule and inherited bounds before freezing the profile.
- Land the four binding contexts behind one admission gate. Earlier public admission of a
  smaller subset would need its own frozen profile tuple and unsupported-feature accounting.
