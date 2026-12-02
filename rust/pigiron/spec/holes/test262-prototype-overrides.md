---
id: test262-prototype-overrides
kind: hole
about: [INTRINSIC-SHAPE-1, TEST262-RUN-1]
found-by: checker
class: decision
status: resolved
applied: [intrinsic-manifest, test262]
---

# Strict assignment to an inherited frozen method stops harness initialization

The pinned Test262 `harness/assert.js` executes on its own.
The next support file, `harness/sta.js`, assigns `Test262Error.prototype.toString`.
The target inherits a nonwritable data property from the locked Object prototype.
Strict assignment throws a guest TypeError before the test being measured starts.

```js
'use strict';
function T() {}
T.prototype.toString = function () { return 'T'; };
```

## Resolution

The [owner decision](../decisions/prototype-overrides.md) retains the frozen data
property and the original conformance harness for the current profile.
The [guest regression](../../tests/inherited_frozen_method.rs) checks the TypeError,
the absence of an own method, the canonical prototype descriptor, and lookup by an
unrelated object before and after reopening SQLite.
The upstream harness failure remains visible in the [Test262 results](../../conformance/README.md).
