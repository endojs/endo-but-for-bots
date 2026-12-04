---
id: regexp-scoped-modifiers
kind: registry
target: rust
depends: [regexp-pattern-extensions, regexp-modifier-prefix, regexp-frontend-modifiers-v4, regexp-matcher-modifiers-v4, script-regexp, regexp-test262]
affects: [REEXT-CONTROL-1]
---

# Scoped RegExp modifier integration

The [modifier prefix leaf](../nodes/regexp-modifier-prefix.md) supplies the opener
grammar, local early errors and the typed lexical flag update.
It can be built and checked independently of the complete pattern and execution
paths.
The [pinned opener grammar](../upstream/ecma262-regexp-modifier-grammar.md)
defines the modifier productions, and the
[pinned early errors](../upstream/ecma262-regexp-modifier-early-errors.md)
constrain their flag lists.
The [pinned compile rules](../upstream/ecma262-regexp-compile.md) compile each child
with the adjusted record at lines 37919–37932 and define the record update at
lines 38085–38108.
The add/remove operation changes only the three designated flags.
The Unicode and UnicodeSets fields and capture count are carried through.

## Native closure

The [successor matcher](../nodes/regexp-matcher-modifiers-v4.md) accepts one unary
scope term with the leaf's `Modifiers` operand.
Validate the scope tag and its single child as part of the ordinary prefix-tree
validation, counting the tag toward the term limit, captures in the child toward
the global capture limit, and references in the child in the ordinary postpass.
Cover missing children, trailing terms, field/structure errors ahead of deferred
selection and fuel at the scope tag and child.
Carry the parent's effective options into both children of binary terms, and through
captures, lookahead and repetitions.
At the scope tag, supply its immutable updated options only to its child.
Use iterative traversal and bounded storage under the existing tree quotas.
Annotate consuming and asserting operations with their effective options during build
so execution and failure continuations need no mutable scope state to restore.
The matcher pays the ordinary ValidateTerm, BuildTerm and Visit for the scope
tag, with no separate flag event or backtracking record for flag changes.
The matcher vectors specify exact traces and resource precedence for qualification.

Use the effective `i` at literals, class ranges and members, word predicates and
boundaries, property members and numeric backreference use sites.
A capture keeps its original input span across scope boundaries.
Use effective `m` at both anchors and effective `s` at dot.
All scope bodies retain the original input decoding and Unicode case mode.
Exercise continuations that exit a scope, retry an internal alternative, skip
an entire scoped branch, and enter a quantified scope more than once.
Preserve positive and negative lookahead behavior and capture clearing.

The [successor frontend](../nodes/regexp-frontend-modifiers-v4.md) projects the same scope operand.
Delegate only after the existing parser consumes `(?` at a group opener.
Map `Pattern` to the frontend pattern error and `Charge` to the callback's
existing error.
Advance the parser on each successful callback debit, using its normal offset
accounting, and avoid a second advance or debit when applying `body_start`.
Perform the inherited group depth check after the complete valid opener.
The opener contributes no capture.
Parse the full child and close as a quantifiable group atom, then retain one scope
tag in normalization and count it under the Emit and Project quotas.
Keep literal lexical goals and flag scanning, unchecked/deferred handling for
other syntax, and numeric-reference order.
Use one admission path for literal bodies and constructors with original UTF-16
input and flags.
The [property frontend](../nodes/regexp-frontend-properties-v3.md) and
[property matcher](../nodes/regexp-matcher-properties-v3.md) provide the predecessor
behavior and unchanged-syntax trace baselines.

## Guest qualification

Qualify one compatible frontend/matcher pair through the authenticated execution
profile and keep that selection across source admission, whole-program wire
verification, constructor conversion, exec reconstruction, changed-owner
publication, historical wake, and logical import.
Use the established [Script RegExp ABI](script-regexp.md) for observable source,
flag getters, lastIndex, capture projection, and errors.
Scoped flags do not change stored global flag text or global flag getters.
Choose the profile identity, checkpoint route and schedule in the separate guest
integration decision.
The native prefix leaf alone grants no guest admission or corpus promotion.

The [RegExp Test262 inventory](regexp-test262.md) pins the corpus at
`380d42b73e4b386bdd4364655ca130b03c3ba735`, tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The full native Script profile 63 report, SHA-256
`28e06c4cc8cd21d3e83230d0098796ec49e22cf7ae5c73507b1cc5833b60e040`,
records these strict original results.

| Scope | Originals | Passed | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: |
| `test/built-ins/RegExp/regexp-modifiers/` recursively | 70 | 0 | 0 | 70 |
| Feature tag `regexp-modifiers` | 230 | 83 | 77 | 70 |

Keep all originals and their harness metadata when rerunning the directory.
It includes positive drivers that check malformed inputs internally.
The wider tag includes files outside this directory and interactions with
other RegExp capabilities.
Record per-original outcomes, harness blockers and unsupported dependencies
without narrowing the upstream feature to the leaf.
Rerun the inherited strict RegExp and integration regression qualifications
before assigning support.

## Integration witnesses

Use core Pattern semantics with Annex B disabled.
Inputs below are raw pattern and input text, with `\n` denoting a line feed in
the input.
Calls are anchored at zero, and the result is a half-open span in input
code units or no match.

| Pattern | Flags | Input | Result |
| --- | --- | --- | --- |
| `(?i:a(?-i:b)c)d` | empty | `AbCd` | 0..4 |
| `(?i:a(?-i:b)c)d` | empty | `ABCd` | No match |
| `(?i:a(?-i:b)c)d` | empty | `AbCD` | No match |
| `(?s:..\|.)X` | empty | `\nX` | 0..2 after the longer alternative fails its continuation |
| `(?s:.){2}.` | empty | `\n\nx` | 0..3 |
| `(?m:^a$)\n$` | empty | `a\n` | 0..2 |
| `(?i:(k))(?-i:\1)` | `u` | `Kk` | No match |
| `(k)(?i:\1)\1` | `u` | `kKk` | 0..3 with capture 0..1 |
| `(?i:\b\w)(?-i:\B)` | `u` | `K` | 0..1 |
| `(?i:\P{Ll})(?-i:\p{Lu})` | `u` | `aA` | 0..2 |
| `(?=(?i:a))a` | empty | `A` | No match |

Error and metering witnesses for the native successors include the following.

- `(?i-ix:)` consumes `(?i-i` then faults on `x` without charging it.
  `(?i-i:)` reaches its Pattern result only after paying for its colon.
  For the latter, with no flags the body has seven Decode events and six
  Consume events before Pattern, with no Emit.
  Budget 12 fails before the colon's Consume, and budget 13 yields Pattern.
- `(?i:` completes the opener but fails the full body parse.
  `(?i:(?=a))?` is a quantified atom.
  `\1(?i:)` completes its grammar and then fails numeric reference validation.
- With sufficient allocations, a direct matcher tree with a single scope tag
  and no child yields InvalidProgram after one ValidateTerm.
  With one Empty child, compilation pays two ValidateTerm and two BuildTerm.
  Attempt on empty input pays Start, Visit for the scope, Visit for Empty and
  Accept, producing 0..0.
  Check each shorter fuel budget and compare the trace prefix with the
  sufficient-fuel run.
