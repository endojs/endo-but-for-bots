---
id: ecma262-delete-values
kind: upstream
source: ecmascript:spec.html
section: Strict delete early errors and evaluation
lines: 20111-20153
sha256: 0cdbda0d5875eb0bfaf5a375ffbd52ea08f4b08d347db29edd10a981f1604075
affects: [LANG-PROFILE-1, AOT-LOWERING-1]
---

The delete operator evaluates its operand before checking whether it is a reference.
A non-reference yields true. The strict identifier early error also covers parentheses.
[ECMAScript 2025 delete operator](https://262.ecma-international.org/16.0/#sec-delete-operator).
