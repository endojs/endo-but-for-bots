---
id: bigint-boxing-test262
kind: registry
target: rust
depends: [bigint-guest-primitive, bigint-guest-arithmetic, bigint-guest-objects, array-prototype-to-string, test262]
affects: [BIGINT-OBJECT-QUAL-1, TEST262-SELECT-1, TEST262-RUN-1, TEST262-REPORT-1]
---

# Native profile 56 BigInt object and function baseline

The `bigint-boxing-development` shard covers the original BigInt built-in subtree and
boxing consumers under the pinned strict Script selector.
It leaves the original source, flags, includes, exclusions and release denominator intact.
The [case ledger](bigint-boxing-test262-cases.tsv) records 104 attempted strict originals
and one excluded strict original, with SHA-256 hashes and the actual adapter replies.
The excluded `BigInt/prototype/valueOf/cross-realm.js` retains the existing
`test262-host-capability` disposition because it requires another host global.
The 105 strict scope IDs in UTF-8 order, with LF after each, hash to
`45736da0234d0a038f89161d666a413c21b8901e95597a68ae453d021f260b19`.
The 104 selected IDs alone hash to
`8d66f32e8d3c9af4b99806cd387f1edafc72c6755102f94df685bc10a7d5457c`.

The [primitive inventory](bigint-primitive-test262.md) concentrates on literals, primitive
type and equality, and earlier dispatch boundaries.
The [arithmetic shard](bigint-arithmetic-test262.md) exercises operators and coercion,
with six exact wrapper-related IDs in common with this focused selection.
All 40 selected arithmetic-shard originals stopped in the original harness under profile 56.
The six overlapping replies match the focused official run.
The existing boxed-scalars shard already includes `Number/bigint-conversion.js`.
The focused shard groups these overlaps with the built-in family rather than changing the
previous shards.

| Family | Selected strict | Official harness errors | Diagnostic failed bodies | Diagnostic harness errors | Diagnostic unimplemented |
| --- | ---: | ---: | ---: | ---: | ---: |
| BigInt function, conversions, new-target and top-level shape | 22 | 22 | 19 | 3 | 0 |
| BigInt.asIntN | 14 | 14 | 11 | 3 | 0 |
| BigInt.asUintN | 14 | 14 | 11 | 3 | 0 |
| BigInt prototype identity, descriptor shape and tag | 4 | 4 | 1 | 3 | 0 |
| BigInt.prototype.toString | 13 | 13 | 4 | 3 | 6 |
| BigInt.prototype.valueOf | 7 | 7 | 4 | 3 | 0 |
| BigInt.prototype.toLocaleString | 1 | 1 | 1 | 0 | 0 |
| Absence check for BigInt.parseInt | 1 | 1 | 1 | 0 | 0 |
| Object boxing, Object toString tag, Number conversion, and typeof | 4 | 4 | 1 | 0 | 3 |
| Wrapper operators, non-primitive operands and object comparisons | 24 | 24 | 0 | 0 | 24 |
| **Total** | **104** | **104** | **53** | **18** | **33** |

The original `assert.js` evaluates, then the original `sta.js` reports a runtime
TypeError in all 104 attempts while assigning the inherited frozen
`Test262Error.prototype.toString` property.
The official record has zero body passes, body failures, unimplemented cases or timeouts.
After normalizing the attempted outcomes, all 103,719 records match the original
pre-shard inventory, including 64,942 exclusions, 614 unclassified variants and the
38,163 admitted variants.
The focused run leaves 38,059 admitted variants unattempted.

The separately invoked own-method diagnostic defines `Test262Error.prototype.toString`
as an own property and keeps the original test bodies and other scripts.
All 18 remaining harness errors occur in unmodified `propertyHelper.js`, whose first
`Function.prototype` access depends on the unavailable global `Function`.
Of the 53 failed diagnostic bodies, 37 reply with runtime ReferenceError and 16 with
an unidentified exception type.
There are no diagnostic body passes or timeouts.
The `unimplemented` reply reports no causal detail.
Neither diagnostic outcomes nor the host exclusion contribute to official passes.

### Coverage boundaries

- The constructor originals exercise BigInt identity, integral Number conversion,
  whitespace and radix-prefixed String conversion, conversion failures, and observable
  `ToPrimitive` effects. The pinned `is-a-constructor.js` expects
  `IsConstructor(BigInt)` to be true and direct construction to throw TypeError
  before argument coercion.
- Each fixed-width static method has separate width and operand conversion paths,
  including wrapped values, invalid conversions, order-of-steps and arithmetic.
- Prototype coverage includes receiver brand checks, primitive and boxed observations,
  default radix and radix 2 through 36, invalid radix conversion and descriptor checks.
  The lone `toLocaleString` original in this subtree tests constructibility only.
  The `parseInt` original observes absence.
- The companion cases cover `Object(0n)`, the BigInt object tag, BigInt-to-Number
  conversion and `typeof` on primitive and wrapper forms.
  The wrapper operator group uses the original expression paths ending in
  `bigint-wrapped-values.js`, `bigint-non-primitive.js` or `bigint-and-object.js`.
  This focused selection leaves broader BigInt consumers such as JSON and typed-array
  operations to their own evidence.
- Original feature tags overlap: 103 variants name BigInt, 30 name
  `Symbol.toPrimitive`, 24 computed property names, 16 Symbol, six each
  `Reflect.construct` and arrow functions, two exponentiation and one
  `Symbol.toStringTag`.
  The BigInt radix conversion test with Symbol is selected by path even though its
  metadata omits BigInt.
  Some originals expect unfrozen descriptors or modify the prototype.
  The baseline preserves those expectations and their original helpers.

### Directed profile 56 observations

Run the native adapter with `scriptProfile: 56`, an empty harness, and the strict
directive before each independent source.
These probes are outside the official and diagnostic denominators.
The primitive assertion checks `typeof 1n === "bigint"` and `1n + 2n === 3n`;
the separate binding assertion checks `typeof BigInt === "undefined"`.
Both complete normally.

| Independent source expression | Actual reply |
| --- | --- |
| `BigInt(1)` | Runtime ReferenceError |
| `Object(1n)` | Unimplemented |
| `Object.getPrototypeOf(1n)` | Unimplemented |
| `(1n).valueOf()` | Unimplemented |
| `(1n).toString(16)` | Unimplemented |
| `Object.prototype.toString.call(1n)` | Unimplemented |
| `Array.prototype.toString.call(1n)` | Unimplemented |
| `Number(1n)` | Unimplemented |

The Array borrowed-call observation is a directed locked-realm probe.
The existing Array toString original featuring BigInt supplies a BigInt-valued
`join` property on an ordinary receiver, which exercises a different path.

### Reproduction and input identity

The runner verifies the complete corpus of upstream revision
`380d42b73e4b386bdd4364655ca130b03c3ba735` against tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Set `corpus_dir` to that pinned Test262 tree.
Run the following from the repository root.
Each shard exits with status 1 and writes a report.

```sh
cargo build --locked -p pigiron --bin pigiron-test262 --features conformance-cli --release
runner=rust/pigiron/conformance/test262.mjs
engine=target/release/pigiron-test262
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile 56 \
  --shard bigint-boxing-development --report /tmp/bigint-boxing56-official.json
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile 56 \
  --shard bigint-boxing-development --diagnose-own-method \
  --report /tmp/bigint-boxing56-own-method.json
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile 56 \
  --shard bigint-arithmetic-development --report /tmp/bigint-arithmetic56-official.json
```

The measured host was native Darwin arm64 with Node 22.23.4 and a 5,000 ms adapter timeout.
The executable was built with the native profile 56 runtime from the checkout at
`e090b4d15f9e4cf39dcc8b1454ebc91c5b0c00b0`, before the focused runner edit.
The measured JSON reports are in `/tmp/pigiron-bigint-boxing56.XZcGcPxK`.

| Artifact | SHA-256 |
| --- | --- |
| Native executable | `bf7f4153ffa9979207dc88d4003af6cd526f764a444412ecc9e2da48a49529eb` |
| Runner and selection policy | `20eb3bd43fe6ed299d1bad20b020ebfb9e5a21aab80486d8fef91d70a7de2c63` |
| Original `assert.js` | `206e274ca325eb8a652e3911c3fbd090e2480d11ed7579dc17a5d17a2360ed48` |
| Original `sta.js` | `1930c54af79455c484799f43e9a28e2b2f15c40d0917c9941ca54e26db243f35` |
| Original boxing report | `6bf9ba26b48f49e189ce782d7a164f5244ced1a31d8987b7f38ba24269fdc9b1` |
| Own-method diagnostic report | `dc102496497d302e0a0531255677568f788b92ef7e36fe965032aeaef72a977d` |
| Existing arithmetic original report | `2f34b799412a386a2232f7a054bc088f4f73273fff277d150b6b7a45f58fe830` |
| Directed probe replies | `18ea055265fcc17779bb0d81d8692df8d8a6f1aeff1f814bcb534feeace1ee18` |
| Per-case ledger | `9c35b5694109242c7732150d09c64063f1b37f6ef56c6334d096196115243ba4` |

## Native profile 57 results

The corrected-tariff native release executable replayed the same 104 focused originals.
Every original-harness reply matches its counterpart in the full profile 56 report.
The official run still stops in the original `sta.js` before any focused test body.
The separate own-method diagnostic executes the same 104 originals with its established
single change to `sta.js`.

| Run | Attempted | Passed | Failed in body | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: | ---: |
| 56 focused original | 104 | 0 | 0 | 104 | 0 |
| 57 focused original | 104 | 0 | 0 | 104 | 0 |
| 56 focused own-method diagnostic | 104 | 0 | 53 | 18 | 33 |
| 57 focused own-method diagnostic | 104 | 68 | 2 | 18 | 16 |

The 18 diagnostic harness errors still occur in the unchanged `propertyHelper.js`.
The [residual case ledger](bigint-boxing57-test262-residual.tsv) preserves the two failed
and sixteen unimplemented strict case IDs, original source hashes and exact adapter replies.

| Residual diagnostic group | Count | First observed dependency and directed control |
| --- | ---: | --- |
| `BigInt/proto.js` | 1 failed | The comparison references the disabled global `Function`, which throws ReferenceError. A directed comparison with an ordinary function object's prototype completes and confirms the same prototype identity as BigInt. |
| `BigInt/wrapper-object-ordinary-toprimitive.js` | 1 failed | Replacing the own `BigInt.prototype.toString` descriptor throws TypeError under lockdown. An extensible wrapper accepts its own accessor, and directed default and string-hint coercion observe the expected value and accessor count. |
| `BigInt/prototype/toString/a-z.js` | 1 unimplemented | The inner loop compares a BigInt to a Number. A directed mixed comparison reports unimplemented. The finite radix matrix driven by Number loop counters exercises all 351 original letter-digit pairs successfully. |
| `Number/bigint-conversion.js` and `exponentiation/bigint-wrapped-values.js` | 2 unimplemented | BigInt exponentiation reports unimplemented with primitive and wrapped arguments. Directed explicit Number call and construction complete, including ties-to-even on positive and negative literal inputs. |
| `equals/bigint-and-object.js` and `does-not-equals/bigint-and-object.js` | 2 unimplemented | Wrapper equality and ordinary object coercion yielding a BigInt complete. The mixed BigInt and String comparison after an ordinary `toString` hook reports unimplemented for both `==` and `!=`. |
| BigInt bitwise and shift expressions with wrappers or non-primitive operands | 11 unimplemented | Directed primitive AND, NOT, OR, XOR, left shift and right shift each report unimplemented. A boxed AND reproduces that outcome. |

The directed scripts use the final binary with an empty harness and strict Script.
They isolate dependencies without changing the official or diagnostic Test262 sources.
These separate observations do not convert any residual outcome to a pass.

### Full original-harness comparison

All 103,719 ordered case records in the corrected profile 57 run match the stored full
profile 56 report field for field.
The comparison checks path and variant, original flags, features and includes, negative
metadata, disposition, applicability detail, outcome and complete adapter reply.
The corpus identity, release summary and execution summary also match.
Every one of the 104 focused official records matches its corresponding full-run case.

| Native profiles | Attempted | Passed | Failed | Harness error | Unimplemented | Excluded | Unclassified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 56 and 57, each | 38,163 | 3,130 | 23 | 33,903 | 1,107 | 64,942 | 614 |

Neither full run timed out.
The release conformance gate remains unsatisfied.

### Reproduction and final build

Reuse the pinned corpus described above and compile the release adapter with
`conformance-cli` on the corrected profile 57 runtime.
The measured build used `CARGO_TARGET_DIR=/private/tmp/pigiron-49-tuple-target`.
The reports identify a copy of that executable at `/private/tmp/pigiron-final57-native`.
The measured host was Darwin arm64 with Node 22.23.4, Rust 1.91.1 and a
5,000 ms adapter timeout.
All three commands report incomplete conformance with exit status 1.

```sh
CARGO_TARGET_DIR=/private/tmp/pigiron-49-tuple-target \
  cargo build --locked --release -p pigiron --bin pigiron-test262 --features conformance-cli
cp /private/tmp/pigiron-49-tuple-target/release/pigiron-test262 /private/tmp/pigiron-final57-native
runner=rust/pigiron/conformance/test262.mjs
engine=/private/tmp/pigiron-final57-native
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile 57 \
  --shard bigint-boxing-development --report /private/tmp/pigiron-final57-bigint-original.json
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile 57 \
  --shard bigint-boxing-development --diagnose-own-method \
  --report /private/tmp/pigiron-final57-bigint-own-method.json
node "$runner" --corpus "$corpus_dir" --engine "$engine" --script-profile 57 \
  --report /private/tmp/pigiron-final57-bigint-full.json
```

| Artifact | SHA-256 |
| --- | --- |
| Final native executable | `b25383fc3f83c05ec5ab3d67389a2ce7fb1171112125772fed39b34e7121a96a` |
| Runner and selection policy | `1b45e096ffb4d499c2963aabe68fe0584f7c7d000effcc982cda3527d209eca0` |
| BigInt conversion source with corrected tariffs | `5cd242bdd342e21afe44bf77ebd8493944ffb97e64aa027f37a0db6d8b5dd0a4` |
| Profile 56 full original report | `d8c3c745808e85e056a3fcb7ba9b6fb559bdad255d1a5a8f06b1faa1f8cc7838` |
| Profile 57 full original report | `32629f1394ac2d2206ce265b48c4c2fa862bb199ed77516daf13b480f43d9f12` |
| Profile 57 focused original report | `3e41689b7454446efad0c6b256fdd1afc2484ddff5de9e9f41bfd9ba638c7a23` |
| Profile 57 focused own-method diagnostic report | `53eb3cdf3eb79187a32bf977598e85bafe94b5485dc1fc764cc1485546df6b01` |
| Directed profile 57 probes | `59cf7b9e9831fef5e0b7f5c60ef64265dceb0739737d3da218caa7731c42b451` |
| Profile 57 residual case ledger | `812d4b335af1a9b9cfe3e2fc60b190f908adc0cd49062e488caca8cb13cfe70c` |
