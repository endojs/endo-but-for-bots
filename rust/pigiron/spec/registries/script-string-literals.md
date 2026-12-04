---
id: script-string-literals
kind: registry
target: rust
depends: [language, aot, test262, ecma262-string-literal-grammar]
affects: [LANG-PROFILE-1, AOT-LOWERING-1]
---

# Strict Script string literals

Profile 62 certifies errors encountered while scanning a single- or double-quoted
StringLiteral in the Script lexical goal.
The grammar and SV are pinned in [String Literals](../upstream/ecma262-string-literal-grammar.md).
A missing closing quote, unescaped CR or LF, malformed hex or Unicode escape,
or Unicode escape above U+10FFFF is a parse-phase SyntaxError.
The strict profile also rejects LegacyOctalEscapeSequence and
NonOctalDecimalEscapeSequence, including in function directive prologues.

Single escapes, non-escape characters, and zero with no following decimal digit
are valid.
A backslash followed by LF, CR, CRLF, LS, or PS contributes no code units.
Unescaped LS and PS are permitted within either quote form.
Unicode escapes retain lone UTF-16 surrogate units and encode supplementary code
points as a pair.
The ordinary string certificate also applies inside template substitutions.
Template segments, regular expression bodies, and comments retain their own
lexical goals.

## Native qualification

The [pinned cases](strict-string-profile62-test262.tsv) identify all 34 strict originals that
changed at revision `20d7a3807` under the selector used for the declaration comparison.
All 34 changed from `unimplemented` to a parse-phase SyntaxError before harness evaluation.
Their frontmatter requires this exception and phase.
The other 103,685 original case records matched exactly, including adapter replies.
The native total moved from 3,437 to 3,471 passes and from 800 to 766 unimplemented cases.
Both runs recorded 33,903 harness errors and 23 failures.

The optimized native executable SHA-256 was
`1443e4df9c54b8385412c9b588db2072a37565ad5d4d02a7cc8d8c9852ccfcdc`.
The corpus was `380d42b73e4b386bdd4364655ca130b03c3ba735` and the selector SHA-256 was
`85528f864bcbac9a8ae8f6807c3c2af202cd3ffff0987e5c36a0192882406b3b`.
