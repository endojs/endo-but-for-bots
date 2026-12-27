/*---
description: |
  Lockdown leaves the start compartment's own Intl in place. `Intl` is not
  among SES's permitted globals or intrinsics (packages/ses/src/permits.js),
  so lockdown neither removes nor hardens it: it stays on the start
  compartment's globalThis with the attributes ECMA-402 gives it (writable,
  configurable, not enumerable), and it is not shared with a new
  Compartment. An engine with no Intl (XS) passes vacuously.
flags: [onlyLockdown]
---*/

if (typeof Intl !== 'undefined') {
  const desc = Object.getOwnPropertyDescriptor(globalThis, 'Intl');
  assert.notSameValue(desc, undefined, 'own property Intl');
  assert.sameValue(desc.writable, true, 'writable');
  assert.sameValue(desc.enumerable, false, 'enumerable');
  assert.sameValue(desc.configurable, true, 'configurable');
  assert.sameValue(typeof desc.value, 'object', 'typeof Intl');
  assert.sameValue(
    Object.prototype.toString.call(Intl),
    '[object Intl]',
    'Intl[Symbol.toStringTag]',
  );
  assert.sameValue(Object.isFrozen(Intl), false, 'Intl is not hardened');
  assert.sameValue(new Compartment().globalThis.Intl, undefined, 'not shared');
}
