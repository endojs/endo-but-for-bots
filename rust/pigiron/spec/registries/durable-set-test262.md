---
id: durable-set-test262
kind: registry
target: rust
depends: [script-durable-set, test262]
affects: [TEST262-SELECT-1, TEST262-RUN-1, TEST262-REPORT-1]
---

# Native Durable Set conformance shard

Use the pinned [Test262 corpus] and the native strict selector.
The corpus tree SHA-256 is
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The exact case IDs are the 391 sorted entries of `durable-set-development` in
[the selector](../../conformance/profile.json). Their UTF-8 encoding, with one LF
after each ID, has SHA-256
`60c17821578ca68381d55f15b78af609c110a6a270d610d1e67da3d9741ddb04`.

## Derivation and native profile 23 baseline

Take every attempted variant under `test/built-ins/Set/` and
`test/built-ins/SetIteratorPrototype/` from the frozen profile 23 full report.
The paths cover the constructor, species, prototype, ordinary methods,
iterator and the seven ES2025 composition methods. Retain all composition
variants that the full run attempted, so that deferred methods stay visible.
The 393 sloppy variants, `Set/proto-from-ctor-realm.js#strict` (cross-Realm)
and `Set/valid-values.js#strict` (host GC) keep their original full-inventory
dispositions. Preserve the independent BigInt, class and other feature
metadata exactly as recorded in the pinned official source.

| Profile 23 native | Tried | Harness error | Unimplemented |
| --- | ---: | ---: | ---: |
| Set core including species | 194 | 193 | 1 |
| Set Iterator | 11 | 11 | 0 |
| Set composition | 186 | 112 | 74 |
| Total | 391 | 316 | 75 |

The one unimplemented core row is `Set/bigint-number-same-value.js#strict`.
The 391 attempted rows match the frozen full native report exactly.
The fresh shard exited 1. Record hashes below refer to that exact local run.
The profile 23 executable and runner come from the frozen boxed scalar
qualification snapshot based on `780be47cc2dec6d791e5439c09a8c82920cdab`.
For the baseline run, copy the frozen runner into a temporary directory
beside the updated selector. This uses its existing profile 23 support
without changing the repository runner or the official harness.

| Evidence | SHA-256 |
| --- | --- |
| Frozen source archive | `077ec08d06f2812035bfc0e8d5d13ab7e6f3fc18e7664a1407fd9f89afaa0ab5` |
| Frozen native executable | `b7e688bf4299805a4b3e0a872ce5e65fe61f92cef06e4ac3aed17636579f0903` |
| Frozen full report | `e2cdc3e73afdc7d8c78c3060e6f99068ae17aeac8b01717e5e94f2dccad802a4` |
| Frozen runner | `9ac6e82ea92e2308789ce160780dfc705f51888e64a02472dd514c0c42ea1f5d` |
| Updated selector file | `683b71b534f145bea2ccbe6b58067288743dc78ad77acd81f3a835983b0a9738` |
| Effective baseline selector (runner and selector) | `fff61fe928cf8bcd72c24e7c56bd367d2c3966ec1c82c573994f38d716e5f406` |
| Fresh shard report | `d27ecd3990716627b552979c166e0d08f36656607b7f3f10d2dd36703eb3ed59` |

The local bundle is `/private/tmp/pigiron-boxed-native-final.v0A3Pg`.
The fresh report is `/private/tmp/pigiron-durable-set-profile23-baseline.json`.

## Candidate qualification

Run explicit `--script-profile 24 --shard durable-set-development` in a
frozen native release build, then run the full inventory with the same
runner, selector, binary and corpus. Compare the 391 attempted rows against
their full counterparts. Preserve all full-inventory selection decisions and
justify changed outcomes and replies by admitted behavior. Record hashes of
the source, runner, selector, binary, corpus and both reports. Keep composition
rows visible and use separate direct probes to check their absent descriptors.

Where the official harness stops before the body, run separate native body
diagnostics with the unchanged strict body, original assert.js and prescribed
includes, and the exact Test262Error constructor from sta.js. Omitting sta.js
initialization is diagnostic evidence and contributes zero official passes.
Record each stop as a particular source/feature limitation, resource limit,
locked descriptor expectation or regression. Keep test cases that assign to
frozen methods unchanged. Confirm the corresponding admitted guest operation
via an own descriptor on an extensible object where possible. Direct probes must
exercise actual constructor, iteration, method aliases and descriptors even
when the official outcome is unchanged. SQLite acceptance separately verifies
restart, cold lookup, jobs and published effects.

[Test262 corpus]: https://github.com/tc39/test262/tree/380d42b73e4b386bdd4364655ca130b03c3ba735
