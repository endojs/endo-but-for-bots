---
id: ecma262-private-reference
kind: upstream
source: ecmascript:spec.html
section: GetValue, PutValue and MakePrivateReference
lines: 4482-4591
sha256: 5d4046db7fc61d3417be71c8ddc5e921f56e273f83a3d6fcc0100822915515ec
affects: [LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1]
---

Private reference creation uses its lexical name and base Value. Its operations
perform ToObject before the private lookup, without public property-key conversion.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-makeprivatereference)
