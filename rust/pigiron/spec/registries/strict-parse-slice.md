# First strict Script early-error checks

The source admission boundary may identify an established ECMAScript early error before
lowering support exists. Add an independently testable front-end slice for strict `delete`.
Its supported expression statements include simple identifiers, string and Number literals,
parenthesized expressions, ordinary member access, calls and unary delete.
Allow comments, the strict directive prologue and empty statements.
Use ECMAScript identifier-reference classification; `this` and literal keywords are values.
Parentheses around a reference retain its classification.
A delete of an unqualified identifier is a parse-phase SyntaxError, including through nested
parentheses. Deleting a property, call result or literal has no such early error.
An unrecognized construct has status unsupported. Bytes in strings or comments never
introduce a delete expression.
Check both forms with and without the strict directive; all PigIron Scripts are strict.
A positive parse observation alone cannot certify runtime completion.

Use Unicode 16.0.0 ID_Start and ID_Continue for native and Wasm builds, plus the
ECMAScript additions dollar sign, underscore and the two join controls in identifier parts.
Decode IdentifierName Unicode escapes before checking the represented code point.
Treat literal and escaped spellings of a valid identifier identically for the delete rule.
The [Unicode source data](https://www.unicode.org/Public/16.0.0/ucd/DerivedCoreProperties.txt)
has SHA-256 `39d35161f2954497f69e08bdb9e701493f476a3d30222de20028feda36c1dabd`.

## Strict function binding names

A function declaration or function expression in strict Script cannot bind the name `eval`
or `arguments`.
This applies to ordinary functions, async functions, generators and async generators.
Compare the decoded binding identifier so Unicode escapes have the same effect as literal
spelling.
Report a parse-phase SyntaxError before harness execution, including when the relevant
function form lacks lowering support.
Distinct binding names, property names, anonymous functions and text inside comments or
strings do not establish this early error.
The adapter regression checks admitted controls and valid forms that still lack lowering
support.
[ECMAScript 2025 identifier early errors](https://262.ecma-international.org/16.0/#sec-identifiers-static-semantics-early-errors).

The `strict-function-name-development` Test262 shard selects the ten strict parse negatives for
these binding names.
It covers ordinary and async declarations and expressions, plus async generator expressions.
The pinned corpus also includes ordinary cases with a function-body directive and ordinary
sloppy positive controls marked `noStrict`.
Those variants remain outside this strict Script shard.
On native profile 16, all ten selected variants reported unimplemented before the binding
name check and passed after it.
This shard is development evidence and leaves the exclusion ledger review pending.

## Strict assignment targets

Use the parsed expression form to decide whether assignment, an update, or an
expression-form `for-in` or `for-of` head has a valid target.
Check the target during source admission so a proved early error reports a parse-phase
SyntaxError with zero harness scripts evaluated, even when lowering is unavailable.
A syntactic form the parser cannot classify remains unsupported.
[ECMAScript 2025 AssignmentTargetType](https://262.ecma-international.org/16.0/#sec-static-semantics-assignmenttargettype).

A simple target is an identifier reference or a property reference, including computed,
private and `super` properties where the surrounding grammar permits them.
In strict Script, compare the decoded identifier name and reject `eval` and `arguments`,
including inside parentheses and in destructuring leaves.
Property names such as `object.eval` and `object.arguments` remain valid.
Parentheses preserve a simple target, as in `((x)) = 1` and `++(object.key)`.
A call expression alone is invalid, while a property reference on a call result is simple.
An optional chain is invalid as a target, including a property suffix within that chain.
A property access outside a parenthesized optional chain, as in `(object?.key).value`,
is a simple target.
Literals, `this`, `new` expressions, function and class expressions, and recognized operator results
such as conditional and comma expressions are invalid targets.
Apply the strict rule with and without a directive prologue.
The Annex B compatibility cases for call expressions and the sloppy identifier controls do
not establish behavior for strict Script.
[ECMAScript 2025 update expression early errors](https://262.ecma-international.org/16.0/#sec-update-expressions-static-semantics-early-errors).

Compound assignment, logical assignment, and prefix and postfix updates require a simple
target.
For plain `=` and expression-form iteration heads, an unparenthesized array or object cover
must parse as an assignment pattern.
Check its targets recursively, with defaults allowed on assignment elements and elisions
allowed in array patterns.
A rest element is terminal and has no default or trailing comma.
Object rest requires a simple target, while array rest also permits a nested assignment
pattern.
A parenthesized array or object does not supply a pattern, as in `([x]) = rhs`.
Grouping the entire assignment `([x] = rhs)` and grouping simple leaves `[(x)] = rhs`
are valid.
Iteration declarations follow their own binding grammar.
Keep postfix line-terminator rules and expression precedence when identifying a target.
[ECMAScript 2025 assignment early errors](https://262.ecma-international.org/16.0/#sec-assignment-operators-static-semantics-early-errors).
[ECMAScript 2025 iteration early errors](https://262.ecma-international.org/16.0/#sec-for-in-and-for-of-statements-static-semantics-early-errors).

The pinned Test262 directory `test/language/expressions/assignmenttargettype` contains
310 strict Script parse-negative variants and five strict Script positive controls.
The development shard selects all 310 negatives.
In two of them, `import.meta` is already an early error under the Script goal.
An ordinary property chain such as `obj.import.meta` remains a simple reference.
Six module parse negatives and three `noStrict` positives lie outside strict Script coverage.
The Annex B directory contains separate compatibility cases.
The corpus includes both direct and parenthesized forms and uses the parse-phase observation
for negatives.
Positive parse controls establish admission only, and runtime success requires a separate
execution observation.
[Development shard and native results](../../conformance/README.md#strict-assignment-target-early-errors).
