---
id: script-assignment-patterns
kind: registry
target: rust
depends: [assignment-patterns, script-binding-patterns, script-for-of, script-for-in, script-async-iteration]
affects: [ASNPAT-GRAMMAR-1, ASNPAT-EFFECTS-1, ASNPAT-REST-1, ASNPAT-CLOSE-1, ASNPAT-LOOPS-1, LANG-BINDINGS-1]
---

# Assignment pattern language

For an admitted array or object cover on the left of simple equals, refine to
AssignmentPattern.
Likewise refine the unparenthesized cover in a synchronous for-in or for-of
expression head.
Support empty patterns, elisions, shortcuts, aliases, computed keys, defaults,
nested targets and grammar-permitted rest and trailing commas.
Array rest permits a nested assignment pattern.
Object rest requires a simple assignment target and occupies the final position.
Member leaves include inherited ordinary, private and super reference cases.
Use pinned strict AssignmentTargetType and validate exact cover and rest placement,
contextual Yield/Await/In and lexically resolved private names before execution.
Reject a parenthesized whole or nested destructuring target.
Parentheses may enclose the entire assignment expression.
Parenthesized simple targets keep their assignability but do not satisfy
IsIdentifierRef for default naming.
An anonymous initializer may itself be parenthesized and still qualify for
NamedEvaluation when its target satisfies IsIdentifierRef.
Keep literals and unrelated binding grammars in their inherited roles.
A strict early error must be independently justified by the recognized grammar.

Evaluate and GetValue of the RHS once before evaluating any target, then return
that exact original Value on normal completion.
Initialize no cells and declare no names.
For object destructuring require object coercibility before keys.
Evaluate computed names to a property key once.
For a simple leaf select the target reference before the corresponding GetV
(or before stepping the iterator for an array leaf).
Evaluate nested patterns after extraction and any default.
Evaluate a default only for undefined, including iterator exhaustion.
Use NamedEvaluation for an anonymous default only where the edition identifies
an IdentifierReference, including shorthand.
Preserve the original selected strict reference and the exact error on PutValue.
This includes an unresolvable reference across a getter that creates that name,
and a selected global or lexical environment across intervening guest calls.
A selected global environment performs its strict SetMutableBinding at PutValue:
use a Script lexical binding if present, otherwise require the object
environment's property still to exist before setting it.
Deletion of a selected configurable global property without a replacement
binding therefore gives ReferenceError.
A member retains its receiver and raw evaluated target key.
For a public or super computed target, perform ToPropertyKey at PutValue,
after extraction and any default, with ToObject of the base first.
A computed source property key is converted before evaluating the target.
Capture the super base during target evaluation and use the original effective
receiver at the write. Retain the private name and receiver and apply the normal
private PutValue check at the write. Mutating a target receiver variable, its
prototype, or a key object during extraction must have the specified effects
without recomputing any target expression.
Writes occur in source order and successful earlier writes are visible when a
later guest error is caught.

For object rest select the target before copying, collect excluded property keys
(including symbols) and copy current own enumerable values in specified key order
into a fresh ordinary object in the active realm.
Create data properties, including for accessor sources and keys named __proto__.
For array rest select the simple target before draining, collect values into a
fresh realm array, and then perform the write or nested destructure.
Every array pattern acquires its own iterator, including an empty pattern.
Cache the raw next method at acquisition and obtain return afresh only at close.
Elisions use IteratorStep and observe done without reading value.
IteratorNext sets Done on a throwing call or non-object result.
IteratorStep sets Done on a throwing done lookup or truthy done.
IteratorStepValue also sets Done on a throwing value lookup.
A failure in target selection, default evaluation or PutValue leaves the
iterator's existing Done state intact.
Observe IteratorClose exactly when required by the pattern's outcome and Done
state, including an empty pattern and early normal completion.
On a Throw completion preserve the original error over a throwing return getter,
noncallable return, a failing call or a non-object result.
A normal completion can be replaced by a failing close.
Nested patterns close inside-out and only for their still-live owners.

For synchronous for-of apply the assignment pattern after successful value
extraction and before the body.
Use inherited loop completion and labels, including same-loop continue, and
close the enclosing iterator if assignment throws.
For synchronous for-in destructure the enumerated property key string and retain
the inherited enumeration and completion behavior.
The internal enumerator supplies no guest return hook.
Assignment heads do not introduce per-iteration bindings.
These profile-42 assignment-head rules take precedence over the earlier
for-in and for-of admission exclusions. Earlier profiles retain those exclusions.
Retain for-await and declaration-head admission and evaluation order.
In profile 42, inherited for-await assignment patterns and strict var binding
patterns use the same saved strict Global reference write described above.
Profiles through 41 retain their original Global reference write behavior.

The increment applies in admitted strict Script function, method, and expression
contexts.
Errors from other unsupported features retain their separately attributed status.
Keep the existing SES policy for locked intrinsics and unavailable runtime source
compilation and leave unrelated grammar, value and intrinsic increments outside
this decision.
