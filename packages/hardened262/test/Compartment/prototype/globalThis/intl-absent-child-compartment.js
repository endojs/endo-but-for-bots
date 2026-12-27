/*---
description: |
  After lockdown, a Compartment constructed with no endowments inside an
  unendowed Compartment has no Intl either: the child inherits nothing from
  its parent's start compartment. See intl-absent.js for the citations.
flags: [onlyLockdown]
---*/

const parent = new Compartment();
const child = new parent.globalThis.Compartment();

assert.sameValue(child.evaluate('typeof Intl'), 'undefined', 'typeof Intl');
assert.sameValue(
  child.evaluate("'Intl' in globalThis"),
  false,
  "'Intl' in globalThis",
);
assert.sameValue(
  Object.prototype.hasOwnProperty.call(child.globalThis, 'Intl'),
  false,
  'own property Intl',
);
