---
id: script-regexp-unicode-properties
kind: registry
target: rust
depends: [regexp-pattern-extensions, regexp-guest-lookahead-v2, regexp-frontend-lookahead-v2, regexp-matcher-lookahead-v2, regexp-unicode-properties-16, regexp-frontend-properties-v3, regexp-matcher-properties-v3, script-regexp, regexp-test262]
affects: [REEXT-PROPS-1, REEXT-SOURCE-1]
---

# Script profile 54 RegExp Unicode property escapes

Profile 54 covers code-point property escapes in `u` and `iu`, with any other
already admitted compatible flags.
The development tuple uses Script profile 54, wire 2, and the inherited realm manifest v23.
Fresh base checkpoints use format `54` and schedule `pigiron-script-work-54`.
Consumer invocation appends `+consumer-invoke-1` to both identifiers.
The browser selector requires its own checkpoint and replay witnesses.
The existing [Script RegExp ABI](script-regexp.md) and
[guest lookahead integration](../nodes/regexp-guest-lookahead-v2.md) supply the observable
construction, execution and state transitions.
The pinned [ECMA-262 pattern](../upstream/ecma262-regexp-pattern.md) and
[compile](../upstream/ecma262-regexp-compile.md) rules supply the grammar and matching
semantics, and the [Unicode 16 registry](regexp-unicode-properties-16.md) fixes property
resolution and raw code-point membership.
Use separate successor frontend and matcher contracts to extend the closed
[REFLOOK](../nodes/regexp-frontend-lookahead-v2.md) and
[RELOOK](../nodes/regexp-matcher-lookahead-v2.md) leaves.

## Production grammar and admission

Route through the authenticated execution profile at all shared boundaries.
The production seams are the [literal frontend adapter](../../src/compiler/regexp_literal.rs),
[Code verifier](../../src/program_wire.rs),
[shared compilation and stored-pattern validation](../../src/regexp.rs),
[native construction](../../src/vm/regexp.rs),
[exec reconstruction and projection](../../src/vm/regexp_exec.rs),
[SQLite publication](../../src/sqlite/regexp.rs) and
[logical transfer](../../src/store/transfer.rs).
Select one compatible frontend, matcher and Unicode property provider for each authenticated
tuple and use that selection through all those paths.
Keep the selected law for source ingestion, entire artifact verification, constructor calls,
exec, changed-owner publication and logical import.
Flag and pattern content determine syntax within the selected profile.

- Preserve the grammar-selected slash scanner and exact original UTF-16 body and flag
  slices for literals.
  Scan, admit, project and compile every literal including dead or dormant code.
  The wire verifier synthesizes the exact token and verifies all spans and immediate
  framing before using the same admission and compilation.
  Dispatch a verified literal by allocating a fresh ordinary RegExp instance with its
  original fields and inherited lastIndex definition.
- Preserve inherited IsRegExp, call versus construct, newTarget, prototype, branded
  source/flag copying and ToString order for dynamic construction.
  Admit the exact converted body and flags through the same parser without literal
  slash scanning.
  Proven malformed properties throw guest SyntaxError after the inherited observable
  constructor hooks.
  Literal parse errors precede guest execution, and invalid immediates fail Code verification.
  Use the inherited distinction between malformed, unsupported, administrative and
  invariant failures.
- Recognize `\p{…}` and `\P{…}` inside and outside bracket classes in Unicode mode.
  Parse exactly one UnicodePropertyValueExpression.
  A name before `=` is nonempty ASCII letters or underscore.
  A value, including a lone name or value, is nonempty ASCII letters, digits or underscore.
  Require a closing brace and the exact registered lone or paired spelling.
  Missing, extra or empty fields, Unicode escapes within property tokens, separators
  and whitespace, unknown aliases, binary name-value pairs and properties of strings
  are syntax errors where reached.
  Preserve ordinary syntactic and deferred/unchecked precedence outside this addition.
  Unit mode retains the incumbent strict escape rules.
  Prior validated flag errors take precedence over property parsing.
  A valid `v` flag still selects the existing unchecked UnicodeSetsMode path.
- A property escape is a set-valued operand for class grammar even if its actual set has
  zero or one member.
  A set operand in either range endpoint is rejected at the inherited endpoint check.
  Trailing literal dashes and escaped dashes retain their usual class grammar.
  Preserve the property token's exact spelling in the stored source and source projection.

## Raw operands and matching

Project one typed property identity and an inner complement bit per occurrence.
Use the same operand as a single-member class outside brackets and as a single ordered
member inside brackets.
Validate typed terms and keep outer bracket negation independent of the inner bit.
Qualify a property term and class member against the usual source quotas independently
of how many ranges or individual points the registered property contains.
Do not flatten into range terms, generate a complement range array, compile case closures,
or normalize away empty and full-domain property operands.

For a prepared character `x`, let `V` be the singleton `{x}` for `u` or the existing
Unicode 16 simple case equivalence list of `x` for `iu`.
For raw property membership `S`, accept a positive operand iff some member of `V` is in
`S`, and accept an inner-complement operand iff some member of `V` is outside `S`.
Visit class members in source order and take their union before applying outer
bracket negation once.
The property complement is over all Unicode code-point values, including surrogate values.
A consuming class reads a character before applying any set test.
Every successful positive or negated class advances exactly one prepared character.
This applies even to a universal set.
An empty set fails the consuming predicate, including at end of input, and does not
supply an empty match.

| Witness | Expected observation |
| --- | --- |
| Lowercase letter with input `a` | `\p{Ll}/u` matches and `\P{Ll}/u` fails. Under `iu`, both standalone escapes match because the equivalence list includes `a` and `A`. Under `iu`, both outer classes `[^\p{Ll}]` and `[^\P{Ll}]` fail on `a`. |
| Inner set in a union | `[\P{Ll}0]/iu` matches `a`. `[^\P{Ll}0]/iu` rejects it. Exercise a literal or built-in member before and after a property and preserve short-circuit order. |
| Full and empty properties | With `u` or `iu`, `\p{Any}` and `\P{sc=Hrkt}` each consume one available character. `\P{Any}` and `\p{sc=Hrkt}` fail. Test end of input, lone surrogates, intact supplementary pairs and unassigned values. |
| Script overrides | U+30FC matches `\p{sc=Common}` and `\p{scx=Hira}`, while `\p{sc=Hira}` fails. Validate U+105C0 under `sc=Todhri`. |

## Work, state and replay gates

Carry inherited trusted bounds through lexing, admission, projection and build using one
balance per existing trusted boundary, including the 16,777,216-event ceilings.
Preserve existing source, depth, term, capture, class-member, input and assertion/choice
quotas.
Charge decoding and accepted syntax consumption in the established order.
The successor frontend must specify a debit before alias resolution and its bounded
comparison work, including invalid complete tokens.
Pass borrowed spelling slices under source limits and bound alias probes independently
of token length and membership cardinality.
Validation and build each account for the typed operand once, in the inherited term and
member order.

Use the inherited class Read/Member/Variants/Candidate sequence for property matching.
Debit before each reached event.
With `i` clear there is one Candidate per consulted property member.
With `i` set invoke the existing case provider after Variants and test at most four
ordered candidates, stopping at the first satisfactory membership or nonmembership.
After Visit, a standalone property at end of input pays only Read.
On a present character, its single-member class pays at most three additional events
including Read in `u`, or seven in `iu`, before its continuation.
Each Candidate makes one bounded immutable provider query with the property-data
contract's interval probe ceiling.
Qualification must fix and verify the complete event order and exact first fuel stop
before enrolling a successor.
There is no range scan, platform Unicode query, or provider allocation on a match.
Preserve the eventual remaining balance and first failure on all equivalent warm/cold
paths, including exact and one-short budgets.
Administrative errors stop the entire operation and use inherited delivery rollback,
including earlier guest hooks, lastIndex writes, outputs and consumer effects.

Retain ordinary prepared UTF-16 boundaries, capture restoration in alternatives and
assertions, and full/capture projection into original UTF-16 units and `d` indices.
A property match consumes two original units for an intact supplementary pair and one
for a lone surrogate.
Exercise numbered captures and lookahead, including a zero-width full success with a
nonempty property capture.
For example, a numbered Deseret property capture in lookahead at boundary zero over a
Deseret pair yields full indices [0, 0] and capture indices [0, 2] under `du`.
Exercise backtracking into an alternate with a different captured property, and a
numeric backreference to a property capture.
Preserve input conversion, lastIndex Get and ToLength order, the non-stateful raw
lastIndex, and ordinary sticky/global attempt and failure resets.
A sticky ordinary failure has no next attempt.
A nonsticky global search tries the inherited eligible probes in order.
Successful stateful exec stores the end of the full match, including on zero-width success.
Custom exec continues through the inherited protocol.
The [open interior-surrogate start decision](../decisions/regexp-profile-roadmap.md)
remains a separate release gate.
Preserve the incumbent development handling for that path and avoid using interior
starts as evidence of completed result conformance.

Keep opcode framing, original source and flag records, lastIndex descriptors, and
the shared intrinsic graph under their inherited representation.
Property identities and compiled match state are transient, and no new guest-visible
property, persisted cache or checkpoint record is required by this proposal.
On reopen and typed handoff revalidate the original fields with the authenticated
originating profile wherever the ABI requires validation.
Retain the SQLite cold-open proof and changed-owner/read bounds.
Exercise dormant literal Code, original spelling, branded/callable alias identity,
object-valued lastIndex and observable coercion on a fresh SQLite process and through
typed transfer under base and consumer invocation paths.
Reject relabeling or malformed stored sources before state publication.
Retained profiles continue to select their exact old leaves, syntax classifications,
artifact and checkpoint bytes, matches and fuel.
Use genuine predecessor artifacts and stores as controls.

## Conformance and release gates

Qualify the property data, successor frontend and successor matcher independently
before wiring the production selector.
The integration suite must use normal source, Code, guest RegExp, checkpoint and transfer
entry points, with native rollback and exact event witnesses.
Compare same-profile warm and cold results and retained predecessor records.
Browser equivalence and enrollment require separate evidence.

Inventory the applicable original strict Test262 cases from the [pinned corpus](../sources.json),
including parse-negative literals, constructor runtime negatives, and positive matching
and ignore-case vectors.
Record exact path and variant, original bytes and hash, harness, expected phase and
observed disposition.
Run the original runner and harness with their normal candidate selector once it exists,
and compare retained-profile records to their baseline.
Classify harness failures, uncovered mechanisms, and body mismatches separately.
An own-method diagnostic is supplementary and cannot substitute for the original reports.
Audit `u`/ `iu` cases that mix properties with still unsupported features separately
and keep `v` and string-property cases outside the new coverage claim.
The existing [lookahead Test262 protocol](regexp-test262-lookahead-v2.md) supplies the
replay and classification procedure.

No guest selector can be qualified until exact source/verifier/constructor parity,
metered matching and projection, durable replay and predecessor retention have evidence.
The open interior-start result prevents treating those measurements as a release claim
for full Unicode-mode RegExp behavior.

## Verified inputs to guest integration

The [property library](../../gen/regexp-property-data/lock.json) has 435 distinct
property identities and 21,859 pooled ranges.
Its five public checks passed in native Rust and under WASI.
An additional optimized native sweep compared membership with a linear cursor through
the independently fingerprinted ranges for all 484,638,720 property/code-point pairs.
The [offline source verifier](../../tests/support/regexp-unicode-property-fingerprint.py)
reproduced the four alias digests and the four range digests.
The generated Rust table reproduced byte for byte from the pinned inputs.

The native profile 53 baseline for `regexp-unicode-properties-development` covers
585 strict variants. It passed 12 parse negatives before evaluating any harness.
The 443 positive variants and 130 other parse negatives returned unimplemented.

## Native integration observations

Profile 54 routes literal and constructor admission, stored-source verification and
execution through the qualified frontend and matcher.
Their 27 frontend and 34 matcher checks passed natively and under WASI.
A valid `\p{Ll}` with the Unicode flag required 21 credits to reconstruct, and its
invalid case variant `\p{ll}` returned a syntax error after 14.
In the [native consumer transfer fixture](../../tests/regexp_properties54_consumer_transfer.rs)
the stops at 1,914 and 1,915 credits discarded the attempted delivery and preserved
the previous checkpoint.
Replay at 2,099 credits published the expected ordered effects from the original input.
A separately produced profile 53 checkpoint retained its original 218-credit replay.

The [Test262 ledger](regexp-properties-test262.md) records the dispositions of 585
strict variants and the first observed blocker for each group of positive cases.

The [Chrome replay](../holes/evidence/regexp-properties54/browser-replay.md) exercised
the base and consumer tuples in fresh processes and transferred each in both directions
between SQLite and IndexedDB.
Base resumption exhausted 603 credits and succeeded at 604.
The consumer settlement exhausted 2,156 and succeeded at 2,157.
The native and browser runs observed the same ordered effects.
