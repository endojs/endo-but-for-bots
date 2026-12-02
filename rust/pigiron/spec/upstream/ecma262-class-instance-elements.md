---
id: ecma262-class-instance-elements
kind: upstream
source: ecmascript:spec.html
section: Private elements and instance initialization
lines: 6842-7009
sha256: 56d08e9cbf33ec178639b81a614b5f5756909628b724451dfd93f092015502c2
affects: [LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, AOT-LOWERING-1]
---

Private Names label own private elements independently of property keys.
Instance initialization adds private methods and accessors before the fields and preserves
field order.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-initializeinstanceelements)
