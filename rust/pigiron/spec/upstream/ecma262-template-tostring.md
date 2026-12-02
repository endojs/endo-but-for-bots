---
id: ecma262-template-tostring
kind: upstream
source: ecmascript:spec.html
section: ToString
lines: 5676-5700
sha256: f11c245f92a936853987fe2669083fbfc0f77ec87d6300b8358bc79ec97a6ce7
affects: [LANG-PROFILE-1, AOT-LOWERING-1]
---

Abstract ToString rejects a Symbol, uses decimal text for Numbers and applies ToPrimitive
with a String hint for Objects.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-tostring)
