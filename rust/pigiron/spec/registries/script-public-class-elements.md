---
id: script-public-class-elements
kind: registry
target: rust
depends: [public-class-elements, script-classes, script-derived-classes, script-arguments-object, script-object-methods, ecma262-public-class-elements, ecma262-public-class-element-grammar, ecma262-class-evaluation, ecma262-class-instance-elements, ecma262-class-construct]
affects: [PUBLICCLASS-GRAMMAR-1, PUBLICCLASS-DEFINITION-1, PUBLICCLASS-CONSTRUCT-1, PUBLICCLASS-CONTEXT-1, PUBLICCLASS-QUAL-1]
---

# Public class element semantics

## Syntax and error order

Apply the pinned ClassElement and FieldDefinition productions in a strict class
declaration or expression, including independently supported heritage.
Admit public literal and computed names, optional field initializers and the prescribed
field semicolon or automatic semicolon insertion.
Disambiguate contextual `static`, `get`, `set`, and `async` by production, including
`static;`, `static = 1;`, `static() {}`, and `static {}`.
Use PropName for the early errors: the uncomputed StringValue `constructor` is forbidden
on an instance field, and `constructor` and `prototype` are forbidden on a static field.
A computed field can produce any of these keys.
Existing statically reserved method names and constructor detection stay independent.
Private elements and unsupported function families retain their release-work gates.

Apply ContainsArguments to initializer and static-block bodies, including lexically
nested arrows and computed names, with the upstream production-specific boundaries.
A property name `arguments` is distinct from an IdentifierReference `arguments`.
Nested ordinary functions and method bodies have their own function context.
Apply the pinned Contains SuperCall early errors, resetting at the upstream function
and class boundaries. Property access with `super` is allowed.
Parse a computed field name in the enclosing context. Its admitted AwaitExpression and
YieldExpression use the enclosing function's usual execution and suspension rules.
Parse the field RHS under the pinned ES2025 production `Initializer[+In, ?Yield, ?Await]`.
For example, `let await = 1; class C { x = await; }` in ordinary strict Script uses
an IdentifierReference. The same bare `await;` in a field in an enclosing async body
lacks the operand required by the inherited `+Await` grammar and is a SyntaxError.
Arrows and nested functions apply their own grammar parameters according to their productions.

The field initializer runs in a separate synchronous function context.
If a valid initializer under the inherited grammar directly contains an AwaitExpression
or YieldExpression in code executed by that synthetic entry, report unsupported syntax
for this staged profile before emission, including on unreachable paths.
This includes direct suspension in a nested class's heritage or computed key when that
expression would run in the initializer entry itself.
An independently admitted nested async function or generator may suspend in its own entry.
Keep pinned grammar errors and unsupported execution distinct. The release goal retains
these cases for resolution against the pinned standard.
Check the static block's StatementList with Return disabled, the pinned Contains
`await` restriction, and the incoming grammar contexts reset.
The static block starts a fresh label and break/continue context.
Check duplicate lexical declarations and conflicts between lexical and var declared names
using the block productions, including their top-level var-scoped function declarations.
Check these errors before evaluation even in unreachable code.
[Grammar and static semantics](../upstream/ecma262-public-class-element-grammar.md).

### Informative implementation history

The TC39 class-fields proposal intended synchronous initializers and described
`await` and `yield` as unavailable there even within async functions or generators.
That history informs the execution boundary. Grammar classification follows the pinned
edition. [TC39 class-fields proposal](https://github.com/tc39/proposal-class-fields#execution-of-initializer-expressions).

Node v22.23.4 with V8 12.4.254.21-node.57 parses bare `await` as an identifier in an
async function's field initializer and rejects `await 1` and `yield 1` in the
corresponding async or generator field contexts. These observations are implementation
differences from the pinned grammar and secondary evidence.

## Definition and initialization

Evaluate heritage and form constructor and prototype using the inherited base or derived
rules.
Process all nonconstructor elements in source order, ignoring empty elements.
Methods and accessors are defined immediately.
Compute every field key exactly once with the inherited ToPropertyKey, retaining its
String or Symbol identity. A block adds a static plan entry without running its body.
Keep field initializers and blocks associated with their class capture environment.
An earlier key or method failure stops discovery and prevents the entire static pass.
Computed names run before inner class-name initialization, including computed names
textually after a static block. The outer class declaration is also in TDZ at this point.

After discovery, restore the enclosing lexical scope, initialize the immutable inner
class-name binding when present, and seal the instance plan on the constructor.
Then execute the static fields and blocks in their relative source order.
Use the constructor as the receiver and home throughout.
A static field runs its initializer before attempting creation of its own data property.
For example `static ['prototype'] = f()` calls `f` before failing the incompatible
descriptor definition. A computed static method with the same key fails during discovery.
A static block does declaration instantiation, evaluates its own statement list,
discards its statement value, and leaves its own var and lexical environments.
Guest closures can retain those environments independently of later blocks.
A successful static pass returns the constructor and permits initialization of an outer
class declaration or completion of the containing expression.

A static element may call `new this()`, construct via the initialized inner name,
or call a method defined later in the source.
Those calls see all methods and the complete instance plan, plus any static effects
already performed. Recursive construction does not re-run static initialization.
After a static throw, propagate the original exception, skip later static operations,
and leave the outer declaration unevaluated or uninitialized as appropriate.
An escaped constructor keeps the initialized inner name, methods, earlier effects
and usable instance plan even when the throw is caught in the same turn or retained
across turns.
[Class evaluation](../upstream/ecma262-class-evaluation.md).

## Construction and execution context

For a base explicit constructor, resolve and allocate the actual receiver using the
effective new target, then initialize fields before declaration or formal
instantiation. A throwing initializer prevents parameter defaults and the body.
The default base constructor initializes the same plan on its freshly allocated receiver.

For an explicit derived constructor, let every successful SuperCall construct the
selected superclass with the inherited actual arguments and effective new target.
After construction returns, perform the existing current-state check and bind the
shared receiver. Then immediately run instance initialization of the active derived
constructor on the returned object before the SuperCall returns to guest code.
This holds for SuperCall in formals, spread, and lexically nested arrows. A failed
second bind has no field pass. A failed field pass leaves the successful binding and
prior effects observable, including to a catch or another arrow.
Returning a replacement object without a successful SuperCall does not initialize that
class's instance fields.
Default derived construction forwards the argument list directly, then initializes its
own plan on the result before returning it.
Bound and Reflect.construct dispatch retain the selected constructor's plan even when
receiver allocation uses a different effective new target.
[Constructor execution](../upstream/ecma262-class-construct.md).

Initialize fields in relative instance source order. Evaluate an initializer once per
applicable receiver, or use undefined when there is none. Then attempt
CreateDataPropertyOrThrow with writable, enumerable and configurable all true.
Use inherited own descriptor compatibility and exotic object behavior, including
the rules for special array and indexed properties. Inherited setters are bypassed.
An abrupt initializer or failed define prevents later fields.
Duplicate fields and collisions with configurable methods or data properties follow
ordinary successive own definitions.
[Instance element operations](../upstream/ecma262-class-instance-elements.md).

A synthetic entry is synchronous, has its own strict nonlexical this and undefined
`new.target`, and uses the defining class environment. Its home is the instance
prototype for instance fields and the constructor for static fields and blocks.
A super property reference reads the current parent of that home and uses the actual
receiver. Arrows inherit these semantics, including when called after the element's
call returns. Nested ordinary functions reset them in the ordinary way.
Fields evaluate an AssignmentExpression with the pinned GetValue or NamedEvaluation
rules. Name an anonymous function, arrow or class using the actual field key, including
the inherited Symbol and anonymous-class name rules. The name is in place before the
anonymous class's static initialization.
Field initializers have no observable argument instantiation. Apply the static block's
FunctionDeclarationInstantiation rules in its own environment, including the ordinary
strict zero-actual-argument case. No source construct admitted by this slice can read
the block's arguments binding.
[Field and static-block definition and execution](../upstream/ecma262-public-class-elements.md).
