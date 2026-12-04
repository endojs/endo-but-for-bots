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

## Return statements in strict Script

The Script statement list starts with the ECMAScript grammar parameter `[~Return]`.
Ordinary nested statements inherit it through blocks, branches, loops, switch clauses,
labels and try, catch and finally blocks, regardless of runtime reachability.
Function bodies set `[+Return]`, including ordinary, generator, async and async generator
declarations and expressions, block-bodied arrows, object and class methods, accessors
and constructors.
A class static initialization block starts with `[~Return]` even when the enclosing
class is inside a function.
A function defined inside that block can return from its own body.
After a nested body finishes, the enclosing grammar context governs subsequent statements.
Expression positions, including arrow expression bodies, class field initializers and
formal defaults, retain their expression grammar.
[ECMAScript 2025 Statements](https://262.ecma-international.org/16.0/#sec-ecmascript-language-statements-and-declarations)
and [Class Definitions](https://262.ecma-international.org/16.0/#sec-class-definitions).

For opt-in profile 63, a `return` keyword reached in statement position with
`[~Return]` establishes a parse-phase SyntaxError with zero harness scripts evaluated.
This holds before parsing the return operand and with or without a strict directive.
The classification follows the compiler's existing function-body check and carries a
distinct syntax diagnostic through artifact compilation to the adapter.
Use the parser's token and statement context.
Property names and text in comments, strings, template text or regular expression literals
cannot establish this diagnostic.
Escaped keyword spellings follow the existing reserved-word and property-name rules.
An earlier unsupported production retains its own outcome.
For example, the parser can establish the grammar error in `return import("x");`
as soon as it reaches the statement, while `import("x"); return;` reaches an
unsupported import call first.
Keep existing diagnostic behavior for frozen profiles.

Where the grammar permits a return statement, a LineTerminator between the keyword
and its potential operand ends the statement, including one inside a block comment.
A same-line comment without a LineTerminator allows the following expression to be
the operand.
The existing semicolon insertion rules at a closing brace and at end of input apply.
The restricted production and semicolon insertion leave `[~Return]` unchanged.
[ECMAScript 2025 Return Statement](https://262.ecma-international.org/16.0/#sec-return-statement)
and [Automatic Semicolon Insertion](https://262.ecma-international.org/16.0/#sec-automatic-semicolon-insertion).

The pinned corpus revision `380d42b73e4b386bdd4364655ca130b03c3ba735` contains ten parse
negatives at `test/language/statements/return/S12.9_A1_T{1..10}.js`.
The originals cover Script-level and nested block, do-while, try and catch cases.
All ten strict variants reported unimplemented in the native profile 63 baseline.
Their qualification target is a parse-phase SyntaxError with zero harness evaluation.
The ten sloppy variants are outside strict Script coverage.
This is development qualification evidence and leaves exclusion-ledger review pending.

The full native run at `a4d18266f` compared all 103,719 original case records with
the [profile 63 baseline](../../conformance/README.md#profile-63-exact-applicability).
Twelve strict originals changed from unimplemented to their required parse-phase
SyntaxError with zero harness scripts evaluated.
They were the ten return-statement cases above, `language/global-code/return.js`,
and `language/keywords/ident-ref-return.js`, whose statement begins with `return = 1;`.
The other 103,707 records matched.
The unchanged selector and corpus yielded 3,547 passes, 690 unimplemented cases,
33,903 harness errors, 568 unclassified variants, and 65,011 exclusions.
The native adapter SHA-256 was
`ff5cbcecb15235a348cb94c230f96035367b0a80e9d0191c27697099185da51b`.
The full report SHA-256 was
`6a0e96f7322c67fb2d06c8f2844d7adb84ab273e9ba26e311a66a6b830eaa6e2`.

### Return context qualification vectors

Use a harness that would throw if executed for parse-only observations.
Admitted controls must reach normal parse with zero harness evaluation.
For rows that contain multiple statements, submit the entire row as one Script.

| Source or case | Expected profile 63 observation |
| --- | --- |
| Each of the ten pinned strict originals | Parse SyntaxError |
| `return` at end of input, `"use strict"; return;`, and `if (false) return 1;` | Parse SyntaxError in each case |
| `outer: { return; }`, `while (false) return;`, `switch (0) { case 1: return; }`, and `try {} finally { return; }` | Parse SyntaxError in each case |
| `function f() { return 1; } return;` | Parse SyntaxError after leaving the function |
| `function f() { class C { static { if (false) return; } } }` | Parse SyntaxError inside the static block |
| `class C { static { (() => { return 1; })(); return; } }` | Parse SyntaxError after leaving the arrow |
| `function f() { class C { static { function g() { return 1; } g(); } } return 2; }` | Admitted. Each function can return from its own body |
| `function f() { outer: { try { while (true) { switch (1) { case 1: return 2; } } } finally {} } }` | Admitted through inherited function context |
| `(function () { return; }); function* g() { return 1; } async function a() { return 2; } async function* ag() { return 3; }` | Admitted across function flavors |
| `(() => { return 1; }); (async () => { return 2; });` | Admitted in both block-bodied arrows |
| `({ return() { return 1; }, get x() { return 2; }, set x(v) { return; }, *g() { return 3; }, async a() { return 4; }, async *ag() { return 5; } });` | Admitted across object method forms |
| `class C { constructor() { return; } #m() { return 1; } m() { return this.#m(); } static m() { return 2; } field = () => { return 3; }; }` | Admitted across class method, constructor and field-nested arrow forms |
| `` /* return; */ "return"; /return/.test("return"); `return`; ({return: 1}).return; ({r\u0065turn: 1}).return; `` | Admitted with keyword text and property names |
| `return import("x");` and `import("x"); return;` | Parse SyntaxError for the first and an unsupported import call for the second |
| `function f() { return<LF>1; } function g() { return/*<LF>*/1; } function h() { return/*same line*/1 } f() === undefined && g() === undefined && h() === 1;` with each `<LF>` replaced by a line feed | Admitted. Separate execution observes `true` |
