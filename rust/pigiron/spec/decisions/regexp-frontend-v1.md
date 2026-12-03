---
id: regexp-frontend-v1
kind: decision
target: rust
status: convention
affects: [REFRONT-GOAL-1, REFRONT-LEX-1, REFRONT-FLAGS-1, REFRONT-PATTERN-1, REFRONT-ESCAPE-1, REFRONT-CLASS-1, REFRONT-CONTROL-1, REFRONT-UNCHECKED-1, REFRONT-DECIMAL-1, REFRONT-NORMAL-1, REFRONT-PROJECT-1, REFRONT-WORK-1, REFRONT-LIMIT-1, REPROFILE-LITERAL-1]
sources: [upstream:ecma262-regexp-literal-lex, upstream:ecma262-regexp-literal, upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-construction]
---

# Restrict native RegExp admission at the source-to-matcher boundary

## Decision

Use one shared counted-UTF-16 frontend after two distinct entry paths.
For a literal, the parser applies the input-element goal and passes the
exact lexical body and flags through admission during AOT parsing, even in a
never-taken branch. The goal-aware integration replaces or changes the
current eager goal-free token stream at this boundary. No runtime
guest value or coercion is involved in validating a literal.
The ingress budget covers projection from the admitted terms and
compilation during AOT to certify the matcher's program limits. Guest evaluation later creates fresh instances.
The Code registry must define which verified source and flags persist and
where deterministic reconstruction or verification is charged.

For a dynamic constructor call, existing object rules select the pattern
and flags values and perform their observable conversions in order.
Undefined supplies the empty string where RegExpInitialize requires it.
The frontend sees only the two resulting counted strings. If admission
succeeds, the caller projects it using the frontend meter. The caller
settles the frontend debit against the guest balance on every outcome.
On success, the caller initializes the matcher meter with the remaining
balance and settles matcher work against that same balance on return. A dynamic string
can contain raw slash, line breaks, NUL and lone surrogates, and can be
empty. Saving through UTF-8 or routing it through the literal scanner
would change the admitted language.

Admitted owns term records and stable class member storage. The Project
event prepays each borrowed term before inspecting its fields or reserving
space in the projection. Callers keep Admitted alive while consuming the
projected vector. The matcher produces a program with owned data
before the caller releases the vector and Admitted. Projection pays per
tag, and matcher validation and build account for reading class members.
AOT compilation and verified rehydration apply the same order from their
ingress balance.

The frontend exposes strict lexical, flags and pattern failures separately
from unsupported and resource outcomes. A genuinely deferred pattern has
passed grammar and early errors in the checked subset. An unchecked pattern
has reached a grammar branch whose validation remains unresolved. A
complete frontend must discharge those obligations before either reporting
syntax success or mapping a proven invalid pattern to SyntaxError.
The Script integration must reject both unavailable categories as
unsupported during AOT. Dynamic construction must route both through the
guest profile's policy for unavailable functionality and never translate
either category into a claimed ECMAScript SyntaxError. Construction cannot
publish an instance or matcher for either outcome. Resource outcomes
follow native work exhaustion and rollback policy. The guest exception or
host admission status for unavailable dynamic functionality belongs to the
integrating profile.

The references are the pinned 16th-edition
[lexical goals](https://262.ecma-international.org/16.0/index.html#sec-ecmascript-language-lexical-grammar),
[literal grammar](https://262.ecma-international.org/16.0/index.html#sec-literals-regular-expression-literals),
[pattern grammar](https://262.ecma-international.org/16.0/index.html#sec-patterns),
[early errors](https://262.ecma-international.org/16.0/index.html#sec-patterns-static-semantics-early-errors),
[RegExpInitialize](https://262.ecma-international.org/16.0/index.html#sec-regexpinitialize),
and [ParsePattern](https://262.ecma-international.org/16.0/index.html#sec-parsepattern).
The checked grammar omits [Annex B RegExp amendments](https://262.ecma-international.org/16.0/index.html#sec-regular-expressions).

## Alternatives

A scanner that dispatches slash based on only the preceding token confuses
a control-head close parenthesis with an expression close parenthesis.
A classifier based on the presence of unsupported text confuses escapes
and character-class contents with grammar constructs.
Treating every unsupported introducer as a syntax error also rejects
valid patterns with the wrong completion, even in cases the scanner can
delimit reliably. Requiring complete validation of every unsupported
feature in this increment couples the frontend to the remaining Unicode
property sources and Unicode sets semantics.

## Independent qualification

Compare vectors directly with the pinned productions, especially literal
token extent, flags, bounded decimal comparisons and mode-specific escape
formation. Use separately maintained expected frontend event arrays and
test every budget prefix for short rows. Compile and prepare the explicit
three-term sequence and disjunction trees with a separate meter before
checking their attempt traces. The left-associated trees have observably
different execution debits from right-associated trees. Include scanner
inputs at the source quota, deeply nested groups, a 65th output capture, and a 1025th
term or member. Include a long leading-zero quantifier with a small
value, equally long out-of-order bounds, and an oversized decimal
reference disqualified by final capture count. Check that no result
borrows caller storage, including compilation after the original UTF-16
buffers are dropped. Exercise projection at zero, one-short and full
fuel, plus compilation with the remaining shared balance. Include a class
to make any extra per-member projection work visible in the trace.

On a separate ECMAScript implementation, run matching witnesses in u
mode for forward references, paired four-digit escapes, distinct brace
escapes, reversed bounds and class escape endpoint errors. Compare only
checked standard-language outcomes. Node and browser RegExp engines
can accept Annex B syntax and are unsuitable as a blanket oracle for
Unit mode. Localized modifier and duplicate-name acceptance may also
differ with engine versions. The pinned spec is authoritative for the
classification and exact grammar. No host RegExp participates in native
frontend code or is used as an AOT oracle. This independent probe uses only
Unicode-mode rows and ran with Node v22.23.4.

~~~sh
node --input-type=module <<'JS'
import { strict as assert } from 'node:assert';

for (const [source, input, expected] of [
  [String.raw`\1(a)`, 'a', true],
  [String.raw`\uD83D\uDE00`, '😀', true],
  [String.raw`\u{D83D}\uDE00`, '😀', false],
  ['[a-b-c]', '-', true],
  ['[--a]', 'Z', true],
]) {
  assert.equal(new RegExp(source, 'u').test(input), expected);
}
for (const source of [
  String.raw`[a-\d]`,
  '[z-a]',
  'a{999999999999999999999,0001}',
  '(?=a)*',
]) {
  assert.throws(() => new RegExp(source, 'u'), SyntaxError);
}
JS
~~~

## Open questions

- Named syntax requires complete RegExpIdentifierName validation,
  RegExp Unicode escapes in names even in Unit mode, identifier start
  data, exact decoded name equality, GroupSpecifiersThatMatch, and the
  duplicate-name MightBothParticipate early error across disjunctions.
  Syntax that traverses an unchecked branch still needs whole-pattern
  validation and capture counting.
- Property escapes require the exact case-sensitive ES tables and
  Unicode 16 value and alias data, plus mode and complement checks for
  properties of strings. Successful syntax validation will still leave
  property matching and data provenance requirements.
- UnicodeSetsMode requires the full nested class grammar including
  operand and operator restrictions, reserved punctuators, ClassSetRange
  endpoints, ClassStringDisjunction and all MayContainStrings checks
  for negated sets and property escapes. The lexer already specifies
  the shared literal boundary irrespective of later v.
- The integrating registry must bind the ID_Continue provider to the
  existing pinned source, choose AOT and dynamic budgets, assign literal
  goal integration, charge combined frontend and matcher work, choose a guest-facing unsupported
  outcome, and bind the exact Code, heap and intrinsic tuple before
  profile qualification. The .source and .flags getters and original
  source restoration belong to the guest integration.
- Successful matches starting from a guest UTF-16 offset within a
  surrogate pair remain pending in the profile roadmap.
