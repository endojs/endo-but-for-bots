/*---
description: |
  The locale-sensitive methods ECMA-262 defines without Intl are side doors
  to host locale data: with ECMA-402 they consult the host's default locale
  and the locales argument. Under lockdown's default `localeTaming: 'safe'`
  (packages/ses/src/lockdown.js), SES replaces each `*Locale*` method of
  every intrinsic with its non-locale counterpart, and `localeCompare` with
  a comparison by code units (the sign of the result) (packages/ses/src/tame-locale-methods.js), so
  a Compartment cannot observe host locale through them. Each assertion
  passes a locale whose answer differs from the locale-free one.
  Not covered: Date.prototype.toString and the local-time getters report the
  host time zone (LocalTZA, ECMA-262), which SES does not tame; that is not
  Intl. BigInt.prototype.toLocaleString is in
  intl-locale-methods-bigint.js.
flags: [onlyLockdown]
---*/

const c = new Compartment();
const e = source => c.evaluate(source);

// ECMA-262 leaves the magnitude to the implementation; only the sign is
// specified. A collation by locale puts 'a' before 'B' and a-umlaut before
// 'z'; code-unit order puts both after.
assert(e("'a'.localeCompare('B')") > 0, "'a'.localeCompare('B')");
assert(e("'\\u00e4'.localeCompare('z', 'de')") > 0, 'a-umlaut and z');
assert.sameValue(e("'a'.localeCompare('a')"), 0, 'equal');
assert.sameValue(e("'i'.toLocaleUpperCase('tr')"), 'I', 'toLocaleUpperCase tr');
assert.sameValue(e("'I'.toLocaleLowerCase('tr')"), 'i', 'toLocaleLowerCase tr');
assert.sameValue(e("(1234.5).toLocaleString('de-DE')"), '1234.5', 'Number');
assert.sameValue(e('(1234567.5).toLocaleString()'), '1234567.5', 'Number default');
assert.sameValue(e("[1234.5].toLocaleString('de-DE')"), '1234.5', 'Array');
assert.sameValue(
  e("new Date(0).toLocaleString('ja-JP', { timeZone: 'Asia/Tokyo' })"),
  e('new Date(0).toString()'),
  'Date toLocaleString',
);
assert.sameValue(
  e("new Date(0).toLocaleDateString('ja-JP')"),
  e('new Date(0).toDateString()'),
  'Date toLocaleDateString',
);
assert.sameValue(
  e("new Date(0).toLocaleTimeString('ja-JP')"),
  e('new Date(0).toTimeString()'),
  'Date toLocaleTimeString',
);
