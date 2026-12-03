---
id: script-private-class-elements
kind: registry
target: rust
depends: [private-class-elements, script-classes, script-public-class-elements, ecma262-private-identifiers, ecma262-private-identifier-string-value, ecma262-private-delete, ecma262-private-class-syntax, ecma262-private-environment, ecma262-private-reference, ecma262-private-in]
affects: [PRIVATECLASS-GRAMMAR-1, PRIVATECLASS-ACCESS-1, PRIVATECLASS-INITIALIZE-1, LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1]
---

# Private class syntax and semantics

Tokenize the contiguous `#` and IdentifierName as one PrivateIdentifier.
Preserve the leading hash in StringValue and interpret escapes under the same
IdentifierStart and IdentifierPart rules as ordinary IdentifierName.
Reserved words can follow the hash.
Keep inherited hashbang handling and earlier profile admission.
Compare decoded StringValue without normalization. Reject `#constructor` in a class
element declaration, including an escaped spelling.
The public reserved-name rule does not extend to `#prototype`.

Take all private declarations in the class body before resolving any of its uses.
A duplicate is a parse SyntaxError except for one getter and one setter of the same
name, both static or both instance, with no third declaration.
Apply independent parameter and method early errors, including getter and setter
arity. Private constructors and private names in object literals are unavailable.
The same private name can be declared in different lexical classes. Within a class,
a reference resolves to the innermost declaration of that spelling.
Resolve uses in computed names, methods and their formals, constructor bodies,
initializers, static blocks, and nested ordinary functions and arrows.
The current class's declaration set is in scope throughout the body, including
computed member names and a key reached before the declaration.
The current class's heritage expression sees the enclosing private environment even
while its public class-name binding is in scope.
A lexically nested class's body's own declaration shadows an enclosing one, and its
heritage can still refer to the enclosing one.
An undeclared private identifier is a parse SyntaxError even in unreachable code.
Preserve inherited strict syntax and completion rules.

Admit member and call expression references of the form `base.#name` and the
relational production `#name in rhs` in its In-enabled grammar context.
A bare `#name`, index expression using it as a value, `super.#name` and deletion
of a private reference, including parenthesized deletion, are parse errors.
Inherit the independent gates on optional chaining, operators, destructuring,
tagged calls, generators and async families.
Recognize the private name and its reference shape even inside independently
gated optional chains. Diagnose invalid private names and invalid deletion
targets at parse time before returning the unsupported disposition for a
syntactically valid optional chain.
Where an inherited construct accepts a simple MemberExpression target or call
reference, support a private member under its own reference semantics.
Examples include grouped calls, spread calls, tagged template receivers,
simple and compound assignment, logical assignment where admitted, prefix and
postfix update, and member targets in destructuring and loop heads where admitted.
A grouping that preserves a Reference preserves the receiver. A comma expression
yields a Value, discarding the reference.
Neither private fields nor private methods convert the name using ToPropertyKey.

Evaluate a private member's base and GetValue once before producing the reference.
Reference formation itself has no receiver or brand check.
For plain assignment, evaluate the right side before PutValue.
For compound assignment and update, perform the read before evaluating the right
side or applying numeric coercion, then perform the write as prescribed.
Profile 38 inherits the identifier-only logical assignment gate. A logical assignment
to a public or private member remains valid syntax awaiting implementation.
For calls and tags, get the member before arguments or substitutions and use the
original base as this for the selected guest call.
For `#name in rhs`, evaluate the right side and GetValue once, require an Object
Value, and check for exactly the lexical name on that receiver.
Membership tests do not invoke methods, accessors or prototype lookup.
For GetValue and PutValue, null and undefined fail ToObject.
Other primitives are coercible, but their fresh boxed receivers have no private
elements and therefore yield the same missing-element TypeError.
The transient unobservable box can be elided.
A missing element on an Object throws for reads or writes.
A present field is readable and writable regardless of public descriptors.
A method yields the shared function and throws on writes.
An accessor invokes its matching callable with the actual receiver, or throws for a
missing half. A setter's return is discarded and errors propagate in normal order.

Create fresh private identities for each evaluation, before any execution can
observe the class private environment.
Discovery creates method and accessor functions in class element order with the same
home, strict receiver, lexical context, kind and length as the public counterparts.
Use SetFunctionName with the private description including its hash, and `get ` or
`set ` prefix for an accessor. Private field NamedEvaluation, including nested class
static observation of its name and parenthesized anonymous definitions, uses the same
private description.
A field without an initializer supplies undefined.
A private field initializer runs before attempting the own private addition, including
when the destination already contains the element.
Merge both accessor halves into one private element in the order of the first half.
Share method and accessor functions across the instances of one constructor.

The inherited ClassEnd initializes the class binding and seals its plans before
installing the static private methods and accessors on the constructor.
Install all of them before the ordered static fields and blocks.
Public and private static fields follow their shared source order through that pass.
For each constructor invocation install its private methods and accessors first on the
actual receiver, then process its ordered public and private instance fields.
Use the base, default derived and explicit derived hooks of profile 37.
In derived construction the superclass may supply a replacement Object, including a
frozen Heap Object, a locked Native intrinsic or an admitted exotic Object.
Private addition tests duplicate private identity independently of extensibility,
freeze, seal and ordinary descriptors. The locked host uses the default successful
HostEnsureCanAddPrivateElement for all Object Values, including admitted native and
host-backed values. Public additions still use the inherited own descriptor path.
A derived return that bypasses initialization adds nothing; a replacement supplied
to return does not copy fields already initialized on a different receiver.
A second stamp is detected at the first duplicate addition, after any earlier
observable work allowed by the prescribed order.

An ordinary property with the same spelling cannot expose or affect private state.
Cloning, reflection, prototype traversal, integrity operations and inheritance of
public descriptors do not create a private element on another object.
A subclass instance normally has instance elements installed by its superclass via
construction, while a subclass constructor does not inherit its superclass's static
private elements.
A lexical closure can access branded Objects passed from other compartments, using
its verified home Code and private environment. A shared native receiver keeps a
single Realm identity. Native private associations remain specific to the lexical
class evaluation and cannot confer host authority.

A throwing discovery aborts the class definition and leaves the inner binding
uninitialized. Earlier exposed closures retain that definition's lexical private
identities and see the absence of elements that were never installed.
A heritage failure cannot expose the current class private environment. Closures
created by heritage retain only enclosing private environments. Their ordinary
captures can still contain the new class's uninitialized public binding.
If the static pass throws, completed static changes and a sealed constructor that
already escaped remain observable, including the full instance plan.
A field initializer throw leaves earlier installed elements intact upon guest catch.
An abrupt derived instance initializer leaves the successful derived receiver bind
in place. Persist or roll back with the inherited guest and engine completion paths.
