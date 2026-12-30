/*---
description: |
  The control for intl-absent.js: a Compartment explicitly endowed with
  Intl sees it, so the absence the other case observes is not an artifact of
  how the case looks. Where the start compartment has no Intl (XS), a
  stand-in object takes its place.
flags: [onlyLockdown]
---*/

const endowment =
  typeof Intl === 'undefined' ? Object.freeze({ stand: 'in' }) : Intl;

const compartment = new Compartment({
  globals: { Intl: endowment },
  __options__: true,
});

assert.sameValue(compartment.evaluate('typeof Intl'), 'object', 'typeof Intl');
assert.sameValue(
  compartment.evaluate("'Intl' in globalThis"),
  true,
  "'Intl' in globalThis",
);
assert.sameValue(compartment.evaluate('Intl'), endowment, 'Intl');
assert.sameValue(compartment.globalThis.Intl, endowment);
assert.sameValue(
  Object.prototype.hasOwnProperty.call(compartment.globalThis, 'Intl'),
  true,
  'own property Intl',
);
