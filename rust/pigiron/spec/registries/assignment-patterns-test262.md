---
id: assignment-patterns-test262
kind: registry
target: rust
depends: [assignment-patterns, test262, script-async-generators]
affects: [ASNPAT-QUAL-1, ASNPAT-GRAMMAR-1, ASNPAT-COMPAT-1]
---

# Native qualification for assignment patterns

The [frozen TSV](assignment-patterns-test262-cases.tsv) records 602 exact Test262
strict IDs, expected phase, original-source SHA-256 and profile-41 official result.
It includes both assignment-expression directories, the array/object
assignment-head files under synchronous for-in/of destructuring directories,
and the adjacent cover and invalid-pattern head controls.
It leaves for-of const/let/var declaration test files to the inherited
binding-pattern profile.
The 543 unimplemented IDs comprise 453 positives and 90 parse negatives.
There are also 57 passing parse cases and two harness errors.
These are predecessors and qualification candidates.
Some originals can still depend on other unsupported syntax or the inherited
locked harness and realm policy.
The native 41 report hashes to
`9be581768f2b5b245fe70554d2cadf0e9925fdb0e67cb8ed22ac0a1926b73984`.
The TSV hashes to
`093853d9c0021751618d40938aa82b549b10f6e20612a958a22ff00d2572734c`.

Using the pinned official corpus, build independent, immutable predecessor and
candidate adapters and record source, toolchain, executable and runner digests.
Retain official native results for both the exact candidate inventory and the
full reports, plus profile-41 execution by the successor adapter.
Compare original ID, terminal status and provenance.
The full reports use the unmodified runner's native selection with no shard and no
diagnostic option, on corpus revision `380d42b73e4b386bdd4364655ca130b03c3ba735`.
The corpus tree digest is
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`
and the release selector digest is
`960842806b1d5a677cfbb0d261dda31b95eed9c9adec754d9436f2cee59263f8`.
Derive the focused official report by joining each full report to the frozen TSV
on exact `path#variant`, requiring one result per ID and checking the pinned original
source digest. This permits the comparison without a new selector or a shard change.
Run the predecessor under its own original adapter and the successor under both
explicit Script profiles 41 and 42 with the same release selector.
Require identical ID sets and complete outcome-and-reason equality for successor
execution under 41, including harness errors and excluded cases.
Existing passing results stay passing.
Any changed official ID outside this TSV must receive a precise attribution
or expose a regression. Review the full diff and add an exact attribution
ledger for cross-context positives and parse changes.
Keep the complete denominator, exclusions, raw and other variants unchanged.
Credit parse-negative success only for a proved parse-phase SyntaxError
before any harness evaluation.
When a new positive gets through parsing but fails at an inherited harness
operation, record that actual official outcome. Diagnostic twins can establish
the assertion under the locked profile, with an explicit diff and prerequisite
control for omitted harness work. Keep diagnostic results out of official totals.
Preserve the 614 frozen strict unclassified IDs and their reasons exactly, including
the foreign eval fixture and the mixed source-compilation case.
Resolve unexpected execution failures or unattributed differences before selecting
a default. The Wasm pass is supplementary after native gates.

Independent guest tests cover strict order and result identity, rest descriptors
and name inference, nested close with thrown-value precedence, for-in keys,
suspension, strict early negatives and lockdown. Add syntax neighbors that
distinguish assignment covers from declaration patterns and ordinary literals,
including empty rest-free patterns, valid parens and trailing comma,
parenthesized non-simple targets, optional chain targets, illegal rest
initializers, strict reserved identifiers and unrelated invalid targets.
Check missing and poisoned return, completed iterators, elision value suppression,
outer label continue and break, complete-plus-early abrupt errors, default
function and class naming, super/private targets, and unresolvable/global
reference selection across callback reentry.
Require assertions of identity and effect order rather than only scalar success.
The synchronous for-in pattern directory currently supplies no selected strict
positives, so the independent live for-in and labeled transfer vectors are
required.
Separate target-key expression evaluation from target-key coercion and mutate a
retained receiver variable or method-home prototype during extraction.
Check a previously unresolvable name that becomes a global property and a
resolved configurable global property deleted by extraction.
For retained Script lexical references, run suspend/resume under both the
synchronous generator and ordinary async frame kinds.

In native SQLite use persistent guest state reachable from an admitted compartment.
Compile three parallel families of initial sources for synchronous generator,
ordinary async function, and async generator contexts.
Each uses the same side-effecting getter and selected member receiver, with a
default that suspends on yield or a pending await.
Put another destructuring pattern inside a for-of head to carry both pattern and
loop ownership in at least one family.
For each execute the identical admitted bytes uninterrupted and with separate
process reopen immediately after suspension, then use the same resumed value.
Check the durable log after completion for RHS/key/receiver/default entry and
setter exactly once and in order, the exact assigned value, the completion and
the final owner/cleanup state.
Repeat with a thrown marker or rejected Promise, compare error identity and
inner/outer close ordering, and retry from a separately reopened checkpoint
after forcing a one-short budget on the settlement or publication turn.
Prove every failed system turn leaves the earlier checkpoint and persistent guest
log unchanged.
For exact-byte tuple and verifier negatives use an independently built historical
41 case and changed 42 header/profile/schedule/extension cases.
A verifier negative mutates a retained selected reference or pattern operand
into a valid but wrong role, or swaps two nested owners while leaving keys
canonical. Verify rejection before dispatch and equality of the pre-attempt
checkpoint and guest log. Exercise old-reader rejection, exact old replay,
same-profile transfer, and rejection of mixed authority at import/wake.
Record artifact headers, release tuple, exact observations and traces.

## Native qualification results

With the original harness, the 602-case selection produced 147 trusted strict parse
passes, 453 harness errors at the inherited assignment to `Test262Error.prototype.toString`,
and two compile-time unsupported cases containing BigInt literals.
Ninety of the parse passes are new in profile 42.
The own-method diagnostic passed 544 cases, including the same 147 parse cases.
A separate harness diagnostic enabled the remaining 56 admitted positive bodies to
run their original property assertions. Two further diagnostic programs removed only
the unsupported BigInt receiver and exercised the other iterator-close assertions.

The complete native run reproduced all 103,719 profile 41 rows with the candidate.
Profile 42 changed 579 rows, including 541 in the selected inventory.
Among the 38 other changes, 35 newly admitted programs reached the inherited harness
assignment, and three invalid parenthesized object covers raised a parse-phase SyntaxError.
The two previously recorded Unicode-version failures retain their classifications.

| Full strict inventory outcome | Profile 41 | Profile 42 |
| --- | ---: | ---: |
| passed | 2,277 | 2,370 |
| harness-error | 31,407 | 31,893 |
| unimplemented | 4,451 | 3,872 |
| failed | 2 | 2 |
| unclassified | 614 | 614 |
| excluded | 11,511 | 11,511 |

Reproduce the official native shard with the pinned corpus and the
[repository runner](../../conformance/README.md). From the repository root:

```sh
cargo build --offline --locked --release -p pigiron --features conformance-cli --bin pigiron-test262
node rust/pigiron/conformance/test262.mjs --target native --corpus "$corpus" \
  --engine target/release/pigiron-test262 --script-profile 42 \
  --shard assignment-patterns-development --report "$report_dir/assignment.json"
```

Omit `--shard assignment-patterns-development` for the full inventory.
Use a separate output file when running `--diagnose-own-method`.
The archived adapter digest is `276b6f3b0dde9e7de5d03c8d2266ebebd8f8875785e7475de3f092f89926a9c2`.
The full profile 42 report digest is `bf6ea2e917f8a4a926814dcd03465a947117091703ab024f2e03a900c8bd271c` and the
exact attribution ledger digest is `e8e81dd78e5db018419d32cfb70200c7251e6f98e5dbc869c13aa9b86b94b7c0`.

The [native three-process replay test](../../tests/assignment_patterns_checkpoint.rs)
preserves every point of a parked SQLite checkpoint after a one-credit-short attempt.
Cold settlement and verification produce the same final points and outbound bytes as
uninterrupted execution. The normal and abrupt settlement costs measured in guest credits
were 118 and 102 for a synchronous generator, 197 and 152 for an async function,
and 298 and 201 for an async generator.
The frozen profile 41 generator checkpoint reopened without readmission and retained
its exact 247-credit settlement and both ordered output records.

## Complete native Rust qualification

The frozen all-features suite at `4f9dbd1dc7e5da70c1f6f2687e640fa9517cb1a7`
passed 1,028 tests, with zero failures and 33 ignored entries.
The native test log has SHA-256
`453370b935a2da178e5e33985a5ad1e8ec1c541bfedfefe5a5bbce1f6f4a8b99`.
The cold indexed lookup used 68 guest credits, 134 logical reads (7,143 bytes) and
116 SQLite records (7,356 bytes) at both 1,024 and 1,000,000 distinct object keys.
The focused SQLite trace recorded 3,838 VM steps and zero full-scan steps.

The native checkpoint host used 154 credits for setup, 97 for settlement and 51 for
verification. Its retained consumer emitted byte 95 after 224 credits.
After the complete native suite passed, Chrome 158 reproduced the native results in both
directions of ordinary and retained-consumer checkpoint transfer.
