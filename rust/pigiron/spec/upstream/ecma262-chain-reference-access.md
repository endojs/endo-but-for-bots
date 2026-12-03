---
id: ecma262-chain-reference-access
kind: upstream
source: ecmascript:spec.html
section: GetValue, PutValue and GetThisValue
lines: 4482-4567
sha256: 36655c8911e7a48a319ad6b4f2909b3072952bae42f1117c9a5b26845f24c4e0
affects: [CHAIN-ASSIGN-1, LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1]
---

GetValue checks the base before converting a public key and retains the
converted key in the Reference Record for the later PutValue.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-getvalue)
