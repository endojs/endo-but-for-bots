---
id: script-bindings-and-operators
kind: registry
target: rust
depends: [language, aot, heap, realm, meter, turn, object-descriptors, intrinsic-manifest, test262]
affects: [LANG-PROFILE-1, LANG-BINDINGS-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, LANG-COMPLETION-1, AOT-FORMAT-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-ROOTS-1, HEAP-EXECUTION-1, METER-SCHEDULE-1, METER-HARDEN-1, METER-BOUNDARY-1, TURN-EFFECT-1, BROWSER-PARITY-1]
---

# Script bindings, ordinary constructors and update expressions

The guest contract follows the pinned [ECMAScript 2025 source](../upstream/ecma262.md),
particularly [GlobalDeclarationInstantiation](https://262.ecma-international.org/16.0/#sec-globaldeclarationinstantiation),
[FunctionDeclarationInstantiation](https://262.ecma-international.org/16.0/#sec-functiondeclarationinstantiation),
[BlockDeclarationInstantiation](https://262.ecma-international.org/16.0/#sec-blockdeclarationinstantiation),
[MakeConstructor](https://262.ecma-international.org/16.0/#sec-makeconstructor),
[relational operators](https://262.ecma-international.org/16.0/#sec-relational-operators),
and [update expressions](https://262.ecma-international.org/16.0/#sec-update-expressions).
It extends the [protected Script slice](script-exceptions.md).
These assignments are provisional until implementation and independent verification agree.

## Admission and declaration instantiation

Admit simple `var` declarations with optional initializers and comma-separated declarators
in Script and ordinary and async function bodies and their admitted nested statements.
Admit `var` in classic for initializers, with the initializer grammar's `In` parameter.
The binding lives at the containing function or Script, including when the declaration
occurs after a return or inside an untaken branch, Block, switch, catch or loop.
Use strict early errors on the whole source, including unreachable code. Each scope's
LexicallyDeclaredNames must be unique and disjoint from the VarDeclaredNames specified
for that grammar production. The formal parameter list remains simple and unique and its
names are disjoint from the function body's lexical names. Preserve the protected slice's
catch parameter restrictions. Repeated var names, parameter/var collisions and repeated
direct Script/function-body hoistable declarations are valid when there is no lexical
conflict. A function declaration directly in a strict Block or switch is lexical to that
statement list. Reject strict single-statement declaration placements that require Annex B.
Destructured declarations and iterable loop heads require separate admission.

At the profile 62 admission boundary, certify duplicate lexical names and conflicts
between lexical and var-declared names in Script, function, and block statement lists.
Certify conflicts between function formals or catch parameters and the corresponding
body declarations under their own name rules.
Apply the lexical uniqueness and body var conflict rules to recognized lexical loop heads.
The certificate covers only a rule proved by the recognized grammar and preserves
existing specialized diagnostics and earlier profile behavior.
The Test262 adapter reports certified errors before evaluating any harness script.

A strict Statement cannot begin with the `function` token or the same-line token pair
`async function`. The strict LabelledItem early error also prohibits a labelled function
declaration. Blocks and switch clauses instead contain StatementLists, which permit
hoistable declarations. A parenthesized function expression is a valid statement.
[ECMAScript 2025 §14.5](https://262.ecma-international.org/16.0/#sec-expression-statement),
[§14.13](https://262.ecma-international.org/16.0/#sec-labelled-statements)

The strict admission boundary reports a second default, duplicate case-block lexical names,
and an overlap between case-block lexical and var-declared names as proved syntax errors.
The case block shares lexical declarations across all clauses, including unreachable clauses.
A nested block has its own lexical declarations, while its var declarations contribute to the
case block unless they are inside a nested function.
Repeated var declarations in the case block are legal.
The Test262 adapter reports these proved errors as parse-phase `SyntaxError` before it
evaluates any harness script.
Unrelated errors within a selector or clause keep their own classification.
[ECMAScript 2025 §14.12](https://262.ecma-international.org/16.0/#sec-switch-statement)

Instantiate all bindings before evaluating a statement list. Direct Script/function-body
functions with the same name select the last declaration. Among selected functions preserve
the order of their last occurrences in source. For the remaining var names preserve first
occurrence in source order. For a function invocation initialize simple parameters first,
then create only missing var cells with undefined. Direct body functions use those same
variable-environment cells and replace existing parameter values of the same name.
Create the body lexical environment with its TDZ cells before creating hoisted closures,
so the closures capture the actual parameter/var and body lexical cells. Block and switch
hoisted functions initialize their mutable cells before the first statement and, for switch,
before case tests after discriminant evaluation. This uses the existing block scope prologue.
A var initializer performs ordinary assignment at the declaration site in source order.
A declarator without an initializer does no runtime write. Declaration evaluation has Empty
statement completion. Classic for with var reuses the same cell on every iteration.
Retain the existing per-iteration cell copies for `let`.

A Script checks the persistent compartment global environment before executing its body
or instantiating any bindings. For each lexical name, reject conflicts with existing lexical
or tracked var/function declarations or a nonconfigurable own global property. For each
var-scoped name reject an existing global lexical binding. For each selected function, an
absent own descriptor requires extensibility, and an existing descriptor must be configurable
or a writable enumerable data property. For each remaining var name an existing own
descriptor suffices, otherwise require extensibility. Report these declaration conflicts
with the ES2025 SyntaxError or TypeError for the failing check, through the Script's guest
abrupt completion path. Parser/admission errors remain distinct. Checks use own metadata
and never call an accessor or consult an inherited property.

After preflight, create the Script lexical TDZ cells, then the selected functions, then the
remaining var bindings. A new own global property from a declaration is writable, enumerable
and nonconfigurable. A selected function replaces a configurable own descriptor with these
attributes, and changes only the value of an eligible nonconfigurable own data property.
An existing own var property keeps its descriptor and value until ordinary guest writes change
it. Record both var and function declarations in the global environment's declared-name set.
Resolution checks local and global lexical cells first, then uses the global object record.
In particular a global var has a property alias and a global lexical declaration has its own
cell. Lexicals can shadow inherited or configurable undeclared own global properties.
A strict unresolved write throws ReferenceError and never creates a declaration or global
property. The unresolved-identifier rule for bare `typeof` applies to a direct identifier
operand. With an update operand, a failed GetValue throws before the outer typeof runs.

## Ordinary functions and object operators

Admit named ordinary function expressions in addition to existing ordinary function forms.
Create one immutable initialized self cell in a fresh scope outside the invocation's
parameter/var and body lexical scopes. Capture the self scope on the closure and initialize
the cell with that closure. A nested closure can retain the self cell, outer code cannot
resolve it, and strict writes to the self binding throw TypeError. A parameter or inner
lexical of the same name shadows the self cell. Keep the explicit name and existing
NamedEvaluation rules distinct in metadata. Anonymous ordinary expressions used directly
as var initializers or as a default-free lexical initializer or identifier assignment take
the inferred name without creating a self cell. A statically named object property can use
its property key for NamedEvaluation.

Each ordinary function created by a declared or expression form is callable and constructible.
Give it the approved shared ordinary function prototype and its ordinary name and length
properties. Eagerly create a fresh mutable ordinary prototype object for it with the shared
Object prototype. The function's own `prototype` has attributes writable, nonenumerable,
nonconfigurable. The prototype object's own `constructor` points to the function with
attributes writable, nonenumerable, configurable. These are ordinary descriptors subject
to subsequent guest writes and hardening. Async functions retain their existing
nonconstructible behavior and have no corresponding own `prototype`.

For `new F(args)` get the callee and arguments in ES2025 order, then test constructibility.
For an ordinary constructor, read `F.prototype` once through normal property access.
Use that value when it is an object, or the approved Object prototype of the constructor's
home realm otherwise. Create the receiver with that prototype and run the same verified
closure body used by an ordinary call, with the receiver as its strict this.
A returned object, including a callable object, replaces the receiver. A primitive return
or fallthrough yields the receiver. A throw escapes with the exact original value after
the usual protected-region routing. Existing native constructors retain their own
[[Construct]] semantics. Creating a receiver does not mutate the constructor or its
prototype object. Preserve identity and realm authority when calling an ordinary closure
or using it as a constructor after restart.

Lower `instanceof` and `in` at relational precedence. Evaluate both operand values
left to right. For `in`, require an object right operand before converting the left
operand with ToPropertyKey. Use HasProperty, including inherited properties and supported
exotic own-property rules. Checking presence does not read the property's value or
invoke an accessor. A hole and an own property holding undefined are distinct.
For `instanceof`, require an object right operand, get its `@@hasInstance` method
and call it with the right operand as receiver and the left operand as argument when
present. Apply ToBoolean to its result. Otherwise require callable right operand and
perform OrdinaryHasInstance. The shared Function prototype's `@@hasInstance` uses
the same OrdinaryHasInstance operation. Respect the bound-function rule for any admitted
bound callable. In ordinary prototype inspection, return false for a primitive left
operand before accessing `prototype`, then require the right operand's `prototype` to
be an object and compare it by identity against the left operand's prototype chain.
Use the canonical manifest edges for native objects and ordinary stored edges for heap
objects throughout the same walk.
Route getter, method and prototype-operation failures through the ordinary guest throw path.
Use the realm's canonical well-known symbol and native method identity. Their guest
reachability through reflection is governed by the intrinsic manifest. An own symbol
key and a string spelled `Symbol.hasInstance` are distinct property keys.

## Update expressions

Admit all four forms on valid strict simple assignment targets: identifier and dot or
computed member references, including permitted parentheses. Postfix requires no
intervening LineTerminator. Preserve ASI and existing lexical-token rules. Reject strict
invalid targets, including call expressions, optional chains and names `eval` and
`arguments`, before emitting an artifact.
Resolve the reference and get its value once. GetValue of a computed reference converts
its key after the base coercibility check and updates the reference to retain that key
under [GetValue](https://262.ecma-international.org/16.0/#sec-getvalue).
Use the original receiver and this converted key for both read and write. Preserve an
identifier's selected lexical cell or global record across callbacks.
Apply ToNumeric to the retrieved value once, add or subtract one in its numeric type,
then PutValue through the same strict reference. Return the new numeric value for prefix
or the old numeric value for postfix, only after PutValue succeeds. Number computations
use binary64, including signed zero and NaN. BigInt uses integer one when admitted by
the numeric slice. A Symbol conversion fails under the applicable numeric contract.
All get, conversion and write failures are abrupt, with later phases skipped.
An update does not retain internal reference objects across instructions or checkpoints.

## Portable format, persistence and fuel

Assign `strict-bindings-slice-v1` wire version 1, profile ID 5, Script goal 1, required
feature mask 31, checkpoint format 5, and work schedule `pigiron-script-work-5`.
Reuse profile 4 framing, region tables, capture layouts and inherited instructions except
as specified here. Profiles 1 through 4 retain their exact tuples and semantics. Profile 5
requires a fresh checkpoint or separately specified migration. Opening an old checkpoint
under its original tuple still uses its original semantics. The reader cannot relabel a
grant, artifact, closure or saved frame to make it compatible with the new tuple.

| Hex | Instruction | Immediate and stack effect |
| --- | --- | --- |
| 3e | InstantiateBody | The binding payload of EnterScope (lexical count and entries), then a u32 function count and pairs of name constant index and function index, then a u32 remaining var count and name constant indices. All indices and counts are u32. Zero stack effect. |
| 3f | UpdateName | Mode byte, then u32 name constant index. Push the result. |
| 40 | UpdateMember | Mode byte. Pop receiver and unconverted key in that stack order and push the result. |

Operands follow the existing little-endian wire conventions. Mode bytes 0 through 3
denote prefix increment, prefix decrement, postfix increment and postfix decrement
respectively. Append binary discriminators 13 for Instanceof and 14 for In to opcode
25 hex. In profile 5, bit one of the existing function flag word indicates explicit
expression self binding and requires a nonempty name operand. The Script entry has
a zero word. Bit zero retains the Async meaning. This slice sets the self bit only on
ordinary functions. The flag changes neither the record size nor the closure encoding.

Require exactly one InstantiateBody at each entry offset zero and forbid incoming
branches to it and its use as a protected-region entry. It is the lexical opener for
the body layout, including use in protected transfer destinations or frame validation.
Remove the legacy DeclareGlobalFunction instruction from this profile's admitted wire.
Validate all name operands, function indices, bounds and constant uses before execution,
including unreachable code and instruction tails. Lexical, function and remaining var
entries have distinct names within and across their tables. The function-name metadata
must agree with the table name, and the selected function entries are distinct,
nonzero and lack the expression self flag. Bound the combined declaration entries
for a body under the existing binding limit. The compiler owns source-dependent
ordering and declaration selection, and the verifier validates operand structure, stack
effects and control-flow legality independently. Both updates and new binary operators
have guest abrupt edges after consuming operands and before pushing a result, following
the protected-region rules. InstantiateBody may raise a guest throw on Script preflight
before any region is active.

Use the existing scope and cell records. For a function, the parameter environment
holds the union of parameter and var-scoped names. Derive the expected layout from
verified metadata and InstantiateBody. For a named expression, the captured scope
prefix ends in its single initialized immutable self cell pointing to that exact
closure. Require these layouts where validating an activation or saved continuation,
including subsequent block opener paths. Global declaration membership uses the existing
Execution point key `script-function-name/` plus the compartment u64 in big-endian
order and the identifier's UTF-8 bytes. The marker remains the exact byte 01.
Its meaning includes global var names in profile 5. It retains no guest Value.

Use the existing property descriptor space for global data and prototype-related own
properties. Profile 5 encodes an explicit data descriptor as tag 0a, an attribute byte,
and one complete canonical heap Value. Bits zero, one and two respectively encode
writable, enumerable and configurable. Reject reserved bits, an invalid Value and
trailing bytes. Legacy plain Values denote all three attributes set and retain their
short encoding. Use tag 0a only for other combinations. Keep tags 08 and 09 for accessors
and function metadata respectively, and keep the existing metadata encoding for name
and length when materializing a function.
For receivers allocated by ordinary construction with a nondefault prototype, use a Heap
point key with prefix byte 07 and object identity in big-endian form. Prefix 06
remains the well-known Symbol.species property key. The prototype record holds one
canonical heap Value, which must resolve to a compatible heap or
canonical native object. An absent record uses the current kind-derived default.
Do not write redundant default overrides. If a separately admitted operation can set a
prototype to null, the same record accepts canonical Null under that operation's rules.
Verify any traversed edge and reference kind before use, and treat a malformed record,
invalid identity or cycle as engine/storage corruption. Preserve the existing prototype
depth quota and account for an override in reachability, harden and checkpoint transfer.
Use the same descriptor and prototype interfaces for reads, writes, HasProperty, ordinary
instance checks and reflection. An instance retains the edge used at its creation even
if the constructor's own prototype property later changes.

Inherit schedule 4 and its instruction, guest-call, allocation, string and property
costs, applying them to profile 5's work. Debit one credit per name visited for each
distinct declaration-instantiation pass before the name's checks or writes. Use the
ES2025 pass order and the verified table order within each pass. Debit one per added
cell before staging it, in addition to the name visit. Use normal function allocation,
capture and metadata costs when instantiating a hoisted closure. Check binding, lexical-depth,
capture, allocation, call-depth and prototype-depth quotas before each phase begins
variable work. A failed quota check aborts the delivery before the corresponding
allocation, invocation or prototype step. The self scope counts toward the existing closure capture limit. Each
prototype allocation counts toward the guest object allocation quota. Charge the self scope,
its cell and the ordinary function prototype object using ordinary allocation and
definition costs, including descriptor creation. The new instructions each have
the usual one-credit instruction debit. Updates then use one ordinary reference-read
debit, applicable conversion and callback debits, and one strict-write debit in that
order, stopping at an abrupt result. Construct uses the ordinary prototype lookup
and receiver allocation debits before calling the function.
HasProperty, the instance-method lookup, and the ordinary instance prototype lookup each
use one lookup credit and one per traversed prototype edge before following it. The
OrdinaryHasInstance walk uses one per traversed edge, including the terminating link
to null when reached, with no property lookup debit for identity comparison.
Cache state and storage adapter do not affect guest debits. Stage each operation in
the current delivery overlay and discard it under the inherited delivery rollback
contract on infrastructure, quota or fuel failure.

### Native harden work

Schedule 5 uses the [graph traversal debits](../decisions/fuel-model.md) with its
inherited one-credit native dispatch.
At the call instruction, the self-edge and child fixture costs 12 credits and the
aliased accessor fixture costs 8 credits.
A budget one credit below either total reaches the final prototype slot debit.
Instructions before and after the call account for their own credits.
Use the inherited string copy charge when returning a primitive string.

Charge two credits before each distinct nonterminal node, one before each own
descriptor, one per object-valued data edge or present accessor edge, and one
before reading the prototype slot.
Discover each nonterminal target once, queue it in FIFO order, and visit own keys
in ECMAScript order with getter before setter and prototype last.
Charge even when a node was already shallow frozen or an edge points to a
previously discovered object or to a manifest-certified terminal.
A host callable endowment uses the same node and prototype charges, with no own
descriptors. It is outside the manifest certificate.
The node charge covers the staged integrity transition.

Exclude Map entries, backing bytes, integer-indexed view elements, virtual String
properties, and Promise internal state from the traversal.
Check the existing per-object own-key quota before collecting the key list.
The queue and visited set each admit up to 65,536 identities, checking the queue
limit before enqueueing, and the visited limit before the node debit.
Move entries from the queue to the visited set when node processing begins and
retain visited entries through the end of the call.
The ordinary prototype depth check applies before freezing the preflighted graph.
Fuel and quota exhaustion roll back the active delivery, including any harden
writes staged before later execution exhausts fuel.

## Implementation handoff

The [String wrapper records](script-string-objects.md) specify indexed descriptors,
boxing and point reads for the captured UTF-16 data.
The [indexed descriptor rules](script-indexed-descriptors.md) specify Uint8Array
definitions, Array length conversion and sparse truncation.

- Compiler and wire verifier cover whole-source declaration classifications and conflict
  sets, prologue order and encoding, strict target grammar, relational precedence,
  protected layouts and old profile rejection. The verifier owns artifact checks
  independently of the trusted lowering.
- VM and heap own global preflight and property aliasing, invocation and declaration
  cells, descriptor-backed closure creation, the shared constructor and operator
  semantics, metering, and durable scope, descriptor and prototype verification.
- Library and realm supply the manifest identities and descriptor APIs. The pinned
  official harness additionally exercises ordinary String conversion, Function.prototype.call,
  Object.prototype.toString, and Array map and join for diagnostics. JSON.stringify
  is used when JSON is present. These use the library contracts and the runner's
  documented print endowment.
- Runner verification uses exact source bytes from the pinned Test262 commit for
  assert.js, sta.js and the async-only doneprintHandle.js. Run the harness as guest
  code in the selected test realm before the test body. Include a positive assertion,
  an intentionally failing assertion, array comparison, an error of the wrong
  constructor identity, and both successful and failed async completion. Compare
  failures, identities and emitted markers. The harness and its diagnostic paths
  exercise the same admission, frame and runtime operations as any Script.

## Independent vectors

Here `emit` appends one externally observed scalar after successful publication.
The cases produce the same ordered observations with site-local assertions.

| Requirement | Fixture | Expected |
| --- | --- | --- |
| LANG-BINDINGS-1 | `function f(a) { emit(a); if (false) { var t = 9; } emit(t); var a; return; var t = 3; } f(7);` | Emits 7 then undefined. Both repeated declarations of t share one initialized cell. |
| LANG-BINDINGS-1, LANG-FUNCTIONS-1 | `function f(p) { emit(p()); function p(){return 1;} function p(){return x;} let x = 3; }` then call under a catch. Separately move the call after the initializer. | The first call throws ReferenceError before emit because the last p captures the live TDZ cell. The second emits 3. |
| LANG-BINDINGS-1 | Across separately admitted Scripts, establish an own lexical name and a var property. Redeclare the var without initializer, then try declaring let with its name. Repeat with var colliding with an earlier lexical, a configurable undeclared own property, and a sealed global missing the requested var. | Repeated var keeps its value and property alias. Cross-script declaration collisions throw before any body effect. Configurable undeclared own property may be shadowed by lexical. The missing var on a sealed global gives TypeError. |
| LANG-BINDINGS-1 | `{ let v; if(false) { var v; } }`, `function f(x){let x;}`, `if(false) function f(){}`. Separately `{ f(); function f(){emit(4);} }`. | First three are early errors. Last emits 4 and leaves f unavailable outside the block. |
| LANG-BINDINGS-1, LANG-FUNCTIONS-1 | Save closures from different iterations of classic for var and let loops. Save `var q = function self(n){return n ? self(n-1) : self;}`, alias it and reassign q, then invoke the alias. | Var captures the final shared value. Let captures its iteration's value. Named recursion returns the exact aliased closure. Self is unresolved outside the function and strict assignment to its binding throws from within it. |
| LANG-OBJECTS-1, HEAP-EXECUTION-1 | `function F(x){this.x=x;return 0;}` save F, its original prototype, and `new F(3)`. Add a property to that prototype, publish, reopen, replace `F.prototype`, then allocate again. | Old instance retains x, inherited property and original constructor identity. Old instance no longer passes the current F instance check. The new one does. Both own prototype-related descriptors retain their specified flags before and after restart. |
| LANG-FUNCTIONS-1, LANG-OBJECTS-1 | Constructor returns a retained callable, then in another call a primitive. Give the constructor a primitive prototype. Repeat construction with an async function and side-effectful argument. | The callable replaces the receiver. Primitive return uses the receiver with shared Object prototype. Ordinary instanceof of that receiver against the constructor throws TypeError, while a primitive left operand yields false. Construction of the async function throws TypeError after the argument effect. |
| LANG-OBJECTS-1 | Define an inherited accessor that throws, check its key with in, then check a key with coercion side effects against a primitive right operand. Give an ordinary RHS object an own callable @@hasInstance that checks its receiver and returns a truthy object. | Presence succeeds without the getter. The second in throws TypeError before key coercion. Instanceof calls the own method with the right receiver and returns true. |
| LANG-OBJECTS-1, LANG-COMPLETION-1 | Evaluate `obj[key()]++` where key evaluation emits 1, its result's key conversion emits 2, the inherited getter emits 3 and returns an object whose valueOf emits 4 and returns -0, and the inherited setter emits 5 and saves its received value. Then let the setter throw a retained token. | First trace 1, 2, 3, 4, 5, with the original object as receiver for both accessors. The assigned value is 1 and postfix returns -0. Repetition throws the exact token and produces no update result. |
| LANG-PROFILE-1, LANG-BINDINGS-1 | `let x = '4'; emit(x--); emit(--x); x\n++x; emit(x);` and separately `++f()`, `eval++`, `const c = 1; c++`, `typeof missing++`. | Emits 4, 2, 3. The line break separates a postfix candidate into a new prefix statement. The next two fixtures are early errors. Last two throw TypeError and ReferenceError at runtime respectively. |
| AOT-VERIFY-1, AOT-RESTART-1 | Mutate an artifact's update mode, declaration count/name, selected function index, unknown flag, self flag with an empty name, or branch target to the prologue. Corrupt an instance's persisted prototype edge. | All malformed artifacts fail verification and the malformed edge fails through the storage channel before dependent guest work. Older tuples reject the new artifact encoding. |
| METER-BOUNDARY-1, TURN-EFFECT-1, BROWSER-PARITY-1 | Publish a closure and receiver. In later delivery, exhaust fuel during global name preflight, then in separate attempts during update conversion and receiver allocation before construction. Retry each with the control budget across native and browser. | Failure preserves the prior checkpoint and exposes no staged effects. Retry has matching fuel, observations and identities with the uninterrupted control. |
| METER-HARDEN-1, METER-BOUNDARY-1 | Commit a cyclic root with a self-edge and one empty child, each with the ordinary intrinsic prototype. Run `harden(root);` in a new delivery. Separately give a null-prototype root one own accessor whose getter and setter alias a manifest callable. | The complete Scripts consume 18 and 14 credits respectively. For the cyclic graph, 15 credits exhaust at the child's prototype slot and 17 exhaust after the call. A cold retry with 18 freezes both objects, and a repeated call costs the same. For the aliased accessor, 11 credits exhaust at the null prototype slot. |

## Native library execution

The VM implements the following ECMAScript 2025 operations for the canonical identities
in the [intrinsic manifest](../nodes/intrinsic-manifest.md).

- A call of String with no arguments returns the empty string. With a Symbol
  argument it returns SymbolDescriptiveString. With any other argument it
  returns ToString of that argument, including the string conversion hint and
  any abrupt completion. An explicit undefined argument produces "undefined".
- String.prototype is the canonical String exotic object with an empty
  [[StringData]] slot. String.prototype.toString and String.prototype.valueOf
  both return thisStringValue of the receiver, which accepts a primitive String
  or an object with [[StringData]] and throws TypeError otherwise. A primitive
  String property lookup sees its own virtual length and indexed descriptors
  before continuing at String.prototype, with the primitive as the receiver
  for inherited accessors. Length counts UTF-16 code units. Each in-range
  canonical index holds one code unit and is enumerable, nonwritable and
  nonconfigurable. Length is nonenumerable, nonwritable and nonconfigurable.
  ToObject on a String primitive creates a fresh String exotic object with
  that StringData and prototype String.prototype, with its virtual indices
  ordered before length. Construction converts the input with ToString
  (empty string when omitted), selects the prototype via NewTarget and creates
  a fresh String exotic object. A non-object NewTarget prototype falls back to
  the canonical String.prototype. Construction with a Symbol throws TypeError.
- Function.prototype.call requires a callable receiver and forwards the
  first argument as thisArgument, or undefined if absent, and the remaining
  arguments as the argument list. Return the target call's result or abrupt
  completion. Function.prototype[@@hasInstance] returns OrdinaryHasInstance
  of the receiver and first argument, with absent argument treated as
  undefined. Both native objects have distinct identities.
- Array.prototype.map and Array.prototype.join are generic. Both start with
  ToObject of the receiver and LengthOfArrayLike. Map then requires a callable
  first argument, creates the destination via ArraySpeciesCreate, and visits the
  captured range in order. For each present index, including inherited ones,
  it reads the value and calls the callback with value, index and the converted
  receiver and with thisArgument equal to the second argument or undefined.
  It creates a data property for the returned value at the matching index
  and returns the destination. Join converts a supplied non-undefined
  separator with ToString, using a comma otherwise. It gets all indices in
  order and returns the joined string. Null and undefined contribute empty
  strings; other values undergo ToString. Both propagate abrupt completions.

- **LANG-OBJECTS-1, LANG-FUNCTIONS-1** — In an installed VM, String() is "", String(undefined)
  is "undefined", and String(Symbol.iterator) is "Symbol(Symbol.iterator)".
  Both String methods return "" with String.prototype as receiver and throw
  TypeError with an ordinary object lacking [[StringData]] as receiver.
  A String primitive with code units
  0xd83d and 0xde00 has length 2 and index 0 holds only 0xd83d.
  Two calls to ToObject on that primitive yield distinct wrappers whose
  prototype is String.prototype and whose initial own keys are "0", "1",
  "length", in order. String.prototype.valueOf with either wrapper as receiver
  returns the original two code units.
  Map over an array of length 3 with an own value 7 at index 1 only, using a
  callback returning value plus index, returns an Array of length 3 with an
  own value 8 at index 1 only. Join on that input with separator "|" returns
  "|7|". A strict receiver-returning function called via Function.prototype.call
  with argument 7 returns 7. The canonical hasInstance method returns false
  when called with a noncallable ordinary object as its receiver.

## Native profile 62 declaration qualification

The [changed case list](strict-declaration-profile62-test262.tsv) covers the 122 strict
parse-negative originals whose disposition changed at revision `ad2920ce9`.
Each previously received `{"status":"unimplemented"}`.
Each now receives `{"harnessEvaluated":0,"phase":"parse","status":"throw","type":"SyntaxError"}`,
matching its frontmatter.
All other case records matched in full across the 103,719-variant inventory.

The optimized native executable SHA-256 changed from
`cb6d5b5ad9f7131fa29797ea6ca7a1efe37ff0b57e68a8d94ca491b7590ad812` to
`9b1dbe62db95be7a98a5fcb9dceb5df975a11a6a73e2482410792d9805095c20`.
Both used corpus `380d42b73e4b386bdd4364655ca130b03c3ba735` and selector SHA-256
`85528f864bcbac9a8ae8f6807c3c2af202cd3ffff0987e5c36a0192882406b3b`.
The new original run reported 3,437 passes, 800 unimplemented cases, 33,903 harness
errors and 23 failures.
The inventory retained 64,942 exclusions and 614 variants awaiting applicability review.
