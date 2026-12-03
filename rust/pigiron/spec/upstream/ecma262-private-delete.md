---
id: ecma262-private-delete
kind: upstream
source: ecmascript:spec.html
section: Delete operator early errors
lines: 20108-20159
sha256: fed3a8bbe686477cab0547a6bdabf540f56ce0e27e817ff74519aaa16a85b395
affects: [LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1]
---

Deletion of a private reference is an early error, including a parenthesized
expression that preserves the private reference.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-delete-operator)
