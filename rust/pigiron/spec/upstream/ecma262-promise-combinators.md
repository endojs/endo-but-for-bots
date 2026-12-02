---
id: ecma262-promise-combinators
kind: upstream
source: ecmascript:spec.html
section: Promise.allSettled and Promise.any
lines: 48879-49089
sha256: 9b0c1e34ac8dc822a8b37d41030d4dd5766c5c24aa917473bcb60f6033c8b20c
affects: [LANG-ASYNC-1, TURN-ORDER-1, INTRINSIC-V14-ID-1, INTRINSIC-V14-SHAPE-1]
---

The static methods acquire a capability, obtain its constructor's resolve, then acquire
a synchronous iterator. Element callbacks share an enumeration sentinel. The two
allSettled callbacks also share a per-index once-only flag. The any fulfillment
argument is the capability's actual resolve function. A final any failure builds a
new AggregateError from the collected reasons.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-promise.allsettled)
