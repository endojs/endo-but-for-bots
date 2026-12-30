/*---
description: |
  BigInt.prototype.toLocaleString in an unendowed Compartment after lockdown
  ignores its locales argument, as intl-locale-methods.js checks for Number.
  ECMA-262 (BigInt.prototype.toLocaleString) reserves the two optional
  parameters for ECMA-402 and says an implementation without it "must not
  use those parameter positions for anything else". SES's locale taming
  (packages/ses/src/tame-locale-methods.js) replaces the method with
  BigInt.prototype.toString, which reads the first argument as a radix,
  so 'de-DE' throws a RangeError. Number.prototype.toLocaleString gets a
  special case there; BigInt does not.
flags: [onlyLockdown]
---*/

const c = new Compartment();

assert.sameValue(c.evaluate("(12345n).toLocaleString('de-DE')"), '12345', 'locale');
assert.sameValue(c.evaluate('(12345n).toLocaleString()'), '12345', 'default');
