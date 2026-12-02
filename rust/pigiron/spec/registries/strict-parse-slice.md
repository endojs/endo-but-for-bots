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
