---
id: native-errors-test262
kind: registry
target: rust
depends: [script-native-errors, set-composition-test262, test262]
affects: [TEST262-SELECT-1, TEST262-RUN-1, TEST262-REPORT-1]
---

# Native Error conformance shard

The `native-errors-development` shard is the complete set of selected strict variants
under `test/built-ins/Error/`, `test/built-ins/NativeErrors/` and
`test/built-ins/AggregateError/` in the [selector](../../conformance/profile.json).
The 156 intact case IDs, sorted by byte with an LF after each ID, have SHA-256
`84f1eb9087649b362455b0f6d914febfb8f24d58bdca828191b4a81f9a85bfd4`.
AggregateError has its own results because its constructor remains outside the
profile 26 implementation milestone.
The selector keeps eligible class, Reflect.construct, iterator and locked-primordial cases.
The selected staging AggregateError compartment fixture is outside the prefix scope.

Run with the Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735`
and tree SHA-256 `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

```sh
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" \
  --engine "$native" --script-profile 26 --shard native-errors-development \
  --report "$run/shard-native.json"
```

## Stack accessor proposal selection

The pinned corpus lists `error-stack-accessor` in the proposed language features
section of `features.txt`. A double-hash source comment earlier in that section
ends the runner's generic proposal classification state, so the selector records
the feature explicitly in the post-ES2025 ledger.
This changes applicability independently of native Error execution.

| Variants tagged `error-stack-accessor` | Before policy review | After policy review |
| --- | --- | --- |
| 35 sloppy | Excluded, non-strict Script | Excluded, non-strict Script |
| 2 strict cross-realm | Excluded, Test262 host capability | Excluded, Test262 host capability |
| 31 other strict | Selected, harness error on native 25 | Excluded, later ECMAScript edition |
| 2 other strict | Selected, unimplemented on native 25 | Excluded, later ECMAScript edition |

All 70 variants are under `test/built-ins/Error/prototype/stack/`.
The selector retains the prior host applicability reason by exact case ID for
`getter-cross-realm.js#strict` and `setter-cross-realm.js#strict`.
The two formerly unimplemented variant basenames are
`getter-no-error-data.js#strict` and `getter-subclass.js#strict`.
The review leaves the release-wide exclusion ledger pending.

Hold the current runner fixed and compare its effective selector SHA-256 with and
without the feature and the two exact case provisions to isolate the policy delta.
With the shard registration and no stack review it is
`b21844271d48ff0429f2b03b08365fdfe29aedb2610c2b5925c06401eacf4083`.
The stack-reviewed selector is
`2d9a4b0a5f6cc7ca15ede031a26544514dc4e45251be91f60228528818825355`.
The historical profile 25 report retains its original effective selector
`18befef30f1823629529ccd9818a765c725c7bdf78e9fb2ba67d50f6c1643382`.

## Official outcomes

| Prefix | All variants | Selected strict | Excluded | Unclassified | Official results, profiles 25 and 26 |
| --- | ---: | ---: | ---: | ---: | --- |
| Error | 186 | 45 | 141 | 0 | 44 harness errors, 1 unimplemented |
| NativeErrors | 188 | 88 | 100 | 0 | 88 harness errors |
| AggregateError | 50 | 23 | 26 | 1 | 23 harness errors |

The 141 Error exclusions comprise 93 sloppy, 45 later-edition and 3 host cases.
The 100 NativeErrors exclusions comprise 94 sloppy and 6 host cases.
The 26 AggregateError exclusions comprise 25 sloppy and 1 host case.
`test/built-ins/AggregateError/newtarget-proto-fallback.js#strict` remains
unclassified pending runtime-compilation applicability review.

All 155 official harness errors are the failure in `sta.js` tracked in the
[prototype override harness hole](../holes/test262-prototype-overrides.md).
The untouched `test/built-ins/Error/prototype/toString/invalid-receiver.js#strict`
body contains an unsupported template interpolation expression.
A standalone interpolation probe returns unimplemented on both native binaries.
A direct probe of the six receiver values in that body observes TypeError on both.

## Diagnostic evidence

The body diagnostics run all 155 untouched upstream sources with strict mode and
every declared include, replacing only `sta.js` with its exact Test262Error
constructor declaration.
They count as zero official passes.

| Prefix | Profile | Normal | Runtime throw | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: | ---: |
| Error | 25 | 12 | 5 | 12 | 15 |
| Error | 26 | 20 | 12 | 12 | 0 |
| NativeErrors | 25 | 32 | 6 | 44 | 6 |
| NativeErrors | 26 | 38 | 6 | 44 | 0 |
| AggregateError | 25 or 26 | 3 | 2 | 10 | 8 |

All 66 residual reduced-harness failures are ReferenceErrors in
`propertyHelper.js`. The source prefix before its initial use of global
`Function` evaluates normally. The first access to `Function.prototype` throws
ReferenceError in isolation.
The nine profile 26 Error TypeErrors come from attempts to change the frozen
Error prototype or to assign to the inherited nonwritable name.
The Error cause and internal-prototype bodies require the global Proxy and
Function, respectively, and still throw ReferenceError.
The eight null-typed throws across the three groups are from the constructor
tests that depend on the `isConstructor.js` helper and public Reflect.construct.
The remaining AggregateError throw is ReferenceError in the custom-newTarget
body that uses Proxy. The eight unimplemented AggregateError replies retain the
deferred constructor or independent language dependencies in those bodies.

Direct native vectors independently check all seven constructors by call, new
and bound construction, descriptors, prototype identities, own property
omission and Error branding, plus generic toString, locked assignment, and
absence of stack. A thrown TypeError with a data-valued own constructor of
RangeError reports RangeError. A RangeError.prototype override also reports
RangeError. An own TypeError constructor reports TypeError and a null prototype
reports null. An accessor, unrelated named constructor, primitive, frozen
prototype and forged ordinary object report null.
The direct probe leaves AggregateError unimplemented.

## Frozen native inventory and artifacts

The frozen input at `/private/tmp/pigiron-errors-native.030jyn8i` uses base commit
`3b864512ab6034893af9eb143b4ce9a350c2ce44` plus the archived local sources.
The full reports for explicit profile 25 and 26 use the same binary, corpus and
reviewed selector. All 103,719 case IDs and complete per-case records match
across those two reports. Each profile 26 shard record matches its full-run
counterpart. The earlier profile 25 binary also produces identical shard records
for all 156 executed IDs under the reviewed selector.
Compared with the historical profile 25 full run, the reviewed inventory changes
applicability for exactly the 33 stack proposal variants in the policy table.
Every case selected in both inventories retains its outcome.

| Full inventory | Passed | Harness error | Unimplemented | Excluded | Unclassified |
| --- | ---: | ---: | ---: | ---: | ---: |
| Historical profile 25, original selector | 380 | 19,874 | 18,110 | 64,733 | 622 |
| Frozen profiles 25 and 26, reviewed selector | 380 | 19,843 | 18,108 | 64,766 | 622 |

The evidence files provide exact case IDs, source and harness evidence, replies
and artifacts for reproduction. The historical full report is under
`/private/tmp/pigiron-composition-native.yc9pixj5`. The earlier binary's shard
report, per-case transition ledger, unchanged body diagnostics and direct guest
probe sources and results are under `/private/tmp/pigiron-native-errors-qualification`.

| Artifact | SHA-256 |
| --- | --- |
| Frozen source archive | `a31f7910eb90ba8775061f611f4cf887d737aeff7072bb53f03f01d883466399` |
| Frozen native binary | `873839a81c9a6c4fe738d6b2718223c0f8661ff59f5dff0ade903a323a41441c` |
| Historical profile 25 binary | `680277d7f0855bd7fcbe9b0b6613a9235318e9d738245b4582d7008a6657effc` |
| Frozen runner | `be51acccae9328ae6fc90fa7eadf1fe2f53f966aba7b77b3b855cee94c9a5481` |
| Frozen selector file | `2f613399e511110cb57f5f9c7b1a7516372ebbcd0db559321c015f0e21ea7e60` |
| Historical profile 25 full report | `909e28f3f1cf64654f5095e374d6be45d5e257139a70f1a303990f743565603e` |
| Historical binary profile 25 shard with reviewed selector | `226f8c982ff2b86683220faad5f6bc556a8d8bc922392360749f4cbcbb8f0cf4` |
| Frozen profile 25 full report | `c4f7a9c535ec364b43eeeb8f17e3f5eff33e4fb5f8a7531d9eb235fddb6379b5` |
| Frozen profile 26 full report | `d17b9c581f5c098b08dfcba4e0b55783fed3e6201de5c6b42158faf12e6493f9` |
| Frozen profile 26 shard | `8a65e692f860461bf4d54f0e174d21503f82ecc57702cdf1650b27e740a7f58c` |
| Per-case transition ledger | `a79737191d49bd92fc6877e38a73359be15b31618e1a5263451cbdfac5e1c895` |
| Reduced-harness body diagnostics | `cea06e8686bf9f1ba258e301b34c0a2508ec4d18b0a8e1466dba0e36d6d8450b` |
| 36 direct guest probes | `d6cde81a6b0ec3a7760a7479a25cac0ad893d85997089c70d30f45b0001b776e` |
