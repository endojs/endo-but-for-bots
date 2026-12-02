---
id: ecma262-promise-combinator-iteration
kind: upstream
source: ecmascript:spec.html
section: Synchronous iterator acquisition, stepping and close
lines: 7158-7357
sha256: a88296d2b9b9d2e88c466f881c6d693b141e45345ee9abdc1e0fc9dde8f57eee
affects: [LANG-ASYNC-1, TURN-ORDER-1]
---

Acquisition captures next. IteratorNext, IteratorStep and IteratorStepValue together
mark the iterator Done on an abrupt step or on exhaustion. Closing an open iterator
performs the return lookup and possible call. An incoming throw takes precedence
over the resulting guest completion.
[Read the pinned language edition.](https://262.ecma-international.org/16.0/#sec-iteratorstepvalue)
