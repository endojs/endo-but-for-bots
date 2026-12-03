---
id: regexp-test262
kind: registry
target: rust
depends:
  - regexp-profile
  - test262
  - script-regexp
  - regexp-pattern-extensions
  - regexp-protocols
affects:
  - REPROFILE-QUAL-1
  - REPROFILE-LITERAL-1
  - REPROFILE-OBJECT-1
  - REEXT-CONTROL-1
  - REEXT-PROPS-1
  - REEXT-SETS-1
  - REPROTO-STRING-1
---

# Native Test262 selection for the proposed RegExp profile

The [case table](regexp-test262-cases.tsv) freezes 5,125 exact Test262 IDs at
revision `380d42b73e4b386bdd4364655ca130b03c3ba735`, corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Each row gives the exact `path#variant`, Test262 phase and error type from
frontmatter, flags, features, includes, original source length and SHA-256,
and the official native profile-42 outcome and reason.
The table SHA-256 is
`a34ddd21bc57bf97121195ce8f6844f5c207b46d93ae7b8827b49b5029711025`.
The source digest covers every original byte, including frontmatter and the
original line endings.

The [generator](regexp-test262-inventory.py) joins a fresh corpus inventory
to the complete frozen native profile-42 report.
It checks pinned corpus identity, one row per ID, the full denominator,
per-ID frontmatter, and inherited nonexecution decisions.
Its rules cover the literal, constructor, prototype, Annex B, staging and
RegExp iterator directories, RegExp feature tags, named cross-context tests
and relevant tests in String protocol directories.
The full report remains the source for per-ID replies and diagnostics
attached by the official runner.

## Selection and predecessor results

| Selection                                     |   IDs | Unimplemented | Harness error | Excluded | Unclassified |
| --------------------------------------------- | ----: | ------------: | ------------: | -------: | -----------: |
| `regexp-development`                          |    81 |            44 |            37 |        0 |            0 |
| `regexp-audit`                                | 2,369 |         1,801 |           568 |        0 |            0 |
| Inventory rows outside both executable shards | 2,675 |             0 |             0 |    2,621 |           54 |
| Total                                         | 5,125 |         1,845 |           605 |    2,621 |           54 |

The development set is an explicit allowlist of originals relevant to the
proposed slice.
Its 81 strict IDs include 9 parse negatives and 72 positives.
An entry in that set indicates a qualification candidate. The official
locked harness or unrelated guest prerequisites can still block it.
Cases that assert mutable intrinsic descriptors also exercise lockdown
differences that require attribution.
The audit contains the other 2,369 runnable originals, including 377 parse
negatives, mixed tests and future work.
The `inventory` selection records existing selector exclusions and open
review IDs at their actual variants.
Both executable shards validate the entire table digest and their ordered
ID digest. They leave the full-release denominator of 103,719 entries intact.

- Literal controls cover bad flags, malformed patterns and braced quantifiers.
  The `escape-pairs` group includes literal `u-surrogate-pairs.js#strict`
  and neighboring astral, dot and class cases.
  The audit's numeric-forward-reference rows
  `test/built-ins/RegExp/S15.10.2.11_A1_T5.js#strict` and
  `test/built-ins/RegExp/S15.10.2.11_A1_T7.js#strict` use
  `/\1(A)/` and `/\1(A)(B)\2/` respectively.
  Both require future control support.
- The Unicode projection audit includes
  `test/built-ins/RegExp/prototype/exec/u-lastindex-adv.js#strict`
  (a low surrogate cannot match alone within a pair) and
  `test/built-ins/RegExp/prototype/exec/u-lastindex-value.js#strict`
  (successful end projects to UTF-16 offset two).
  It also retains the original capture and indices witnesses.
  Guest tests for a caller-supplied interior starting offset remain necessary
  for both success and failure. These upstream tests do not settle that policy.
- Construction covers the call shortcut, false `Symbol.match`, flag override
  and observable constructor/source/flags gets and abrupt completion.
  Generic flags tests exercise read order, truthiness, output order and errors.
  The `unicodeSets` getter identity, receiver and descriptor controls
  and the two `uv` rejection originals exercise the admitted interface.
  Positive `v` pattern tests belong to the audit, including
  `prototype/flags/this-val-regexp.js` with its positive `/./v` assertion.
  The unnamed indices groups test has a named-groups feature tag and only
  constructs `/./d`. Its mixed named-capture neighbors remain audit cases.
- The custom-exec original
  `test/staging/sm/RegExp/RegExpExec-exec-type-check.js#strict`
  calls `RegExp.prototype.test` with a custom `exec` that returns a function.
  Staging's `RegExpExec-exec.js` and `RegExpExec-return.js` use
  `Symbol.match` and are future protocol cases.
  Independent guest tests still need to establish one Get, receiver and
  converted input, result-kind and abrupt completion for generic `test`.
- Symbol matching, replacement, searching, splitting, iterator and related
  String protocol obligations stay in the audit at their inherited
  applicability.
  Feature-tagged and directory-selected Unicode sets, property escapes,
  lookaround, backreferences, named groups and modifiers remain visible even
  when the current frontend cannot analyze their whole body.
  Annex B and other inherited applicability decisions come from the
  unsharded selector, with mixed tests retained at their own exact IDs.

## Native reproduction

Run from the PigIron directory with the pinned corpus.
The example uses the archived native adapter and full profile-42 report.
An independently built native adapter and its unsharded profile-42 report can also
reproduce the table. The generator checks the complete result of every case.
Its stable SHA-256 covers all 103,719 case records, sorted by path and variant.
Each record uses ASCII-escaped compact JSON with sorted keys and a final LF.
The digest is `6c145133cffb952b4d2408443172b058b8880b5a327cbb411739bfdb4852b04e`.
The outer report retains machine-specific build and run provenance.
The official full predecessor report SHA-256 is
`bf6ea2e917f8a4a926814dcd03465a947117091703ab024f2e03a900c8bd271c`.
Its selector SHA-256 is
`fed3cb3b35b0f42cd630e3bab709a2966551458aeb6339c63b199df7d1e004d7`.
The native adapter SHA-256 is
`276b6f3b0dde9e7de5d03c8d2266ebebd8f8875785e7475de3f092f89926a9c2`.

```sh
frozen=/path/to/frozen-verified
corpus=.upstream/test262
out=$(mktemp -d)
node conformance/test262.mjs --corpus "$corpus" --inventory \
  --report "$out/inventory.json"
python3 spec/registries/regexp-test262-inventory.py "$corpus" \
  "$out/inventory.json" "$frozen/full-42.json" "$out/cases.tsv"
cmp spec/registries/regexp-test262-cases.tsv "$out/cases.tsv"

for shard in regexp-development regexp-audit; do
  node conformance/test262.mjs --corpus "$corpus" --target native \
    --engine "$frozen/pigiron-test262" --script-profile 42 \
    --shard "$shard" --report "$out/$shard-native42.json"
done
```

Exit 1 is expected for both native predecessor shard runs.
Each report retains the complete inventory, with entries outside the requested
scope left in their inventory state.
Join the executed rows to the full predecessor report at exact `path#variant`
and compare terminal status, reason, detail and adapter reply.
Both profile-42 shard replays matched the frozen full report for all 2,450
executed IDs, including the complete adapter replies. Every row outside its
shard matched the fresh inventory in each report.
An unsharded native replay with the updated selector reproduced every original
case record and regenerated the same TSV. Its complete report SHA-256 was
`09c604c703c6a67cbbbd2dd38d739414602ba52417d1a5cde2b1ee8654123847`.
The replay selector SHA-256 was
`620157a2bc692f6e91a6980ce4b9cc4c0dc30fe3d39628944f1bc99d9d0c4a34`.
The full native gate uses no
`--shard`, `--case` or `--diagnose-own-method` option.

When the successor adapter becomes available, capture immutable native
predecessor and successor builds and run the same unmodified original-harness
selection in both adapters, plus a retained profile-42 run through the
successor.
Require the original ID sets and predecessor behavior to match for retained 42. Attribute every changed outcome in the full candidate report, including
changes outside this focused inventory.
A negative counts as passed only with its original phase and error kind.
Keep a blocked harness outcome as its actual official status.
For an independent diagnostic twin, keep the exact original-to-twin diff,
demonstrate the blocked harness prerequisite separately and report the
diagnostic result apart from official outcomes.
Profile 43 remains proposed pending native integration and qualification.
