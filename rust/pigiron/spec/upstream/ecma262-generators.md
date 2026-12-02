---
id: ecma262-generators
kind: upstream
source: ecmascript:spec.html
section: Generator Function Definitions
lines: 24156-24414
sha256: ddae392ccd153e95664265277191f35b068fc9050a166261e8e8950c6a330bde
affects: [LANG-PROFILE-1, LANG-COMPLETION-1, LANG-BINDINGS-1, AOT-LOWERING-1]
---

Generator function calls perform declaration instantiation before selecting the generator
object's prototype and suspending before body evaluation.
The synchronous delegation loop passes through nonfinal iterator result objects, sends a
single argument to the captured next method, and checks return and throw methods on demand.
[Read Generator Function Definitions.](https://262.ecma-international.org/16.0/#sec-generator-function-definitions)
