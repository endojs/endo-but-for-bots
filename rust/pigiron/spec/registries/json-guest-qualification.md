---
id: json-guest-qualification
kind: registry
target: rust
depends: [json-guest-family, test262]
affects: [JSON-QUAL-1, JSON-RESTART-1, JSON-WORK-1]
---

# JSON qualification and profile 60 baseline

## Baseline and selection

The [profile 60 qualification record](object-descriptor-family-baseline.md)
identifies the optimized native adapter and the full original Test262 report.
The report SHA-256 is
`484a14bc105c7761e510018900945667637e661b2c7ab90f0fd8a335b5f4149c`.
The recorded full run attempts 38,163 variants with 3,130 passes, 23 failures,
33,903 harness errors, and 1,107 unimplemented results. It records 64,942
exclusions, 614 unclassified variants and zero timeouts. These figures cover
the full corpus. Profile 60 has no standard JSON global recipe in manifest v27.

The pinned Test262 revision is `380d42b73e4b386bdd4364655ca130b03c3ba735`.
The report records the corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`
and selector SHA-256
`bf9a1dc0f4685ce2b91288f60d07953ecffdd38d543b2ca4d080f15dc688a79a`.
The optimized native adapter SHA-256 is
`605af44974ee28d47fd27b2cf86d862a270fef4d53314831926d0001736964bc`.
Filtering the verified full report by the `test/built-ins/JSON/` path prefix
finds 332 variants, two per independently inventoried corpus source file.

| Directory | Source files | Strict harness errors | Strict later-edition exclusions | Strict host exclusions | Sloppy exclusions |
| --- | ---: | ---: | ---: | ---: | ---: |
| Namespace root | 6 | 6 | 0 | 0 | 6 |
| `parse` | 77 | 72 | 5 | 0 | 77 |
| `stringify` | 67 | 65 | 0 | 2 | 67 |
| `rawJSON` | 10 | 0 | 10 | 0 | 10 |
| `isRawJSON` | 6 | 0 | 6 | 0 | 6 |
| Total | 166 | 143 | 21 | 2 | 166 |

All 143 selected strict attempts report the same runtime TypeError while
initializing harness script 1. No JSON-family body passed or was reached.
The 21 strict later-edition exclusions correspond to the
`json-parse-with-source` feature. The strict host exclusions are
`stringify/replacer-array-proxy-revoked-realm.js` and
`stringify/value-bigint-cross-realm.js`. All sloppy variants have reason
`non-strict-script`.

Run originals with the pinned harness and includes, original frontmatter,
and existing strict Script applicability, then compare the ordered
JSON-family records to the unchanged profile 60 report.
Run the full corpus to detect changes outside that directory.
Track case path, variant, features, applicability, outcome and exact
adapter reply. Preserve the later-edition exclusion for the tagged tests.
Preserve the existing treatment of Proxy, cross-realm and other
dependencies whose capabilities are independently governed.
A harness failure is an official result with no body coverage.
Record any empty-harness probes or adapted diagnostics independently
of originals.

## Native Test262 successor selection

`--shard json-development` selects the existing strict applicability rows
under `test/built-ins/JSON/`.
Its 143 case IDs, joined by LF with a final LF, have SHA-256
`798f20330d040592ed07cb602f5053c58453561bb454bb08863d87a5184a6e6f`.
This shard keeps all existing exclusion rules.
The full run also preserves the original applicability of staging rows.
No staging tests were added to the focused shard or relabeled for this successor.

Run both profiles against the pinned corpus with their optimized native adapters.
Use the frozen profile 60 adapter identified above and the candidate profile 61 adapter.
Run the shard with the original harness and separately with the own-method diagnostic.
Omit the shard and diagnostic options for the full original comparison.

~~~sh
runner=rust/pigiron/conformance/test262.mjs
node "$runner" --corpus "$corpus" --engine "$native60" --script-profile 60 \
  --shard json-development --report 60-original.json
node "$runner" --corpus "$corpus" --engine "$native61" --script-profile 61 \
  --shard json-development --report 61-original.json
node "$runner" --corpus "$corpus" --engine "$native60" --script-profile 60 \
  --shard json-development --diagnose-own-method --report 60-own-method.json
node "$runner" --corpus "$corpus" --engine "$native61" --script-profile 61 \
  --shard json-development --diagnose-own-method --report 61-own-method.json
node "$runner" --corpus "$corpus" --engine "$native61" --script-profile 61 \
  --report 61-full.json
~~~

### Focused original and diagnostic results

All 143 original runs on both profiles stop in harness script 1,
and their exact case records match.
The diagnostic changes only `sta.js` to install its own
`Test262Error.prototype.toString` using `Object.defineProperty`.
It keeps the original test bodies and other includes.

| Case family | Profile 60 diagnostic passes | Profile 61 diagnostic passes | Profile 61 body failures | Harness errors on each profile |
| --- | ---: | ---: | ---: | ---: |
| Namespace root | 0 | 4 | 0 | 2 |
| `parse` | 0 | 56 | 12 | 4 |
| `stringify` | 0 | 41 | 20 | 4 |
| Total | 0 | 101 | 32 | 10 |

The ten diagnostic harness errors stop in `propertyHelper.js` with ReferenceError.
Its initialization references `Function`, which has no global binding in the locked profile.
The 32 body failures break down as follows.

| Cases | Cause and independent control |
| ---: | --- |
| 18 | Proxy-dependent tests reach the unavailable Proxy global. |
| 2 | The `parse/builtin.js` and `stringify/builtin.js` assertions expect extensible functions. The locked manifest declares both methods nonextensible. Separate native probes confirm they are callable functions and construction throws TypeError. |
| 2 | Reviver prototype cases first try to mutate frozen `Array.prototype` or `Object.prototype`. With fresh mutable prototypes, both original inherited-value traversals and their write-back assertions pass. |
| 6 | Replacer-list, gap and value cases assign over frozen inherited `toString` or `valueOf` methods on genuine wrapper objects. The same functions installed as own properties exercise the original assertions successfully. |
| 3 | BigInt cases change frozen `BigInt.prototype` by assignment or definition. The diagnostic confirms those setup operations throw TypeError. |
| 1 | The ASCII escape case stops at `Array.prototype.reverse` and also uses unavailable `Object.values` and `String.prototype.split`. A separate probe checks the exact escaping of all ASCII controls, quote and backslash. |

The adapted controls establish causes of the original diagnostic failures.
Their results are outside the official counts.
The [diagnostic case delta](json-test262-diagnostic-delta.tsv) gives the 108 changed
case records, with the official source hash and exact adapter replies.
Of these, 101 become passes and seven remain body failures with changed replies.
The remaining 35 replies match exactly.

| Native artifact | SHA-256 |
| --- | --- |
| Profile 61 optimized adapter | `791c3cb4664d08632a528a36f516db21e5fe04bff8d7f4d7683cb60f1ba5034c` |
| Selector | `3e2e9f6e1fb669a2335a0fd2361c92ce7f9e148475bca9e5673537cf126fd4f6` |
| Profile 60 focused original | `83efd93920e89aa9ccf4f8d88622dd13583329d8199701a34d045a3ef8f04c5d` |
| Profile 61 focused original | `f3521dbc11d620964aaaff6532731428cdf3e16c7188da85f4243a54e9b360a8` |
| Profile 60 own-method diagnostic | `4bdcb761da237dcdb7cb0f5c5be007a1bb81f1d8f176d0b8546edd75b75e9671` |
| Profile 61 own-method diagnostic | `2c931c17f89a69aa204f87ffa1875533de6c712773f12298d0910ef52a2643ff` |
| Diagnostic case delta | `5bbed59437e91844db10b5784bacf869c7a2f17317db1d934fa3cff69e5c363b` |
| Independent diagnostic probes | `7f29a3c5cb861ada9b1617c62b3b25620ddf01763cecf6b65346dc8301e6bf5e` |

### Full original comparison

An earlier optimized successor run matched all 103,719 ordered profile 60 case records,
including exact adapter replies, applicability and reasons.
Its full report SHA-256 is `a77408bae9ed1652482facaa26113dea7c740e33884e1071a771af47b42a97c3`,
from optimized adapter SHA-256
`3046a273fb60cd27c0b242769f3bbb5d709d480ae0462a097b6172d243645cdc`.

On the frozen adapter in the artifact table above, the first full run matches 103,718 of
103,719 records.
Its 38,163 attempts record 3,130 passes, 23 failures, 33,902 harness errors,
1,107 unimplemented results and one timeout.
The full report SHA-256 is `c03143af0ed615b99907725b35376db6e8840f6a0ab23c400b0539e396a99052`.
The sole difference is the timeout in
`test/language/identifiers/start-unicode-9.0.0-class.js#strict`.
Three isolated replays at the same 5,000 ms limit return the exact profile 60 reply,
`{"detail":"source limit","status":"harness-error"}`.
All three replay reports have SHA-256
`7bd75f5a74dcf87fa65cac9ca52993354148202a142d7dcd45cbf9b46171e582`.

The full retry on the same frozen binary and with the same limits matches all 103,719
ordered profile 60 case records.
Its 38,163 attempts produce 3,130 passes, 23 failures, 33,903 harness errors,
1,107 unimplemented results and zero timeouts.
It records the same 64,942 exclusions and 614 unclassified variants.
The zero-delta full report SHA-256 is
`006dd57a611774cce4d1f302940ae71bac5b0209fc06de5de3fde9149479cf3b`.

All 143 selected JSON cases have the same official records in the focused and full runs.
The 37 already-selected strict cases in `test/staging/sm/JSON/` still stop in the original
harness during the full run, and the remaining staging records keep their prior disposition.

## Directed qualification

Use strict guest Script against both the candidate and the frozen predecessor.
On the candidate, check the following with guest assertions and observable
callback logs. Check prototype identity, key order, property attributes,
exception identity, and result or side-effect identity where applicable.

| Area | Required probe |
| --- | --- |
| Intrinsics | Inspect the own keys, prototypes, frozen descriptors, tag, function arities and construction behavior. Compare identities from two authorized compartments and exercise borrowed calls and guest bindings shadowing intrinsic names. |
| Parse grammar | Test each permitted whitespace and reject BOM outside a quoted string, comments, trailing commas, extra tokens, non-JSON escapes and invalid leading zeros. Check top-level scalar results, empty containers, nested data, escaped and literal surrogate units, U+2028 and U+2029, midpoint decimals, subnormal values and signed zero, exponent overflow and long numeric lexemes. |
| Parse creation | Insert duplicate decoded names, including duplicate `__proto__` and escaped names with equal units. Assert the first key position, last value, ordinary object prototype and exact data descriptor on the result. Include out-of-order integer keys and the ordinary inherited `__proto__` accessor behavior. |
| Parse order | Log coercion and reviver arguments, receivers and visits. Invalid trailing text calls no reviver. Delete a later property, insert its inherited replacement, add an unscheduled sibling, and shorten an Array before its later visits. Test false CreateDataProperty and Delete outcomes and first abrupt completion. Include an introduced cycle and a returned object that must receive no extra walk. |
| Stringify setup | Log replacer Array gets and coercions before space conversion and any root hook. Change later list entries and length. Test first duplicate retention, a present empty list, wrapper selection and a ten-unit gap ending in half of a surrogate pair. |
| Stringify hooks | Log Get, toJSON, replacer and box coercion in order. Check inherited toJSON, a callable with toJSON, primitive and boxed BigInt, and a replacer that rescues BigInt before its error. Check exact thrown guest values and partial callback mutations after catch. |
| Stringify traversal | Mutate later object keys and Array indices during earlier hooks. Check order with and without a replacer list, inherited and nonenumerable names, actual Symbol keys, a replaced cyclic edge, an active ancestor, and repeated acyclic aliases. Test omission at root and object positions and null substitution at Array positions. Check exact escaping and indentation for mixed Unicode and empty or nonempty containers. |
| Authority and reentry | Reenter JSON through coercion, getters and callbacks. Check independent ancestor and pending state, inherited compartment and callback authority, unchanged job scheduling, and no host access from parsed content. |
| Resource boundaries | Use deep and wide structures, sparse arrays, admitted byte views, long names, repeated aliases, long digits, output escaping and indentation amplification, and recursive reentry. When a concrete schedule exists, test exact and one-short charges and live limits on warm and cold state. Prove a failed debit precedes the costly action and verify rollback of callback mutations, queued jobs and staged effects. |
| Restart and transfer | Publish parse results, output containing exact code units, and saved JSON method references. Reopen and transfer through admitted paths, check identities and invoke the saved methods. Retry and replay an interrupted representative delivery against the last durable frontier and compare result, callback order, fuel, state, frontier and outbound records. Reject successor intrinsic references and substituted tuples in predecessor artifacts. |

For both native base and consumer tuples, exercise exact-fuel and one-short replay.
Reopen the namespace and both saved method identities in a fresh process.
Transfer authentic same-tuple checkpoints in each supported direction between SQLite
and IndexedDB, and reject predecessor-to-successor and successor-to-predecessor
substitution before publishing a destination.
