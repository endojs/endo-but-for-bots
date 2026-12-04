---
id: regexp-scoped-native64
kind: registry
target: rust
depends: [regexp-scoped-modifiers, script-regexp-unicode-properties, object-enumeration-qualification, intrinsic-manifest-v30]
affects: [REGUESTSCOPE-PROFILE-1, REGUESTSCOPE-SELECT-1, REGUESTSCOPE-LITERAL-1, REGUESTSCOPE-CALL-1, REGUESTSCOPE-EXEC-1, REGUESTSCOPE-STATE-1, REGUESTSCOPE-WORK-1, REGUESTSCOPE-QUAL-1]
---

# Native Script profile 64 RegExp integration

## Tuple

| Field | Native base delivery |
| --- | --- |
| Script profile and goal | `64` (`RegExpModifiers64`), Script `1` |
| Wire header after `PIGIRON\0` | `02 00 40 00 01 00 00 00 00 00 00 00` |
| Checkpoint format | `64` |
| Fuel schedule | `pigiron-script-work-64` |
| Realm manifest | `locked-realm-bootstrap-v30` |
| Point and physical layouts | Profile 63 layouts, including SQLite layout 3 |

Inherit the profile 63 grammar outside RegExp patterns, plus instruction framing,
function metadata, grant and continuation encodings, and intrinsic manifest.
For source authentication use the existing SHA-256 frame with domain
`pigiron-source-v1\0`, profile and goal bytes `40 00 01 00`, UTF-16 unit
count as u32 little endian, and original UTF-16LE units.
Compiler selection gives no authority to provision or use a different head.
Opt-in routes cover native memory and SQLite, including SQLite reopen in a fresh
process on the original lineage. Preserve the predecessor's existing native-only
admission boundary for the candidate.

The integration boundaries include the [literal adapter](../../src/compiler/regexp_literal.rs),
[Code verifier](../../src/program_wire.rs),
[shared RegExp adapter](../../src/regexp.rs),
[constructor](../../src/vm/regexp.rs), [exec](../../src/vm/regexp_exec.rs)
and [native validation](../../src/sqlite/regexp.rs).
Use the shared authenticated selection at these boundaries, including native memory
publication. Use the established checkpoint admission check before any
format-specific decoding in [logical transfer](../../src/store/transfer.rs).

## Work schedule

- Keep the predecessor's separate 16,777,216-event trusted balances for source
  ingestion, whole-artifact verification and each stored source/flag validation.
  Each ingestion or verification pass shares its balance across all its literal
  scans, admissions, projections and builds. These are host counters.
- In construction and exec, each reached frontend or matcher event takes one
  delivery credit before the work. Pass the remainder across admission,
  projection and build, including the spent prefix on syntax and resource exits.
  Exec continues against the same delivery balance through prepare, eligible
  attempts and projection. A scope term pays the ordinary Emit, Project,
  ValidateTerm, BuildTerm and reached Visit. The opener's accepted units pay
  the ordinary frontend consumption events. There is no distinct flag-change event.
- Retain one credit before a RegExp state header read and
  `ceil(bodyUnitCount / 64)` before reading its source point.
  Retain one before allocating an instance and
  `1 + ceil((bodyUnitCount + flagsCount) / 64)` before staging companions.
  Keep the inherited property, coercion, call, dispatch, prototype, lastIndex
  and output projection work in its original order.
  Verified literal dispatch incurs no runtime scan, admission, projection or build.
  Keep existing source, input, matcher, artifact, allocation and store read bounds.

### Exact leaf splits

For source text `/(?i-:)/`, the scanner pays eight Lex events.
The six-unit body yields `Scope(add i), Empty` at admission, with six Decode,
six Consume and two Emit events. It then pays two Project, two ValidateTerm
and two BuildTerm. Each trusted literal verification pass uses 28 leaf events.
Construction or reconstruction for the same original pair uses 20 leaf events.
At exec on empty input, preparation uses zero Decode events and one attempt
pays Start, Visit, Visit, Accept. The full match is 0..0.
These splits exclude the ordinary guest operations and point charges.
For this body the header and source cost two credits together when read, and
staging the body and empty flags costs two credits.

For `(?i-i:)` with empty flags, seven Decode and five Consume have been
paid before the colon. With 12 available leaf credits the constructor stops
for fuel while trying to consume the colon. With 13 it pays for the colon
and yields Pattern, which maps to a guest SyntaxError in construction.
No Emit, Project or matcher event is reached.
Measure where the leaf balance begins separately from the whole-delivery
threshold. Use the outer schedule to check the exact and one-short delivery
budgets as well as the leaf credits.

## Qualification

| Boundary | Native witness and required outcome |
| --- | --- |
| Profile selection | Produce genuine 63 and 64 artifacts of the same modifier-free Script, check their fixed headers and authenticated digests, and dispatch each with its own tuple. Exchange artifacts and reject both mismatches before guest effects. Require exact format, schedule and manifest at reopen and publication. Keep profile 63 and a retained consumer tuple as controls. Candidate consumer, browser and logical transfer admission fail closed. |
| Literal ingestion and verifier | In dormant Code use `/(?i-:)/` and require the complete immediate `8c 06 00 00 00 00 28 00 3f 00 69 00 2d 00 3a 00 29 00`. Invoke the site twice and check distinct objects with identical initial descriptors. Place `/(?i-i:)/` in a dead branch to demonstrate early rejection. Change the immediate above from `2d 00` to `69 00` and expect Format for duplicate modifiers. Also corrupt a delimiter-equivalent slice, count, or instruction target and verify rejection before dispatch. Exercise division next to a scoped literal and the inherited adjacent Unicode flag escape check. |
| Constructor and errors | Run literals and dynamic construction over the shared scope witnesses, passing original strings and flags. Include a dynamic body containing a raw line terminator that the literal scanner rejects. Observe P then F coercion effects before a caught SyntaxError for `(?i-i:)`; verify exact prior effects and that a reentrantly created object survives this caught throw. In profile 63 the same scoped syntax retains its incumbent classification. An unchecked construct elsewhere in the candidate pattern retains its inherited disposition. |
| Observables | On `/(?i:a(?-i:b)c)d/dy`, check source spelling, outer ignoreCase false, flags `dy`, full indices [0,4] and lastIndex 4 for `AbCd` from zero. Reset to zero, try `ABCd`, require null and lastIndex zero. Use `/(?=(?i:(\p{sc=Dsrt})))/du` on a Deseret pair for indices [0,0] and capture indices [0,2], including the original captured units. Test scoped removal of global `m` and `s`, alternatives, repeated scope, and numeric backreference sites with opposite effective `i`. |
| Metering and rollback | Confirm the exact splits above. Stop immediately before a scope-related event in constructor admission, then in exec reconstruction and matching, on otherwise identical state. Include an administrative stop after a stateful lastIndex update and before match projection finishes. Compare grant prefix and durable checkpoint, allocation frontier and observable effects to the preceding committed state. Rerun with sufficient work and check the result and single publication. Compare a modifier-free source, construction and exec against 63 for equal RegExp work. |
| Persistence | Save an aliased scoped RegExp, an object-valued lastIndex with observable conversion, an extracted intrinsic exec, and dormant literal Code. Use normal execution on a warm store and in a fresh SQLite process from equivalent committed state and compare effects, captures, aliasing, public flags and exact work. Inspect the original point bytes and check that lastIndex-only publication performs no trusted source compile. Check native memory and SQLite validation of changed source/flags, and reject a malformed pair or its missing companion, a wrong manifest or schedule, and a dirty or missing validation proof. Compare cold-open and lastIndex-only work with unrelated RegExp owners present and absent. |
| Original conformance | Rerun the 70 pinned originals recursively under `test/built-ins/RegExp/regexp-modifiers/` and record per-original results with original harness and metadata. The wider 230-file tag remains separately accounted; record observed harness blockers and remaining unsupported dependencies without treating a local diagnostic as an original pass. Rerun inherited strict RegExp and native integration regressions. Record candidate and retained profile identifiers with the results. |

Use the existing [scoped integration witnesses](regexp-scoped-modifiers.md#integration-witnesses)
for cases that combine nested scope, lookahead, alternation, repetition, property
classes and numeric reference sites.

## Native development observations

The [per-case results](regexp-modifiers-native64-cases.tsv) cover all 230 strict
originals tagged `regexp-modifiers` in the pinned Test262 corpus.
Profile 64 passed 83 originals and reached a harness error in the other 147.
All 70 files in the modifier directory advanced from unsupported admission in
profile 63 to the harness's attempted write to the frozen inherited `toString`.
The separate own-method diagnostic passed 230 of 230, including those 70.
It changes the harness setup to define an own method explicitly.
The original and diagnostic runs use separate result columns.
Both profiles returned identical original outcomes on the 81-case inherited
`regexp-development` shard, with nine passes and 72 harness errors.

Run `conformance/test262.mjs` with the pinned corpus, native adapter,
`--script-profile 64 --shard regexp-modifiers-development`.
Add `--diagnose-own-method` for the diagnostic column.
The tested native adapter SHA-256 is
`af321d4b947d1b05d6b67b8b7b0adb067bbbd1a2f1ed9ae42e810f2b479a410b`.
