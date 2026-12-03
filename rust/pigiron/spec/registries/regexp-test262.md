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

# Native Test262 selection for the native RegExp development profile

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

For each successor build, capture immutable native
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
Profile 43 is available for explicit native testing. Its open Unicode result projection
remains a release qualification condition.

## Native profile 43 development results

The native AOT compiler and VM at `739f0edf7` (tested worktree commit `baca6b276`)
ran the pinned corpus in strict
Script mode on arm64 macOS.
The full run used the original harness and no shard.
The same binary replayed profile 42 and reproduced all 103,719 predecessor records
by exact test ID and variant, including each phase, error, reply and exclusion reason.

| Original harness selection | Passed | Failed | Harness error | Unimplemented | Excluded | Unclassified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| All 103,719 entries, retained 42 | 2,383 | 2 | 31,893 | 3,885 | 64,942 | 614 |
| All 103,719 entries, candidate 43 | 2,535 | 15 | 32,682 | 2,931 | 64,942 | 614 |
| Development, 81 entries | 9 | 0 | 70 | 2 | 0 | 0 |
| Audit, 2,369 entries | 140 | 13 | 1,210 | 1,006 | 0 | 0 |

All 954 changed records previously reported unimplemented.
The 152 new passes reported the original expected parse-phase SyntaxError before the
first harness file ran. Of those, 149 are in the RegExp shards and three are cross-context
comment and function-body cases.
Another 788 reached the strict harness's assignment to the frozen inherited
`Object.prototype.toString`. One additional audit entry reached the source limit.
The 13 new failures are positive optional Annex B syntax cases rejected during strict
parsing. They remain failures in the current selector.
The two inherited failures concern Unicode 17 identifiers in class syntax.
The runner still reports an unreviewed exclusion ledger.
Both shards reproduce the full report for every selected ID.
The [per-case changes](regexp-native43-changes.tsv) give the exact IDs and observations.

The runner's separate own-method diagnostic substitutes an explicit own property
definition in `sta.js`. Its development results were 62 passes, 3 failures,
14 harness errors and 2 unimplemented. Its audit results were 792 passes, 493 failures,
66 harness errors and 1,018 unimplemented.
The development failures isolate the inherited frozen `constructor` assignment,
missing `String.prototype.slice`, and a null-escape test with missing String construction
and protocol methods. The 14 development harness errors reach the missing
global `Function` in `propertyHelper.js`. The two unimplemented inputs require BigInt.
Those diagnostic observations have a different harness identity and denominator
from the full official run.

| Native artifact or report | SHA-256 |
| --- | --- |
| Selector and profile policy | `f6a05ea542a1c368d18cc5d0e3802760772ae85ee0ff99cc020c42e49c6de316` |
| Predecessor 42 binary | `276b6f3b0dde9e7de5d03c8d2266ebebd8f8875785e7475de3f092f89926a9c2` |
| Candidate binary | `68c4e9a2b75ac4e3ab4fdeb3268478eafa1bdceda660f96745ac0e502a94266d` |
| Predecessor 42 full | `bf6ea2e917f8a4a926814dcd03465a947117091703ab024f2e03a900c8bd271c` |
| Retained 42 full | `48a9ce530bd1c1d6b3e70669ec4bd8b73129f40bce98d7d0dde428ea4f785b20` |
| Candidate 43 full | `5f1e288bffcce03f0c58fa823173d66be90f290545bfefa3cc2cb3019ca0f780` |
| Official development | `ae88ce4c9995244556efbea01330850f57fc9af7f6cf489fcac2072d47d1cbfc` |
| Official audit | `a6ed444f4914464ef87f93f2fe7194cc86903140abc351211d599729b13828ba` |
| Own-method development | `f6e31bd149e44614108a5cd83026163eb1ba525120c6fff40cbc8fe17b1940ec` |
| Own-method audit | `b6f998292defede028b68c3ee8a40424475daabdaf7b2a2a9134ba5b260ddbf8` |
| Per-case changes | `7e54429516e24e6dd0af0a9552b06a3330ca727b4281d7079e21076a9dc0cac3` |

The JSON reports also include the executable path.
For replays on another machine compare the records by ID and variant.
Build `pigiron-test262` with `--features conformance-cli` and run
`conformance/test262.mjs --target native --corpus CORPUS --engine BINARY --script-profile 43`.
Add `--shard regexp-development` or `--shard regexp-audit` for the corresponding selection.
Use `--report FILE` to retain each run.

## Native restart and rollback

The final native Cargo run used
`cargo test --locked --offline -p pigiron --all-features --no-fail-fast -- --test-threads 3 --show-output`.
Across 150 Cargo harnesses, 1,080 tests passed, zero failed and 37 were ignored.
The totals use the terminal result of each harness, counting subprocess fixtures
only through their parent test.
The complete native log has SHA-256
`ad8e4898783f9882764cefc98ebae9e617b5dea75ef38a5a1d3031a8da5d33f6`.

The [SQLite restart fixture](../../tests/regexp_checkpoint.rs) verifies a saved
RegExp, its aliases, an object-valued lastIndex, dormant literal Code, descriptors
and captures after closing the process. The warm and cold match paths both used
451 credits. A subsequent verification used 102 credits.
The [consumer transfer fixture](../../tests/regexp43_consumer_transfer.rs)
imports a suspended delivery into a fresh SQLite store and reopens it in another
process. At 1,958 credits it produces the same checkpoint and ordered output
bytes as the warm delivery. At 1,957 credits it preserves the original checkpoint
and releases no output.
The [predecessor fixture](../../tests/regexp43_predecessor.rs) resumes a parked
async generator in a database written by a genuine profile 42 process.
The [SQLite measurements](../holes/regexp-cold-validation-scan.md) give the
million-object Map results and the cost of validation on ordinary writes.

After native qualification, the [browser transfer fixture](../../browser/consumer-transfer.test.mjs)
also resumed that guest in both directions between native SQLite and Chrome 158 IndexedDB.
Both directions spent 1,958 credits and published the same ordered syscall at ordinal zero,
tag 35, with payload bytes `[42, 1, 2, 43]`.
