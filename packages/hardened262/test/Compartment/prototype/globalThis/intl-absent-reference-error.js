/*---
description: |
  After lockdown, reading the free variable Intl in a Compartment constructed
  with no endowments throws a ReferenceError, as reading any unbound
  identifier does (ECMA-262 GetValue on an unresolvable reference), both in
  sloppy and strict code. intl-absent.js checks that Intl is not reachable;
  this case checks that its absence looks like any other absent global.
flags: [onlyLockdown]
---*/

const compartment = new Compartment();

assert.throws(ReferenceError, () => compartment.evaluate('Intl'), 'sloppy');
assert.throws(
  ReferenceError,
  () => compartment.evaluate('"use strict"; Intl'),
  'strict',
);
