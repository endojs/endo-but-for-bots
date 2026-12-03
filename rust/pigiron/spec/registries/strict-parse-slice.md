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
