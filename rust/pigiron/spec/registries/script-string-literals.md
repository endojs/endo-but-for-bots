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
