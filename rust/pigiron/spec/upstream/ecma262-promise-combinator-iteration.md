---
id: ecma262-promise-combinator-iteration
kind: upstream
source: ecmascript:spec.html
section: Synchronous iterator acquisition, stepping and close
lines: 7158-7357
sha256: 03b10b34a9617aec1e02b38817ff4b8dbfdd0049e3efdcc6a2fc90417c951337
affects: [LANG-ASYNC-1, TURN-ORDER-1]
---

Acquisition captures next. IteratorNext, IteratorStep and IteratorStepValue together
mark the iterator Done on an abrupt step or on exhaustion. Closing an open iterator
performs the return lookup and possible call. An incoming throw takes precedence
over the resulting guest completion.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-iteratorstepvalue)
