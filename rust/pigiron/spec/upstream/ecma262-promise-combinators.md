---
id: ecma262-promise-combinators
kind: upstream
source: ecmascript:spec.html
section: Promise.allSettled and Promise.any
lines: 48879-49089
sha256: 2952d47c7565e3fb41dae11836c66c5e2b8e25d57d5c633ceeda3f79f657015c
affects: [LANG-ASYNC-1, TURN-ORDER-1]
---

The static methods acquire a capability, obtain its constructor's resolve, then acquire
a synchronous iterator. Element callbacks share an enumeration sentinel. The two
allSettled callbacks also share a per-index once-only flag. The any fulfillment
argument is the capability's actual resolve function. A final any failure builds a
new AggregateError from the collected reasons.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-promise.allsettled)
