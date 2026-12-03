---
id: regexp-test262-lookahead-v2
kind: registry
target: rust
depends: [regexp-guest-lookahead-v2, regexp-test262, script-regexp]
affects: [REGUEST-QUAL-1]
---

# Native qualification of RegExp lookahead and numeric references

## Exact original Test262 witnesses

Select the following eight original strict IDs at corpus revision
`380d42b73e4b386bdd4364655ca130b03c3ba735`, tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Pin their bytes, includes, phase and error type to the rows of the incumbent
[case table](regexp-test262-cases.tsv), SHA-256
`a34ddd21bc57bf97121195ce8f6844f5c207b46d93ae7b8827b49b5029711025`.
The exact 43 records below were checked in the
[official audit report](regexp-test262.md#native-profile-43-development-results)
whose SHA-256 is
`a6ed444f4914464ef87f93f2fe7194cc86903140abc351211d599729b13828ba`.
The audit replay joined every executed record to the unsharded 43 report.

U means `outcome: unimplemented` with `reply.status: unimplemented`.
P means `outcome: passed`, parse-phase SyntaxError throw, with
`harnessEvaluated: 0`. H requires reaching the inherited original-harness
gate at harness 1, runtime TypeError. Its official classification is
`harness-error` while that frozen harness blocker persists.
No H row counts as a guest execution pass.

| Exact ID | Native 43 | Native 44 gate |
| --- | --- | --- |
| test/built-ins/RegExp/S15.10.2.11_A1_T5.js#strict | U | H |
| test/built-ins/RegExp/S15.10.2.11_A1_T7.js#strict | U | H |
| test/built-ins/RegExp/lookahead-quantifier-match-groups.js#strict | U | H |
| test/language/literals/regexp/u-invalid-optional-lookahead.js#strict | P | P |
| test/language/literals/regexp/u-invalid-optional-negative-lookahead.js#strict | P | P |
| test/language/literals/regexp/u-invalid-range-lookahead.js#strict | P | P |
| test/language/literals/regexp/u-invalid-range-negative-lookahead.js#strict | P | P |
| test/staging/sm/RegExp/empty-lookahead.js#strict | U | H |

Use original bytes and the official runner, exercising `--case PATH#strict`
for each row or extracting the records from a complete report. Keep
independent native guest execution evidence for the positive patterns even
when the original harness cannot run them. Record a diagnostic own-method
replay separately if used.

## Native runs and reports

Build from the repository root and run the official adapter from PigIron:

```sh
cargo build --locked --offline -p pigiron --features conformance-cli --bin pigiron-test262
cd rust/pigiron
for profile in 42 43 44; do
  node conformance/test262.mjs --target native --corpus "$corpus" \
    --engine "$candidate" --script-profile "$profile" \
    --report "$out/full-$profile.json"
done
```

Use absolute paths for those variables. Preserve output and status from every
invocation. Verify the selector admits 44 only as an explicit native profile
and differs from the baseline only for the added dispatch. Collect the
unsharded original-harness reports and keep their 103,719 distinct records
each, corpus identity, exclusion decisions, scheduling metadata, adapter
and selector digests and provenance. Reproduce the archived official full
43 report (SHA-256
`5f1e288bffcce03f0c58fa823173d66be90f290545bfefa3cc2cb3019ca0f780`)
and full retained 42 report to compare complete case records, keyed by exact
path and variant, including phase, detail, error, reply and exclusion reason.
No difference is allowed for retained 42 or 43, across all records.
Compare the complete 44 report with 43 and record every differing record
including cross-context cases, with old and new observations and attribution.
An unrelated change is a qualification failure. Keep unchanged inherited
failures and real negative phase disagreements visible. A change from
unimplemented to harness failure has no implication for runtime correctness.
An earlier profile is neither relabeled nor recompiled as 44 for retention
qualification.

Run `cargo test --locked --offline -p pigiron --all-features --no-fail-fast`
from the repository root. The native restart and transfer targets to extend
or reuse are `regexp_checkpoint`, `regexp43_routing`,
`regexp_literals_aot`, `regexp43_construction`, `regexp43_predecessor`
and `regexp43_consumer_transfer`. Launch a fresh process on the persisted
SQLite fixture and use the genuine old producer executable for the
predecessor checkpoints. Exercise both an already-created instance and a
dormant /lookahead-with-reference/ literal in a persisted function. Preserve
alias identity to the same RegExp, callable and shared intrinsic, object-valued
lastIndex with a visible coercion and own descriptor attributes, captures,
and exact output. Run the retained 43 fixture under the new reader at its
known warm/cold 451 and consumer 1,958-credit cuts and 1,957-credit abort.
Keep the genuine 42 fixture in the same suite.

For the 44 restart witness, persist the literal from REGUEST-WORK-1, its
alias, saved exec identity, a dormant function returning the same source,
and a lastIndex object whose numeric conversion returns zero. From independent
branches of the same checkpoint run to the same successful observable result
and dump logical points. Repeat with the empty-full/longer-capture Unicode
vector. In each branch verify result and lastIndex through a subsequent delivery.
Exercise malformed tuple/Code/heap imports and dirty proof rejection,
including a source valid under 44 but unsupported under 43 in a canonical
43 logical image. Use program installation and store import separately so
each ingress can reject independently.

Extend the existing consumer fixture without changing its retained 43
tests. Use the parked 44 consumer to emit byte `[42]`, then execute the
REGUEST-WORK-1 literal through aliased state, then emit `[1,1,43]`
(one match unit, one capture unit, final marker). Preserve the literal and
reference syntax in durable Code and resume the consumer pin on both the
warm store and a fresh SQLite import in another process. Both outputs use
tag 35 in order at ordinals zero and one. Derive the whole-delivery exact
budget from the successful warm run, reporting the RegExp subtotal,
total and the independent inherited cost breakdown. Replay exact and
one-short from the same seed. At exact compare canonical head, points,
pin disposition and output bytes. At one short and on stops inside the
assertion/reference, check the old head, points, pin and public outbox
remain unchanged, with no publication. Also compare a constructor resource
stop after a hook staged an earlier mutation and an ordinary catchable
constructor SyntaxError after the same hook, exercising both completion routes.

## Cold behavior

Reproduce the separate-process middle-key Map wakes in 1,024- and
1,000,000-object SQLite fixtures from before open through publication
using `python3 rust/pigiron/tests/support/sqlite-page-probe.py
cold_bound_object_map_current_profile_at_two_scales` from the repository
root. Exercise 44 explicitly if the existing probe defaults to an older
profile. Record logical reads/bytes, tracked SQLite rows/bytes, VM steps
including proof and schema work, full scans including untracked ranges,
collection/mixed page acquisitions and charged bytes, guest credits and
publication work. The path must stay within the inherited provisional
48- and 84-page budgets, show no owner/pattern enumeration and preserve the
68 guest credits and inherited logical work for the same fixture.
Repeat bounded wake and a lastIndex-only publication with zero versus 128
unrelated RegExp owners. Record ordinary-property insertion and overwrite
costs against 43 and attribute added work and any proof or trigger schema
changes. Use the incumbent
[cold validation measurements](../holes/regexp-cold-validation-scan.md)
as comparison data.
