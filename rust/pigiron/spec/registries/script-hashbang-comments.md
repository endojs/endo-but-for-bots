---
id: script-hashbang-comments
kind: registry
target: rust
depends: [language, aot, test262, ecma262-hashbang-comments, ecma262-source-text, ecma262-template-lexical-goals]
affects: [LANG-PROFILE-1, AOT-LOWERING-1]
---

# Script hashbang comments

Profile 62 uses InputElementHashbangOrRegExp at the beginning of Script source.
Only literal `#!` at the first source position opens a HashbangComment.
Consume its body through the next LF, CR, LS, PS, or end of input.
Leave the line terminator to the general trivia scanner.
Treat escape spellings and comment delimiters in the body as ordinary characters.
Preserve original source positions and the artifact's full source digest.

A literal `#!` in token position after the first source position is a parse
SyntaxError, including after whitespace, a byte-order mark, a comment, or a
previous hashbang.
Ordinary private identifiers, quoted strings, RegExp bodies, template segments,
and ordinary comments retain their separate lexical rules.
Earlier profiles retain their existing admission of source text.

## Native conformance evidence

The following checks submitted exact source bytes from Test262 revision
`380d42b73e4b386bdd4364655ca130b03c3ba735`, under
`test/language/comments/hashbang/`.
The comparison uses the native compiler from `20d7a3807` as the baseline.
Every parse-negative row used the original parse-negative metadata and ran with
zero harness evaluations.

| Original file | 62 before | 62 after | 61 before and after |
| --- | --- | --- | --- |
| `line-terminator-carriage-return.js` | Unimplemented | Normal | Unimplemented |
| `line-terminator-line-separator.js` | Unimplemented | Normal | Unimplemented |
| `line-terminator-paragraph-separator.js` | Unimplemented | Normal | Unimplemented |
| `not-empty.js` | Unimplemented | Normal | Unimplemented |
| `preceding-hashbang.js` | Unimplemented | Parse SyntaxError | Unimplemented |
| `preceding-whitespace.js`, `preceding-empty-statement.js` | Parse SyntaxError | Parse SyntaxError | Parse SyntaxError |
| `preceding-line-comment.js`, `preceding-multi-line-comment.js` | Parse SyntaxError | Parse SyntaxError | Parse SyntaxError |
| `preceding-directive-prologue.js`, `preceding-directive-prologue-sc.js` | Parse SyntaxError | Parse SyntaxError | Parse SyntaxError |
| `function-body.js`, `statement-block.js` | Parse SyntaxError | Parse SyntaxError | Parse SyntaxError |
| `escaped-bang-041.js`, `escaped-bang-u0021.js`, `escaped-bang-u21.js`, `escaped-bang-x21.js` | Parse SyntaxError | Parse SyntaxError | Parse SyntaxError |
| `escaped-hash-u0023.js`, `escaped-hash-u23.js`, `escaped-hashbang.js` | Parse SyntaxError | Parse SyntaxError | Parse SyntaxError |
| `escaped-hash-043.js`, `escaped-hash-x23.js` | Unimplemented | Unimplemented | Unimplemented |
| `multi-line-comment.js`, `use-strict.js` | Unimplemented | Unimplemented | Unimplemented |

The multi-line original leaves an invalid sequence of adjacent identifiers
after the first line. That sequence still yields a generic parser diagnostic.
The strict profile cannot evaluate the sloppy `with` statement in `use-strict.js`.
Escapes before a literal bang are diagnosed by the inherited identifier lexer.
The original `no-line-separator.js` uses direct eval, so a local literal `#!` checks
EOF at the Script entry point and completes normally in 62.
It is unimplemented at 61 and in the baseline.

Local runtime controls check that guest code after LF, CR, CRLF, LS, and PS runs
and raises the prescribed TypeError, including when the hashbang body contains
a Unicode escape spelling and a multi-line comment opener.
The native evaluator returns Number 42 from ordinary arithmetic following a
hashbang, CRLF, and an ordinary block comment.
Different comment bodies produce different artifact source digests.

## Full original corpus

The optimized native executable at `0c68a19fc` had SHA-256
`efe874cfa441ae8679e5d05c28dd2a530ffca8f6b56f4311a51ed74a158df394`.
The native runner used the [reviewed selector](runtime-compilation-profile62-test262.md)
and pinned corpus `380d42b73e4b386bdd4364655ca130b03c3ba735`.
Compared by case ID and variant with the previous string-literal qualification, four
raw positive variants now complete normally with zero harness scripts, and the repeated
hashbang raw negative now throws its required parse-phase SyntaxError.
The only other changed rows were the 46 explicitly reviewed runtime compilation rulings.
The run recorded 3,476 passes, 761 unimplemented cases, 23 failures and 33,903 harness errors.
A further 568 variants await applicability review and 64,988 are excluded.
