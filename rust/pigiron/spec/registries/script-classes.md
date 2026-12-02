---
id: script-classes
kind: registry
target: rust
depends: [language, aot, heap, realm, meter, turn, test262, script-object-methods, script-template-literals, script-wire-evolution, ecma262-class-syntax, ecma262-class-evaluation, ecma262-class-instance-elements]
affects: [LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-RECORDS-1, HEAP-ROOTS-1, METER-SCHEDULE-1, TURN-EFFECT-1, TEST262-RUN-1]
---

# Strict Script class definitions

Class declarations, class expressions, inheritance, public fields and static blocks,
and private elements are ECMAScript 2025 release work.
This registry specifies the first class slice and the order of the remaining work.
The [public base class ABI](script-base-class-abi.md) assigns profile 32 and defines
the bytecode, persistent records, verifier bounds and work charges for this slice.
The inherited Script goal, deterministic Realm, and resource and authority boundaries apply.
Track applicable cases outside the first slice as release work in the Test262 inventory.
No class syntax in this registry is an exclusion from the strict Script release goal.

## First slice: public base classes

### Grammar and early errors

Admit ClassDeclaration and ClassExpression with no ClassHeritage and a body of public
MethodDefinitions and empty elements.
Admit instance and static ordinary methods, getters, setters, and the existing supported
generator and async method forms.
Inherit independent gates on function families and syntax inside expressions and method
bodies, including async generators and `new.target` until their respective profiles.
Apply strict parameter, binding and body validation and inherited limits, including nested
expressions, formal defaults, TDZ, and early errors in unreachable code.
Use the production's actual name and context to distinguish contextual `static`,
`get`, `set`, and `async`; for example `static() {}` is an instance method named
`static`. Allow static, computed, numeric, string, and identifier property names per the
pinned grammar.
[Class grammar and early errors](../upstream/ecma262-class-syntax.md).

Recognize an explicit constructor from the nonstatic uncomputed name whose StringValue
is `constructor`.
Reject duplicate syntactic constructors and a constructor declared as a generator,
async method, getter, or setter.
A static method named `constructor` and a computed instance method named
`constructor` are ordinary methods.
Reject a statically named static `prototype` method at parse time.
A computed static key that evaluates to `prototype` fails at the property definition.
Permit `super` property references in the appropriate lexical method and arrow contexts.
Disallow a direct `super()` call in this slice's constructor or other base class methods.
Keep early errors kind-certified and distinguish them from independent unsupported grammar.

A class declaration introduces a lexical binding, initialized only after successful class
evaluation. It conflicts with other declarations according to the inherited declaration
scope rules and never creates a global object property.
The surviving declaration binding is mutable.
Within a named class, the separate class-name binding is immutable.
Computed keys run while that inner binding is uninitialized.
Anonymous class expressions use the pinned name-inference rules where the surrounding grammar
supplies a name without introducing an inner binding.
[Class definition and declaration evaluation](../upstream/ecma262-class-evaluation.md).

### Evaluation and dispatch

Create one distinct constructor Function and prototype Object per successful evaluation.
Use the locked Realm's Function.prototype as the immediate constructor prototype and
Object.prototype as the immediate instance-prototype parent.
The constructor's own `prototype` is a nonwritable, nonenumerable, nonconfigurable
data property.
The instance prototype's own `constructor` is writable, nonenumerable and configurable.
Define ordinary methods on the chosen home as writable, nonenumerable, configurable
data properties.
Define accessor methods as nonenumerable and configurable, preserving the opposite accessor
where ordinary property definition does so.
Apply SetFunctionName and expected parameter length using existing function metadata
rules. Preserve existing Function.prototype.toString source-availability policy.

Evaluate computed names exactly once, left to right, applying ToPropertyKey before the
next element.
The resulting keys can be Strings or Symbols.
Earlier abrupt completions prevent later names and methods from being evaluated.
Each method uses the exact instance prototype or constructor home for `super`, preserving
the strict call receiver and the live parent lookup.
Attach an explicit constructor's home to the instance prototype.
Initialize the class-name binding after its body elements are ready.
Run no constructor body during definition.

Calling a class constructor as a function throws TypeError before its body executes.
The body runs only through construction, including the bound forwarding path.
An explicit base constructor allocates the ordinary receiver from the effective
new target, uses that receiver in the body, and returns an explicit object result
when supplied, or the receiver otherwise.
A default base constructor has length zero and performs no guest argument iteration
or guest constructor body call.
All other class methods retain method constructibility rules and their ordinary
strict arguments behavior.
The constructor and its methods keep their lexical home compartment.

### AOT and persistence design constraints

Existing `construct_function` delegates the body to `call_function` after allocating
the receiver. A class constructor needs a verified callable role distinguishing its
construct entry from its ordinary call rejection. An object-literal method's existing
home binding or mere possession of a `prototype` property cannot confer class
constructibility.
Record the role through the verified entry and the authenticated heap construction path.
A default constructor needs equivalent explicit role and validation.
Reuse existing ordinary function and object records for ordinary members.
Keep role-specific checkpoint metadata separate from historical closure records.

Use bounded private class-definition state across computed keys, aligned with the
existing verifier discipline for private object builders.
Keep ordinary constructor/prototype references and lexical environment identities
rooted across any Await or Yield in computed keys.
Retain enough metadata to validate the live definition context at restore, including
the verifier-identified construction site, capture scope, and element progress.
On resume continue the pending key or expression without recreating the constructor,
prototype or completed elements.
On guest abrupt completion restore lexical context and preserve preceding observable effects.
On engine, fuel or storage failure use normal delivery rollback.

Verify every class-related entry, instruction, method attachment, and builder
scope for this profile, including instructions that cannot execute.
A verifier and transfer reader must never accept a closure with class-constructor
authority unless the verified Code and its heap/prototype companion authorize that
role and activation layout.
Validate exact referenced entries and saved class-definition roles before any continued
guest execution. Ordinary AOT admission remains a trusted exact-source binding.
Cold lookup should validate bounded selected points and reuse the inherited cache and
grant resolution model.

### First-slice acceptance

| Strict Script | Observable result |
| --- | --- |
| `let k = ''; class C { [(k += 'a')]() { return this; } static [(k += 'b')]() {} } [k, new C().a() instanceof C];` | `['ab', true]` |
| `class C { constructor(x) { this.x = x; } static constructor() { return this; } } const B = C.bind(null, 3); [(new B).x, C.constructor() === C];` | `[3, true]` |
| `class C { static prototype() {} }` | Parse SyntaxError |
| `class C { static ['prototype']() {} }` | Runtime TypeError |
| `class C { [C]() {} }` | Runtime ReferenceError |
| `class C { constructor() { throw 1; } } C();` | Runtime TypeError |
| `class C { constructor() {} 'constructor'() {} }` | Parse SyntaxError |
| `class C { static() { return 1; } }; new C().static();` | `1` |

Also check descriptors and both prototype chains, explicit object and primitive
returns, class declarations after a thrown key conversion, class name inference, each
inherited method kind, and base `super` getter/call receiver behavior.
Verify role, static/instance target, builder bounds, branch targets, and suspension
metadata with negative artifacts and corrupt snapshots.
Run native selected cases and a full strict inventory delta against the predecessor.
Cold restart in SQLite mid-key evaluation and after a class or method first escapes.
Check authenticated grants and transferred class identities in both directions with
Wasm and IndexedDB after native acceptance.
Test exact and one-short fuel for definition, failed key conversion, class call rejection,
and construction after defining the profile's work schedule.

## Subsequent slices

### Derived construction and new.target

Admit ClassHeritage and the corresponding early-error and declaration rules.
Evaluate heritage with the correct public and private lexical environments, then use
constructibility and a single ordinary `prototype` Get in the prescribed order.
Validate the Object-or-null instance-prototype parent; distinguish `extends null`
and a missing heritage clause.
Use the current superclass of the active constructor for direct `super()` and pass
the effective new target unchanged through construction, including bound and native
paths. Add the lexical `new.target` guarantee for constructor and ordinary
function contexts and their arrows.
A derived receiver is a TDZ binding until successful SuperCall binding and can
be initialized only once.
Support object replacement, restrictions on explicit primitive returns and paths that
return without initializing the receiver.
The default derived constructor forwards its actual argument list without accessing
Array iteration.
Check subclasses of admitted built-in constructors together with the inherited
Object/Symbol and integrity behavior.
Cold resume must preserve the initialized or uninitialized receiver when a still-live
lexical closure can observe it.

### Public fields and static blocks

Admit ClassFieldDefinition and ClassStaticBlock with their grammar-specific early errors.
Compute keys once per class evaluation while building the class, then execute the
static fields and blocks in the separate ordered initialization pass.
For each instance, apply public field operations in source order at the prescribed
base entry or after the derived receiver is bound.
Define each field as an own property with the specified descriptor, bypassing inherited
setters. Preserve initializer anonymous function naming, strict this, super, and
block lexical and var environments.
Static elements observe the already initialized class name and class receiver.
Use class-owned AOT initializer entries and validate durable relationships between the
verified plan, constructor, home and captured context.
[Class definition and declaration evaluation](../upstream/ecma262-class-evaluation.md).

### Private names, members and brand checks

Admit private fields, methods and accessors, `obj.#name` operations, and
`#name in obj`.
Resolve declarations and uses by lexical class scope with the prescribed early
errors and permitted same-role accessor pair.
Allocate distinct Private Name identities per evaluation and use own-private element
operations for lookup, addition, assignment and brand checks.
Inherited object lookup, public descriptors, Symbols, ordinary key reflection or
prototype traversal cannot manufacture or observe a private element.
Initialize private methods and accessors before field initialization and preserve
public/private field order. Validate missing brands, repeated private initialization,
primitive receivers, public integrity interactions, accessors, nested classes and
private capture in functions. Store brands and element references as ordinary
durable roots reachable through their authenticated owners and environments.
Include new record traversal and reference validation in explicit transfer.
[Private elements and instance initialization](../upstream/ecma262-class-instance-elements.md).

## Open representation decisions

The first implementation needs an exact class role ABI, builder shape with a bounded
cold restoration proof, and a schedule that covers descriptor writes and frame work.
Later slices must settle new-target and receiver captures, initializer record
layouts, and private environment/element codecs before emitting code that needs them.
Choose those representations against the behavior and bounded verification rules above.
