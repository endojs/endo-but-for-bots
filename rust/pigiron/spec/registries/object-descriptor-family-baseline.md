---
id: object-descriptor-family-baseline
kind: registry
target: rust
depends: [object-descriptor-guest-family, bigint-operators-test262, script-reflection-keys]
affects: [OBJDESC-QUAL-1, TEST262-SELECT-1, TEST262-RUN-1, TEST262-REPORT-1]
---

# Exact profile 59 Object descriptor baseline

The native optimized adapter from the [profile 59 release evidence](bigint-operators-test262.md)
has SHA-256 `671b9a9d99e1268ce9d3c4fcbdb970e826d8abd14aca2ec48084954ccc43b7a5`.
The unchanged full original report has SHA-256
`e81364f471c4b8cfdebd475c6a451b60cc91ff311ae91016af2298c73bc6f34f`.
Of its 38,163 executed variants, 3,130 pass, 23 fail, 1,107 are unimplemented,
and 33,903 report harness errors.
33,847 harness replies report the same runtime TypeError during initialization
of harness script 1.
The other harness errors report 54 source and 2 artifact limits.
The [prototype override decision](../decisions/prototype-overrides.md) explains
the retained TypeError in the original `sta.js`.
These harness outcomes contribute no body pass.

| Pinned Test262 family | Strict attempts | Harness errors | Other inventory variants |
| --- | ---: | ---: | ---: |
| `Object/getOwnPropertyDescriptors` | 18 | 18 | 18 excluded |
| `Object/defineProperties` | 632 | 632 | 632 excluded |
| `Object/create` | 320 | 320 | 320 excluded |
| `Array/prototype/slice` | 160 | 160 | 166 excluded |

Replaying the pinned `test/built-ins/Object/getOwnPropertyDescriptors/order-after-define-property.js#strict`
with the original harness reproduces `harness-error`.
The existing own-method diagnostic runs all three harness scripts and reaches a
runtime TypeError in the unchanged original body.
The diagnostic reports `failed` and contributes zero official passes.
Its original source uses both Symbol insertion order and RegExp own String order.

## Directed empty-harness probes

Send each Script body below, prefixed with `"use strict";`, to the same adapter
as the `source` field of a JSON message.
Set `harness` to `[]`, `raw` and `async` to false, and `scriptProfile` to 59.

```js
const sym = Symbol('own');
let calls = 0;
const source = { __proto__: null, [sym]: { reachable: true } };
Object.defineProperty(source, 'accessor', {
  get() { calls += 1; return 42; },
  configurable: true,
});
const descriptors = Object.getOwnPropertyDescriptors(source);
const clone = Object.defineProperties({}, descriptors);
if (
  calls !== 0 || Reflect.ownKeys(descriptors).length !== 2 ||
  clone[sym] !== source[sym] ||
  Object.getOwnPropertyDescriptor(clone, 'accessor').get !==
    Object.getOwnPropertyDescriptor(source, 'accessor').get
) throw 1;
```

Profile 59 reports a runtime TypeError.
Node 22.23.4 completes normally.
The equivalent profile 59 control using Reflect.ownKeys and the singular
descriptor reader returns normally without calling the source getter.

```js
const d = Object.getOwnPropertyDescriptor({ x: 1 }, 'x');
if (Reflect.ownKeys(d).join(',') !== 'value,writable,enumerable,configurable') {
  throw 'descriptor order';
}
```

Profile 59 throws the sentinel.
Its actual order is `enumerable,configurable,writable,value`.
The analogous accessor observation is `enumerable,configurable,get,set`.
Node 22.23.4 uses the specified data and accessor orders.

```js
const o = Object.create(null, { x: { value: 1 } });
if (Object.getPrototypeOf(o) !== null || o.x !== 1) throw 1;
```

Profile 59 reports unimplemented.
Node 22.23.4 completes normally.
An independent profile 59 native harden control freezes an ordinary child and
the parent containing an accessor while leaving the accessor's call count zero.
The [large-view harden evidence](native-uint8array-hardening.md) separately bounds
metadata work and backing-page I/O.

The [release inventory](intrinsic-release.md) requires both Object reflection
and indexed collection completeness.
Endo's `packages/ses/src/make-hardener.js` uses the plural reader to walk
descriptors without invoking accessors.
`packages/ses/src/commons.js` uses the read/write pair when copying RegExp
descriptors.
The descriptor family is directly useful to guest code even while the native
hardener already supplies safe traversal.
