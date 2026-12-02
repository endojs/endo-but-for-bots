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

## Profile 27 AggregateError

The frozen profile 27 executable ran both profiles against the same original pinned
corpus and effective selector
`3d51e0208bcd6c933c9ff433d19a1700254780b97b240364a3c5ad24f6510cc0`.
The full reports and the separately built, corrected profile 26 report match on every
one of the 103,719 complete case records.
All 156 executed profile 27 shard records match their full-run counterparts.
All three frozen runs exited 1 and the release-wide exclusion review remains pending.

| Native run | Attempted | Passed | Harness error | Unimplemented | Excluded | Unclassified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Full 26 and 27, each | 38,163 | 380 | 19,691 | 18,092 | 64,934 | 622 |
| Profile 27 Error shard | 156 | 0 | 155 | 1 | — | — |

Of the 50 AggregateError prefix variants, 26 are excluded and one remains unclassified
for runtime-compilation applicability.
All 23 selected strict variants report the unchanged `sta.js` TypeError on both profiles.
The selected `test/staging/sm/Error/AggregateError.js#strict` is outside the prefix.
It stops before harness execution on both profiles.
Its unchanged body requires generator delegation and cross-Realm construction.

The prior reduced harness evaluates the exact upstream `Test262Error` constructor,
`assert.js` and all declared includes, with each untouched upstream strict test body.
It produces the following diagnostic replies for the 23 prefix cases.

| Outcome | Profile 26 | Profile 27 |
| --- | ---: | ---: |
| Normal | 3 | 10 |
| Harness error | 10 | 10 |
| Runtime throw | 2 | 2 |
| Unimplemented | 8 | 1 |

Seven cases move from unimplemented to normal and cover iterable collection and failures,
abrupt message coercion including Symbol, undefined message, call and default prototype.
Three prototype bodies completed using the canonical profile 26 intrinsic reference
without invoking it.
Ten cases stop in `propertyHelper.js` when it reads the absent global `Function`.
The custom newTarget case reads the absent global `Proxy`.
The constructor predicate relies on public `Reflect.construct`.
The argument-order case stops in `promiseHelper.js`, which uses template interpolation
inside `checkSettledPromises`.
With the exact prefix retaining `checkSequence`, the unchanged argument-order body
completes normally on 27.
The unchanged staging body also remains unimplemented under the reduced harness.
These diagnostics contribute zero official passes.

The local evidence bundle lives in `/private/tmp/pigiron-aggregate-native.163h3cae`.
Its source archive captures the working tree based on
`5342dfa348deadef259c9cfa3bda210bd97404b9`.
Build and replay the native shard from the archive with the pinned corpus above.
Omit `--shard` for the full selection and use `--script-profile 26` for the control.
Use `python3 "$run/diagnostics.py"` to replay the reduced-harness replies from the
bundled reports and corpus.

```sh
cargo build --release --locked --offline -p pigiron --features conformance-cli \
  --bin pigiron-test262
node rust/pigiron/conformance/test262.mjs --corpus "$corpus" \
  --engine target/release/pigiron-test262 --script-profile 27 \
  --shard native-errors-development --report "$run/shard-native.json"
```

| Frozen artifact | SHA-256 |
| --- | --- |
| `source.tar` | `358ed13c17ae02048a38417ec11af335c899e897e2b8e2441ead45edd23d73ce` |
| `source.sha256` | `bf34654afbffe47d75e1fdf1690b67b31fe6c59d55229a4da97f5f2d1e4236d6` |
| `native` | `44dbcf53f12c698c2d9ad2e18fef3f9fd2bbc04a0813e297c1212909cd441ccd` |
| `profile26-native.json` | `61f07793c3381779b1468303db06ea2894ce89ed6d6876b984236e6498550207` |
| `full-native.json` | `71fbf13f5a52b0864e2dbe39db1062ee9cdb5c63e7a636eb25169c02dc6601e1` |
| `shard-native.json` | `0f6859f93dbeae07a827f0b88f51c6c5432a01a17671fc90ea410eef1abd7b0d` |
| `body-diagnostics.json` | `7c726c8a14f65a03e813c1bbbc0cb2052e2a3d0f419e3108a3a9d717241b2d87` |
| `diagnostics.py` | `d77b7048665783a1e9272f05916756aa69f37eec93d539529581fb628e6996c0` |
| `order-diagnostic.json` | `0e7dc4d6308441410b9a11fe4ea92e5c5c3a218a94ec00a9bbe18aae8c63aba9` |
