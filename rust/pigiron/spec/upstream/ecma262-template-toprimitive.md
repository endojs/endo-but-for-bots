---
id: ecma262-template-toprimitive
kind: upstream
source: ecmascript:spec.html
section: ToPrimitive and OrdinaryToPrimitive
lines: 5039-5094
sha256: 44baeee8f56924ee4f1b2f44a06d7daf4d2deb769ed6f16dfeed81985d6b19ab
affects: [LANG-PROFILE-1, AOT-LOWERING-1]
---

The conversion uses the original receiver and explicit hint for a callable
Symbol.toPrimitive method. Ordinary String-hint conversion consults toString before valueOf.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-toprimitive)
