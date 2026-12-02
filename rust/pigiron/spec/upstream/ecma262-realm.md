---
id: ecma262-realm
kind: upstream
source: ecmascript:spec.html
section: Realms
lines: 11707-11808
sha256: fa415082e99d640d10550782f46aec7fbc4419e01f4feddf1ed5f02d10c4cd6d
affects: [realm]
---

ECMAScript associates code with a Realm Record containing the intrinsics and host global
environment.
Creating a Realm initializes its own intrinsics.
PigIron adapts Script evaluation to select a compartment's global environment while
using the isolate's shared Realm intrinsics.
[Read the primary source.](https://262.ecma-international.org/16.0/#sec-code-realms)
