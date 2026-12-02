---
id: ecma262-template-tokens
kind: upstream
source: ecmascript:spec.html
section: Template literal lexical components, TV and TRV
lines: 17748-17972
sha256: a88b7217244592dc534b386d1716662be080a324a93651b3cfe2b8cd7e0fb7ce
affects: [LANG-PROFILE-1, AOT-LOWERING-1]
---

Template delimiters select head, middle, tail or no-substitution forms. TV cooks escapes and
omits continuations. TRV retains escape spelling and continuations. Both normalize actual CR
and CRLF to LF.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-template-literal-lexical-components)
