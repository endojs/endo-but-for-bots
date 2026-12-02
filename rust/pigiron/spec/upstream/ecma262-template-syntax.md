---
id: ecma262-template-syntax
kind: upstream
source: ecmascript:spec.html
section: Template syntax, early errors, object creation and evaluation
lines: 18883-19139
sha256: b5dbf4f81a66aab50c08969e89926fc0b9ac767e747e9ef9c330e174c87be5eb
affects: [LANG-PROFILE-1, AOT-LOWERING-1]
---

Substitutions admit Expression with In enabled. An invalid untagged escape has a parse early
error. GetTemplateObject looks up the current Realm and Parse Node and otherwise creates two
frozen intrinsic Arrays. Untagged templates convert each substitution with abstract
ToString.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-template-literals)
