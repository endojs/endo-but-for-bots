/*---
description: |
  After lockdown, a Compartment constructed with no endowments has no Intl.
  Intl is an ambient source of host locale, time zone and formatting
  behavior. SES omits it from the shared globals: `Intl` is in none of
  `universalPropertyNames`, `initialGlobalPropertyNames` or
  `sharedGlobalPropertyNames` (packages/ses/src/permits.js), and the draft
  Hardened JavaScript specification says "By default, omit `Intl`"
  (packages/ses/docs/draft-standalone-spec.md).
  The case looks for Intl by name and, where the start compartment has an
  Intl, by identity through everything reachable from the compartment's
  globalThis. A child compartment is in intl-absent-child-compartment.js,
  and the ReferenceError for reading the free variable Intl in
  intl-absent-reference-error.js.
flags: [onlyLockdown]
---*/

const compartment = new Compartment();

assert.sameValue(compartment.evaluate('typeof Intl'), 'undefined', 'typeof Intl');
assert.sameValue(
  compartment.evaluate("'Intl' in globalThis"),
  false,
  "'Intl' in globalThis",
);
assert.sameValue(compartment.evaluate('globalThis.Intl'), undefined);
assert.sameValue(
  Object.prototype.hasOwnProperty.call(compartment.globalThis, 'Intl'),
  false,
  'own property Intl',
);
assert.sameValue(compartment.globalThis.Intl, undefined);

// Everything reachable from the host's Intl, by identity, if it has one.
const hostIntl = new Set();
if (typeof Intl !== 'undefined') {
  hostIntl.add(Intl);
  for (const name of Object.getOwnPropertyNames(Intl)) {
    const value = Intl[name];
    if (typeof value === 'function') {
      hostIntl.add(value);
      if (value.prototype) {
        hostIntl.add(value.prototype);
      }
    }
  }
}

const seen = new Set();
const walk = (value, path) => {
  if (
    (typeof value !== 'object' && typeof value !== 'function') ||
    value === null ||
    seen.has(value)
  ) {
    return;
  }
  seen.add(value);
  assert.sameValue(hostIntl.has(value), false, `host Intl reachable at ${path}`);
  walk(Object.getPrototypeOf(value), `${path}.[[Prototype]]`);
  for (const key of Reflect.ownKeys(value)) {
    assert.notSameValue(key, 'Intl', `property Intl at ${path}`);
    const desc = Object.getOwnPropertyDescriptor(value, key);
    const name = typeof key === 'symbol' ? `[${String(key)}]` : key;
    if ('value' in desc) {
      walk(desc.value, `${path}.${name}`);
    } else {
      walk(desc.get, `${path}.${name}.get`);
      walk(desc.set, `${path}.${name}.set`);
    }
  }
};
walk(compartment.globalThis, 'globalThis');
