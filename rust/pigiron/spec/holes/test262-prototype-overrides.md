---
id: test262-prototype-overrides
kind: hole
about: [INTRINSIC-SHAPE-1, TEST262-RUN-1]
found-by: checker
class: decision
status: open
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

Measure the own descriptor on `Object.prototype`, the assignment outcome, the own
descriptor on `T.prototype`, and the behavior of a second unrelated object in the same Realm.
Check the result on a cold restart.
See the [owner decision](../decisions/prototype-overrides.md) for the policy alternatives.
