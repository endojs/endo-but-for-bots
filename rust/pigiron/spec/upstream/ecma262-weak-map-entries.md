---
id: ecma262-weak-map-entries
kind: upstream
source: ecmascript:spec.html
section: AddEntriesFromIterable
lines: 42981-43010
sha256: d0bfdef59a096e31cbea1143ba6696c31beadd1a49cfac0ead4f4e35dfcc4f0b
affects: [WEAK-CONSTRUCT-1]
---

Iteration obtains each entry and reads the two properties before calling the captured adder. Entry or adder abrupt completion closes the iterator.
[Read the primary source.](https://262.ecma-international.org/16.0/#sec-add-entries-from-iterable)
