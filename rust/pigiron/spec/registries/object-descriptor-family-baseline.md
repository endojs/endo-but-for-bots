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

## Native descriptor-family replay

The `object-descriptor-family-development` shard selects the already applicable
strict originals in five Object method directories.
The two runs share 2,401 case IDs in the same order.
The ID list, with one UTF-8 ID per line and a final LF, has SHA-256
`4179e8a56d1a7013a2e827d656ae5174b4cdc8666e4163f8a3680dce1912df7c`.
Before-and-after inventories match all 103,719 ordered case records and both
summary objects, including the 38,163 selected variants.
Array `slice` remains in its existing inventory scope.

Every focused original still stops at the original `sta.js` initialization
with TypeError on profiles 59 and 60.
The complete focused official case ledgers match.
Only the separate own-method diagnostic changes the existing inherited
`Test262Error.prototype.toString` assignment in `sta.js` to an own definition.

| Test262 family | Attempts | Diagnostic passes 59 → 60 | Failures 59 → 60 | Harness errors, each | Unimplemented 59 → 60 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Object.create | 320 | 12 → 251 | 31 → 32 | 37 | 240 → 0 |
| Object.defineProperties | 632 | 63 → 321 | 302 → 44 | 267 | 0 → 0 |
| Object.defineProperty | 1,123 | 600 → 600 | 125 → 125 | 398 | 0 → 0 |
| Object.getOwnPropertyDescriptor | 308 | 130 → 130 | 176 → 176 | 2 | 0 → 0 |
| Object.getOwnPropertyDescriptors | 18 | 1 → 10 | 14 → 5 | 3 | 0 → 0 |
| Total | 2,401 | 806 → 1,312 | 648 → 382 | 707 | 240 → 0 |

The [diagnostic change ledger](object-descriptor-family-test262-delta.tsv) records
all 509 changed case replies and the source SHA-256 for each upstream original.
The other 1,892 cases match every diagnostic field and adapter reply.
Profile 60 gains 506 diagnostic passes, with no previous passes lost.
The same optimized executable selecting profile 59 reproduces all 2,401 baseline
diagnostic records.
The original `order-after-define-property.js` diagnostic now passes with its
unchanged RegExp and Symbol operations.
The 707 diagnostic harness errors are unchanged.
A diagnostic pass alone can reflect an expected TypeError even when a method
is absent, as in profile 59's `exception-not-object-coercible.js` plural-reader case.
Directed checks separately exercise successful method calls.

Three diagnostic changes still stop before the expected assertion.

| Original strict case | Changed reply and dependency |
| --- | --- |
| `Object/create/15.2.3.5-4-5.js` | Unimplemented becomes ReferenceError after the descriptor-map getter references disabled global `Function`. |
| `Object/defineProperties/15.2.3.7-2-9.js` | TypeError becomes ReferenceError after the same getter dependency is reached. |
| `Object/getOwnPropertyDescriptor/15.2.3.3-4-19.js` | The descriptor for newly admitted `Object.defineProperties` is returned. The assertions expect writable and configurable attributes on the shared intrinsic, contrary to the fixed lockdown rules. |

The residual plural-reader failures are three Proxy cases and two cases that tamper
with frozen intrinsics.
The bulk definition and create residuals include disabled Date, JSON, Function and
Proxy and writes to locked Math, Error or Array prototype state.
The directed function-map receiver probe succeeds on profile 60 without referring
to the disabled global `Function`.
No diagnostic pass contributes to the official conformance denominator.

### Directed Script replays

All 11 [directed probe bodies](object-descriptor-family-probes.tsv) complete
normally on profile 60, with the expected behavior independently checked in
Node 22.23.4.
The probes check data and accessor field order, descriptor field conversion
order, accessor identity and inertness, own `__proto__` and Symbol
keys, pre-application collection, rejection without partial application, function
property map receivers, null prototype creation, and String and Uint8Array
index descriptors.
The explicit undefined `Object.create` control completes normally on both profiles.
These probes use independently authored strict Script and an empty harness.

### Full official replay

The fresh profile 59 run reproduces its prior full report byte for byte.
The profile 60 full run matches all 103,719 ordered case records and both release
and execution summaries, including original metadata, applicability, exclusions,
outcomes and exact adapter replies.
All 2,401 focused original records also match their respective full-run records.

| Native profiles | Attempted | Passed | Failed | Harness errors | Unimplemented | Excluded | Unclassified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 59 and 60, each | 38,163 | 3,130 | 23 | 33,903 | 1,107 | 64,942 | 614 |

Both full runs recorded zero timeouts and exited with status 1.
The release gate remains unsatisfied.

### Reproduction

Use Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735`, tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`, and an
optimized native adapter with `conformance-cli`.
The measured host was Darwin arm64 and Node 22.23.4 with a 5,000 ms adapter timeout.
Set `profile` to 59 or 60, `engine` to the corresponding saved executable, and
`corpus_dir` to the pinned tree.
Run from the repository root.

```sh
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile "$profile" \
  --shard object-descriptor-family-development --report "/tmp/descriptors-$profile-original.json"
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile "$profile" \
  --shard object-descriptor-family-development --diagnose-own-method \
  --report "/tmp/descriptors-$profile-own-method.json"
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile "$profile" \
  --report "/tmp/descriptors-$profile-full.json"
```

For each directed ledger row, prepend the strict directive to its decoded
`strictBodyJson` and send it with `harness: []`, `raw: false`, `async: false`
and the selected `scriptProfile` to the same native adapter.

| Focused evidence | SHA-256 |
| --- | --- |
| Pinned profile 60 optimized native adapter | `605af44974ee28d47fd27b2cf86d862a270fef4d53314831926d0001736964bc` |
| Runner and selection policy | `bf9a1dc0f4685ce2b91288f60d07953ecffdd38d543b2ca4d080f15dc688a79a` |
| Profile 59 focused original report | `65797ecf2d5e2a041501442cee7f74137009b4c34b701bc445da69304862d293` |
| Profile 59 focused own-method report | `4f9ed801ab5c9fe8011a649f7319cc093dd7bff9704effa5e7fb621b98d69633` |
| Profile 60 focused original report | `5829a0954591b8348c63caebc35c60cfbc04491c66c18dd0a2da0d8b08560c4a` |
| Profile 60 focused own-method report | `7e00051cf67222f240f2024eb35ff1fdb0ee97cbbaf38006e42167b5f9d0adad` |
| Profile 60 full original report | `484a14bc105c7761e510018900945667637e661b2c7ab90f0fd8a335b5f4149c` |
| Full original comparison | `876d2a03d30a0608797e51640144ebf698a945b5ca93957a0b2d2539081990b6` |
| Profile 60 directed raw replies | `8090f18735f1e5f2f43e342ec373c9b57404272508b268e431e83e276b7c7256` |
| Focused comparison | `d2bb5defc8e8f370f52c1eee17970561c3ad0022760947846a5d6b5a95acb2d9` |
| Diagnostic change ledger | `d3500233d96f812cc70cdb44a5c71cfcd9260ebbd4e6bbb024509fce61fdbca0` |
| Directed probe ledger | `2f4503c9a03e08b8475e1caa5013c2aea0784a9eeebf0dac6bf54b04abd9efdc` |
