---
id: ecma262-class-bound-forwarding
kind: upstream
source: ecmascript:spec.html
section: Bound function Call and Construct
lines: 14161-14205
sha256: e089875c441af61fe281c774672b30d2383ead46d20718e566e250450eab8428
affects: [LANG-FUNCTIONS-1, LANG-OBJECTS-1, BASECLASS-ROLE-1, BASECLASS-CREATE-1, BASECLASS-CONSTRUCT-1]
---

Bound construction prepends the arguments and substitutes its target only when the active new target is the bound function.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-bound-function-exotic-objects-construct-argumentslist-newtarget)
