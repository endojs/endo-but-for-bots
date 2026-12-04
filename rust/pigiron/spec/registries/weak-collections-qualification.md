---
id: weak-collections-qualification
kind: registry
target: rust
depends: [weak-native67, test262]
affects: [WEAK67-QUALIFY-1]
---

# Native WeakMap and WeakSet qualification

The [case ledger](weak-collections-native67-cases.tsv) identifies the 185 selected strict
WeakMap and WeakSet cases in the pinned Test262 corpus.
Both profiles used the same optimized Rust 1.91.1 native adapter on Darwin arm64.

| Harness | Native profile | Passed | Test body threw | Harness error |
| --- | ---: | ---: | ---: | ---: |
| Original | 66 | 0 | 0 | 185 |
| Original | 67 | 0 | 0 | 185 |
| Own-method diagnostic | 66 | 0 | 152 | 33 |
| Own-method diagnostic | 67 | 138 | 14 | 33 |

Every original case encountered the frozen inherited method assignment in `sta.js`.
The diagnostic defines that harness method as an own property before running
the original case body.
On profile 67 twelve test bodies attempted to mutate a frozen shared weak-collection
prototype, and two tried to obtain `Function.prototype` through the unavailable
`Function` global.
The other 33 cases stopped in `propertyHelper.js` at its first `Function` lookup.

The numeric-globals diagnostic returned identical outcomes and replies for all 160
cases on both profiles, including 146 passes.
The ordinary Set diagnostic passed 295 of 391 on profile 66 and 302 on profile 67.
All seven changes were cases checking that an ordinary Set method rejects a WeakSet
receiver, and all seven passed on profile 67.

Use the [native runner](../../conformance/README.md) with
`--shard weak-collections-development --timeout 30000` and each of
`--script-profile 66` and `--script-profile 67`.
Repeat with `--diagnose-own-method` for the separately recorded diagnostic.

| Input | Identity |
| --- | --- |
| Test262 revision | `380d42b73e4b386bdd4364655ca130b03c3ba735` |
| Corpus tree SHA-256 | `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0` |
| Selector SHA-256 | `cb9c8a6b2921050f9830025e913dae5e4f3adef14a0a4ba9e4c267ae78b58407` |
| Native adapter SHA-256 | `c28b101ec9289e89ecc1e59d2f4d54694efd740c7aa10f9c64ce6666a0d8ed28` |

The native rerun after the persisted activation changes in `e26c83dcd` used adapter
`ea518bf33bae1f0a0b2a801954548a4f93f373347181fcb8e584168a2313d8c5`.
The original and diagnostic case records, including the reply for each executed case,
matched the respective profile 67 reports above.
