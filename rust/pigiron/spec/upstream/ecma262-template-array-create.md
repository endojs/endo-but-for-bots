---
id: ecma262-template-array-create
kind: upstream
source: ecmascript:spec.html
section: ArrayCreate
lines: 14274-14294
sha256: 283b7e0c31bfd1a58ace9cd7960dc78eb180381d243b305b782a847adb749c5e
affects: [LANG-PROFILE-1, AOT-LOWERING-1]
---

ArrayCreate uses the intrinsic Array prototype by default and creates the own length
property.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-arraycreate)
