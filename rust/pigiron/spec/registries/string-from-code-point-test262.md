---
id: string-from-code-point-test262
kind: registry
target: rust
depends: [string-from-code-point, test262]
affects: [STRFCP-QUAL-1]
---

# Native String.fromCodePoint Test262 baseline

The `string-from-code-point-development` shard selects the strict Script
variants of all 11 originals under `test/built-ins/String/fromCodePoint/`
and `test/staging/sm/String/fromCodePoint.js`.
The 12 corresponding sloppy variants are excluded by the existing strict
Script policy.
All 12 selected cases expect normal completion, including the cases that
assert exceptions inside the test body.

The [case ledger](string-from-code-point-test262.tsv) preserves each original
path and variant, source byte count and SHA-256, feature tags, harness files,
expected phase and exact adapter reply in each mode.
The 12 official records and 12 sloppy exclusions equal the corresponding
complete case records in the archived unsharded native profile 54 report.

| Native profile 54 run | Passed | Failed | Harness error |
| --- | ---: | ---: | ---: |
| Original harness | 0 | 0 | 12 |
| Own-method diagnostic | 1 | 8 | 3 |

Under the original harness, all 12 fail while evaluating `sta.js` with a
runtime TypeError on assignment over a frozen inherited property.
In the diagnostic, `fromCodePoint.js` under the standard directory, `length.js`
and `name.js` stop in `propertyHelper.js` with runtime ReferenceError.
The helper evaluates `Function.prototype.call.bind` while capturing methods,
and the profile 54 global `Function` binding is absent.

The single diagnostic completion is `argument-is-Symbol.js`.
Its two body assertions only require a TypeError, which the absent callee
already supplies.
A separate profile 54 adapter probe confirmed that
`typeof String.fromCodePoint` evaluates to `"undefined"`.
The eight other diagnostic cases reach their bodies and fail: four with
runtime TypeError and four with a runtime throw the adapter reports with
`type: null`.
The baseline therefore includes no observed execution of this method.
The staging case includes two large apply lists of 49,152 entries each,
which exercise call limits as well as character encoding.

## Cross-context inventory

A scan of the pinned test sources found 16 further originals using
`String.fromCodePoint` directly.
Twelve are in `test/built-ins/RegExp/CharacterClassEscapes/`, two are
staging RegExp cases and two are staging String cases about Unicode
letter casing or brace escapes.
All 12 of the character-class cases carry the `String.fromCodePoint` feature tag.
The feature tag also appears on 10 of the 12 dedicated originals, so
an exact feature-tag selector would change the dedicated denominator.

The pinned inventory also has 586 strict originals that explicitly include
`regExpUtils.js`, whose `buildString` invokes `String.fromCodePoint.apply`.
This group overlaps the direct uses and includes cases whose body may never
invoke `buildString`.
Under the archived original profile 54 full run those includes correspond
to 447 harness errors, 131 unimplemented cases and eight failed cases.
The prior property shard traced 432 own-method diagnostic TypeErrors
to the first `buildString` call with the absent method.
[RegExp property baseline](regexp-properties-test262.md)

## Replay

Run from the PigIron package directory using the pinned Test262 archive
and native conformance executable described in the
[Test262 runner guide](../../conformance/README.md).
Use absolute paths for `corpus`, `engine` and `out`.

~~~sh
node conformance/test262.mjs --target native --corpus "$corpus" \
  --engine "$engine" --script-profile 54 \
  --shard string-from-code-point-development --report "$out/official.json"
node conformance/test262.mjs --target native --corpus "$corpus" \
  --engine "$engine" --script-profile 54 \
  --shard string-from-code-point-development --diagnose-own-method \
  --report "$out/diagnostic.json"
~~~

Both runs exited 1 because the shard contains nonpassing cases.
The runner used Node 22.23.4 on macOS arm64 and its default 5,000 ms per-case timeout.
Each run used corpus revision `380d42b73e4b386bdd4364655ca130b03c3ba735`.
Report digests include the executable path.

| Artifact | SHA-256 |
| --- | --- |
| Corpus tree | `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0` |
| Native profile 54 executable | `089c3ed1d22b9c192aaeb35c56eac2d819cf01086a6430a477cc21c5166262c3` |
| Selector | `585662768031238422801d7a7f59619c7ea36278f393944dc37d5aa2acd46aa9` |
| Official report | `db0a722eea4adcdbe7e1b652bbe1edcb44b11e5be4466b8caacea9eb394d4516` |
| Own-method diagnostic report | `f600d3da9f25b8fc08c46e0c3f7c4a9415ec98f9bbe2aea383e8c0460344b4fa` |
| Case ledger | `1e6a95164db1149400b0d90fd403fc95a9430c0e7cdf1767d254d460004f2846` |

## Profile 55 comparison

The same two shards ran with profile 55 on the native release adapter.
The complete official selected records equal their profile 54 counterparts
in each shard.

| Shard and harness mode | Passed | Failed | Harness error |
| --- | ---: | ---: | ---: |
| String, original | 0 | 0 | 12 |
| String, own-method diagnostic | 8 | 0 | 4 |
| RegExp properties, original | 142 | 8 | 435 |
| RegExp properties, own-method diagnostic | 144 | 59 | 382 |

Seven String cases move from diagnostic body failures to passes.
The Symbol case passes with the method installed.
The same three metadata checks stop at the `propertyHelper.js` ReferenceError.
The staging case advances to the adapter's one-million-credit Script fuel limit
and reports `fuel exhausted`.

All 432 RegExp property cases that previously stopped in `buildString` advance
past the absent-method failure.
Of these, 374 report fuel exhaustion and seven report `regexp-scratch` exhaustion.
The other 51 retain the runtime TypeError reply, now at the failure-reporting path
after the aggregate RegExp test returns false.
To localize those errors, a separate probe reran all 51 originals with the
own-method diagnostic harness and inserted
`if (typeof symbol.codePointAt === "undefined") throw new RangeError();`
immediately before the `symbol.codePointAt(0)` call in `testPropertyEscapes`.
All 51 probe replies report the marker RangeError after evaluating the three
harness scripts, confirming the missing `String.prototype.codePointAt` as
the next observed blocker.
The probe replies are separate from the official and own-method results.

All 51 aggregate failures have a Unicode version disagreement in their
first positive `matchSymbols` call.
For each original, the membership audit extracted its exact literal and the
generated singleton and range lists, concatenated the listed points in
source order, and decoded the resulting UTF-16 as the matcher does in
`u` mode.
It identified the first code point outside the locked ranges for that literal.
An independent reconstruction from the pinned UCD archive and ECMAScript
aliases gave the same ranges.
[Unicode 16 data and fingerprints](regexp-unicode-properties-16.md)

| Original property expression | First code point outside Unicode 16 membership |
| --- | --- |
| `\p{Diacritic}` | U+05C7 |
| `\p{Emoji}` | U+1FAC8 |
| `\p{General_Category=Currency_Symbol}` | U+20C1 |
| `\p{Script_Extensions=Nandinagari}` | U+0951 |

A separate native marker probe confirmed that each predicted first call
enters the failure-reporting loop.
Profile 55 rejects all 51 isolated code points with their original literals.
Node 22.23.4, using Unicode 17.0, accepts all 51.
Each observed aggregate failure thus has a concrete counterexample under
the locked Unicode 16 membership.

The [profile 55 comparison ledger](string-from-code-point-native55.tsv)
lists all 12 dedicated String cases and the 432 affected RegExp cases by
exact original path and variant.
For the 51 data disagreements it also records the exact literal, the source
array name and zero-based prepared symbol index, and the first code point
whose expected membership differs from the locked tables.
The eight positive parse failures from Unicode 17-only script names,
one compile source-limit stop, and 144 diagnostic passes in the RegExp
property shard retain their profile 54 records.
The retained checkpoint control separately verifies the absence of the new
intrinsic and the original 215-credit property execution after a fresh
SQLite process opens a genuine profile 54 checkpoint.
[Sealed profile 54 fixture](../../tests/support/string-from-code-point54/README.md)

For profile 55 replay, use the commands above with `--script-profile 55`.
Run each command with both `string-from-code-point-development` and
`regexp-unicode-properties-development`, using distinct report paths.
All four original and own-method runs exited 1.

| Artifact | SHA-256 |
| --- | --- |
| Native profile 55 executable | `0206f678ed9a9f8c2a47b222f050ff49325512d818971e3824c6f0257a901ea6` |
| Selector | `ae398aed73541148b7eeb81ebc9fdb63d75d6707a6db194931148bee5cf3151e` |
| String official report | `8937dd906dfa00f502ce99070766f018cfe336e817de52dbef97a2173f4d3672` |
| String own-method diagnostic report | `cecbf8de1cc72276fc8116eaf7182366ccc9b2fea1c89ca36c8bd67128109a66` |
| RegExp official report | `84d5095df5ab3353306c1690fe84c693af1bf3eb7718177fd2962377e6c469f1` |
| RegExp own-method diagnostic report | `55871df7867231c912722d6cfd959f59bee18a611487c98be8ce608cf88d3dee` |
| Supplemental failure-path probe replies | `01c60ee6fe79dcd0b743200910b4dc0ba0eb586931b48f8290b775b70c9512b0` |
| Independent Unicode membership witness records | `cc1ced0550d6e7bae4134a83c3d913d26f9b0adc22063031d1b97d203eb12dd0` |
| Supplemental first-call and isolated witness replies | `63894a356f69926c2af74dadad9ce9fb95cb8c6186ff06b8c749e22fd6c78296` |
| Profile 55 comparison ledger | `9f9184b18f1115507408a842af599acb27502ffbec99eac626e19f1d162f2bff` |
