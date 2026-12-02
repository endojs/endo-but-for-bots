---
id: ecma262-generator-objects
kind: upstream
source: ecmascript:spec.html
section: Generator Objects
lines: 49638-49952
sha256: 08de95147eb0d8c4c32066f45a84f290baa30160fb3c4bb83cb94439540b832c
affects: [LANG-COMPLETION-1, HEAP-EXECUTION-1, INTRINSIC-V13-SHAPE-1]
---

GeneratorValidate distinguishes the source generator brand, rejects executing generators and
preserves the state of a receiver rejected by a borrowed method.
GeneratorResume and GeneratorResumeAbrupt dispatch Normal, Return and Throw.
GeneratorYield suspends the activation and returns the supplied iterator result object.
[Read Generator Objects.](https://262.ecma-international.org/16.0/#sec-generator-objects)
