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
of originals. Run results for a successor are pending.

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
