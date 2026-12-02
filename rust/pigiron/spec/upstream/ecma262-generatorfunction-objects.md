---
id: ecma262-generatorfunction-objects
kind: upstream
source: ecmascript:spec.html
section: GeneratorFunction Objects
lines: 49430-49534
sha256: eff4df578f44a58cb17f1de81645bad1d176a09e5b5c84ea17f573fee5c8764d
affects: [INTRINSIC-V13-ID-1, INTRINSIC-V13-SHAPE-1, LANG-OBJECTS-1]
---

The shared GeneratorFunction prototype is an ordinary noncallable object.
Each syntactic generator function has its own prototype object whose parent is the shared
Generator prototype.
The dynamic constructor link is subject to the existing locked realm decision.
[Read GeneratorFunction Objects.](https://262.ecma-international.org/16.0/#sec-generatorfunction-objects)
