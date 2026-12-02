---
id: ecma262-class-this-binding
kind: upstream
source: ecmascript:spec.html
section: Function Environment Record receiver binding
lines: 10890-10944
sha256: fd880f93b4cc95051bec96f83b4dd6b14c7ebaa1f7ee6f2d9f64d4ab6e61d900
affects: [DERIVEDCLASS-RECEIVER-1, DERIVEDCLASS-RECOVER-1]
---

Binding an initialized receiver throws ReferenceError.
Reading an uninitialized receiver also throws ReferenceError.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-bindthisvalue)
