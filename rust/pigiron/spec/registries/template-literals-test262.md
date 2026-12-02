---
id: template-literals-test262
kind: registry
target: rust
depends: [script-template-literals, script-promise-combinators, test262, sqlite, browser, test262-template-promise-helper]
affects: [TEST262-SELECT-1, TEST262-RUN-1, TURN-QUIESCENCE-1, AOT-RESTART-1, BROWSER-PARITY-1]
---

# Template literal qualification

## Exact Test262 inventory

Use the [pinned revision](../sources.json)
`380d42b73e4b386bdd4364655ca130b03c3ba735` and inventory tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Register `template-literals-development` with the following strict IDs, including the
whole applicable tagged and untagged directories. Prefixes below are relative to `test/`.
All ordinary strict/sloppy variants are counted separately.

| Path or path match | Total variants | Strict selected | Sloppy excluded | Other outside profile |
| --- | ---: | ---: | ---: | ---: |
| `language/expressions/template-literal/` | 114 | 56 | 57 | 1 |
| `language/expressions/tagged-template/` | 48 | 17 | 23 | 8 |
| `annexB/language/expressions/template-literal/` | 2 | 1 | 1 | 0 |
| `language/expressions/optional-chaining/early-errors-tail-position-*` containing `template-string` | 16 | 8 | 8 | 0 |
| `language/expressions/assignmenttargettype/*templateliteral.js` | 12 | 6 | 6 | 0 |
| `language/expressions/yield/rhs-template-middle.js` | 2 | 1 | 1 | 0 |

The 89 strict IDs above, sorted in `test/...#strict` form, each followed by LF, have
SHA-256 `655920267d5686b667f4796f5966caa4463049431b76ea513c7d73b6e94ae2ce`.

Keep all source and harness files unmodified. The Annex B path's strict case is a
negative asserting the strict early error. The twelve assignment-target variants
exercise three template-result forms with and without grouping. All eight strict
optional-chain cases must produce a parse-phase SyntaxError, including sequences
that would be valid if the newline inserted a semicolon. The generator case uses
the combined lexical goal after a bare yield and must pass on an ordinary strict run.

Record the exact out-of-slice strict IDs and scope reasons as follows.

| Path relative to `test/language/expressions/` | Reason |
| --- | --- |
| `template-literal/mongolian-vowel-separator-eval.js` | Compiles new source through eval. Keep the non-eval counterpart selected. |
| `tagged-template/cache-differing-expressions-eval.js`, `tagged-template/cache-identical-source-eval.js`, `tagged-template/cache-eval-inner-function.js` | Require fresh runtime Parse Nodes from direct eval. |
| `tagged-template/cache-differing-expressions-new-function.js`, `tagged-template/cache-identical-source-new-function.js` | Require runtime Function construction from source. |
| `tagged-template/cache-realm.js` | Uses the already excluded `$262.createRealm` host capability. Compartments share a Realm and cannot substitute for this host API. |
| `tagged-template/tco-call.js`, `tagged-template/tco-member.js` | Require proper tail calls. The existing inherited call-stack boundary is unchanged. |

Both proper-tail-call cases remain selected in the full ES2025 release inventory.
Only the template development shard omits them.
Review any changed applicability using the exact strict case ID. Apart from the named
scope cases, this registry makes no exclusion based on the presence of another feature,
a harness result, a similarly spelled path, or observed failure. Keep adjacent
`language/expressions/new.target/value-via-tagged-template.js` separately reported under
the existing new.target boundary, and the 30 strict `built-ins/String/raw/` cases under
the independent String.raw intrinsic boundary. The 17 module top-level await
`*template-literal.js` files, dynamic-import companion and staging cases retain their
independent disposition. Scan the full corpus for newly compiling cases outside the
shard, including harness uses. Report the exact strict IDs and status changes.

## Native acceptance

Run the official native shard and full strict reports with the same corpus, selector
and harness for 29 and 30. Require the official selected template shard to pass and to
match the same cases in the official full profile 30 run. Report wrong phases, body
failures, harness failures and locked-primordial assumptions separately. Use the inherited
historical tuples as controls, including 29 plain and consumer, and verify that profile 30
can read only its corresponding saved artifact, profile and grants. Reduced-harness
diagnostics and external engines supply neither acceptance nor compatibility evidence.

Use the original `harness/promiseHelper.js` with byte SHA-256
`76cf933b2a7069dc22fcff70d6d4f082ab777b3485e08b79ab4d6a18aef9df9c`.
Re-run the official strict Promise combinator shard and the existing Promise paths
using that include. Record before and after outcomes and which failures move beyond
harness compilation. Independently run the unchanged include through the normal native
strict harness with its assertion dependencies and require a call to checkSettledPromises
over one fulfilled and one rejected entry, supplying a nonempty message to exercise
all interpolated paths. Through the standard parse-only request, require the exact
SyntaxError diagnosis for an untagged invalid escape, an optional-chain tag and an
invalid assignment target. Reject Unsupported as evidence for those early errors.
Require parse success for `` (0)`p${0}`; `` and distinguish its execution-time TypeError.

Use native acceptance with an actual SQLite file and distinct processes for checkpoint
proof. Provision two authorized compartments in one isolate with the exact same compiled
Script grant, as well as a compartment with no grant. Run the shared Script in the first,
retain cooked and raw references, and close the process. In a fresh runtime-only process,
evaluate the same admitted artifact in the second, compare the returned references to
the first via already-authorized references, and inspect descriptors. Exercise the same
site through multiple closures from one function body, distinct sites in that body,
different functions at the same function-relative instruction offset and distinct
artifacts with equal template text. For the latter, compile the same Script with a
trailing comment added. Confirm that the two instruction positions coincide and that
changing exact source yields different artifact digests and different template objects.
Include a fresh isolate control and keep its independent Realm and grant space separate. Prove unauthorized compartment and guest grant requests
do not resolve cached code. Repeat top-level execution and closure invocation both before
and after reopen through the two compartment contexts. Use a redeclaration-safe top-level
source such as an expression with an endowed tag. A transient in-memory cache or a
new SQLite file with seeded fixture state cannot provide checkpoint evidence.

Suspend a tagged site after obtaining the tag and object and evaluating one substitution.
Use a promise and separately a generator with bare yield, preserving a log of exact
side effects and strong aliases to the first substitution. Close and reopen with SQLite.
Resume with fulfillment or next in one fixture, rejection or throw in another, and
generator return inside try/finally in a third. The normal path calls only the originally
loaded tag with the exact receiver, cached object and values in order. Catch or finally
gets the inherited completion. No earlier expression, lookup or getter runs again.
For untagged templates, use the same suspension tests with a coercion hook logging the
String hint before the suspended substitution. Finish with ordinary string assembly
and preserve standard finally ordering.

Use a caught tag/substitution throw to exercise a cache that remains staged in a
successful delivery. Induce fuel or storage failure independently before lookup, each
allocation, each index, each integrity point and the site write. Reopen and verify retry
allocates and publishes the same complete pair as an uninterrupted control, with no
allocations, outputs or site left by a failed attempt. Compare a one-site cold hit with
one among many unrelated sites, and record exact read counts and logical fuel.
Mutate artifact metadata, control-flow joins, a suspended String slot, cache width,
object kind and explicit transfer point shape one at a time. Require rejection at
the applicable validation boundary.

After native acceptance, run the matching strict browser shard and real Wasm
native-to-browser-to-native checkpoint transfer. Retain both cooked and raw aliases
and a suspended substitution across the transfer. Compare identity relationships,
descriptor observations, ordered output and logical schedule with the native controls.
Record corpus, runner, selector, native and browser artifact digests.
