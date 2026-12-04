---
id: regexp-frontend-modifiers-v4
kind: behaviour
target: rust
world: closed
prefix: REFSCOPE
depends: [regexp-frontend-properties-v3, regexp-matcher-properties-v3, regexp-matcher-modifiers-v4, regexp-modifier-prefix, regexp-property-data]
sources: [upstream:ecma262-regexp-literal-lex, upstream:ecma262-regexp-literal, upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-construction, upstream:ecma262-regexp-modifier-grammar, upstream:ecma262-regexp-modifier-early-errors]
---

# Native RegExp frontend with scoped modifiers

## Contract

The safe Rust library `pigiron-regexp-frontend-modifiers-v4` scans literal
boundaries and admits counted UTF-16 into the scoped matcher tree.
Use the canonical featureless manifest from
`rust-manifest regexp-frontend-modifiers-v4` and forbid unsafe code at the
library and check crate roots.
The property frontend dependency supplies the differential checks.
The direct v3 property matcher dependency lets those checks name the terms returned
by the v3 frontend and compare their variants, operands, and class members with v4.

~~~rust
use pigiron_regexp_matcher_modifiers_v4 as matcher;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Units { pub start: u32, pub end: u32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Literal { pub body: Units, pub flags: Units, pub end: u32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slash { Comment, Division { end: u32 }, Literal(Literal) }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal { Div, RegExp }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unchecked { NamedCapture, NamedReference, UnicodeSets }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource { Fuel, Source, Depth, Program, Allocation }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Boundary, Lexical, Flags, Pattern,
    Unchecked(Unchecked), Deferred(matcher::Feature),
    Resource(Resource),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event { Lex, Flag, Decode, Consume, CompareDigit, CheckReference, ResolveProperty, Emit, Project }
pub struct Meter<'a> { /* private */ }
pub struct Admitted { /* private */ }

pub trait IdentifierContinue16 {
    fn id_continue(&self, cp: u32) -> bool;
}
impl<'a> Meter<'a> {
    pub fn new(fuel: u64, trace: Option<&'a mut [Event]>) -> Self;
    pub fn spent(&self) -> u64;
    pub fn remaining(&self) -> u64;
}
impl Admitted {
    pub fn flags(&self) -> u8;
    pub fn options(&self) -> matcher::Options;
    pub fn capture_count(&self) -> u32;
    pub fn terms<'a>(&'a self, meter: &mut Meter<'_>)
        -> Result<Vec<matcher::Term<'a>>, Error>;
}
pub fn scan_slash(
    source: &[u16], goal: Goal, ids: &dyn IdentifierContinue16,
    meter: &mut Meter<'_>,
) -> Result<Slash, Error>;
pub fn admit(
    body: &[u16], flags: &[u16], ids: &dyn IdentifierContinue16,
    meter: &mut Meter<'_>,
) -> Result<Admitted, Error>;
~~~

The types declared here belong to the successor frontend.
The matcher supplies the class-member, term, feature and options types.
The [property frontend](regexp-frontend-properties-v3.md) supplies the
predecessor contract.
`Admitted` owns its normalized
terms and class members and borrows neither source nor identifier data.
The caller retains the exact source and flag slices when needed. Offsets are
half-open UTF-16 code-unit coordinates relative to the supplied slice.
The trusted provider implements exact Unicode 16.0 `ID_Continue` from the
[`DerivedCoreProperties.txt` pin](../registries/strict-parse-slice.md)
with total deterministic bounded work per call.
It returns false for out-of-domain values and surrogate code points.
A caller uses the same provider identity for both operations.
XID_Continue, Rust identifier syntax and host locale predicates do not
implement this interface.

## Requirements

- **REFSCOPE-GOAL-1** — Call `scan_slash` on the suffix starting at a slash.
  At a missing or non-slash first unit, return Boundary without events.
  A prefix `//` or `/*` returns Comment without events and without consuming
  source. The caller lexes or rejects the comment under ordinary rules.
  Div selects `/=` when the next unit is `=`, otherwise `/`, paying Lex for
  each consumed unit. RegExp scans a literal even if its first body unit
  is `=`. Map InputElementDiv and InputElementTemplateTail to Div.
  Map InputElementHashbangOrRegExp, InputElementRegExp and
  InputElementRegExpOrTemplateTail to RegExp. The caller handles the
  hashbang, trivia, template tails and other tokens. In Script, the parser
  selects the grammar goal at the token boundary, including ASI and
  restricted productions. Buffering or lookahead must respect that goal.
  Predecessor-token heuristics and rescanning after a failed division parse
  do not determine a goal.
- **REFSCOPE-LEX-1** — In RegExp goal pay Lex for the opening delimiter. Scan
  from the next source code point using raw UTF-16 decoding, pairing an
  adjacent lead and trail. A lone surrogate remains one code point.
  Require a nonempty body with no initial unescaped `*`. Reject LF, CR,
  U+2028 and U+2029 anywhere in the body, including after backslash and
  inside brackets. Outside escapes, `[` opens a lexical class outside
  a class, `]` closes one inside a class, and an unescaped slash outside
  a class closes the body. Inside a lexical class a second `[` is ordinary
  text, even when the suffix later has flag v. A backslash requires and
  consumes one subsequent non-terminator code point without applying its
  bracket or slash meaning. EOF before closure or after a pending backslash
  is Lexical. Pay Lex before consuming each accepted source code point,
  including escape constituents and closing slash, once per code point.
  A rejecting lookahead and EOF cost no Lex. After the closing slash
  consume maximal raw IdentifierPartChar, which is `$` or Unicode
  ID_Continue. Pay Lex for each accepted code point. Backslash stops the
  flag scan. Preserve the property frontend's identifier callback
  order, including the rejecting flag lookahead and any query preceding
  a failed Lex debit. Return the exact body and flag spans of the longest lexical
  token under RegExp goal. A successful scan certifies this extent only.
  Admission checks the flag letters and the pattern grammar separately.
  Callers use the exact returned body and flags spans with `admit`.
  Constructor callers use the same `admit` with their original UTF-16
  body and flags. Neither path supplies a synthetic opener or rewrites
  source spelling.
- **REFSCOPE-FLAGS-1** — At entry to `admit`, reject lengths over 1,048,576
  units in either slice as Resource(Source) before events. Visit flags in
  original order, one Flag per unit before testing it. Empty flags select
  Unit with every flag clear and pay zero Flag events. The only valid units
  are ASCII `d g i m s u v y`, with bit numbers 0 to 7 in that order.
  Invalid units, duplicates and a second member of the u/v pair are Flags.
  After all flags pass, v yields Unchecked(UnicodeSets), with no claim
  about the body. The remaining options map u to Unicode and its absence
  to Unit, with i, m and s mapped directly. d, g and y remain caller metadata.
- **REFSCOPE-PATTERN-1** — Prepare the body after flags pass, paying Decode
  once per resulting code point before producing it. Unit mode treats
  each u16 as a separate code point. Unicode mode pairs only raw adjacent
  lead and trail units. Use the pinned core Pattern grammar with
  NamedCaptureGroups enabled in both modes and UnicodeSetsMode disabled.
  No Annex B amendments apply. Parse empty alternatives, ordered
  disjunction and concatenation, captures, noncapturing groups, literal
  atoms, dot, asserting ^, $, \b, \B, and quantifiers on atoms, including
  optional lazy suffix. Consume at most one lazy suffix after its quantifier.
  Reject a subsequent quantifier at lookahead. Empty groups and constructor
  patterns are allowed.
  Raw slash and line terminators are PatternCharacter outside
  classes in a dynamically supplied pattern. Their acceptance does not
  change the literal scanner. An unescaped core SyntaxCharacter must
  appear in a grammar production. Misplaced or malformed quantifiers,
  unmatched delimiters, and quantifiers on assertions are Pattern.
  Direct lookahead quantification is invalid in both modes.
  A capturing or noncapturing group enclosing an assertion is an atom and
  can be quantified. The distinction is made before stripping group tags.
  Map dot to Dot, ^ to Begin, $ to End, and the asserting \b and \B
  to WordBoundary with negate false and true, respectively.
  Map *, + and ? to Repeat bounds (0,None), (1,None) and (0,Some(1)),
  respectively. A brace quantifier uses its parsed minimum and optional
  maximum, with a single bound supplying both. A lazy suffix sets lazy
  to true. All other repeats set lazy to false.
- **REFSCOPE-ESCAPE-1** — In both modes parse \f, \n, \r, \t, \v, \c followed
  by an ASCII letter (letter value modulo 32), \0 with no following
  decimal digit, \x followed by exactly two hex digits, and \u followed
  by exactly four hex digits. All decimal and hexadecimal digits in these
  productions are ASCII. The four digits in Unit form one unit.
  In Unicode parse \u{CodePoint} with one or more hex digits, no separator,
  and exact value at most 0x10FFFF. Surrogate values are allowed.
  In Unicode only, a four-digit lead-surrogate escape immediately followed
  by a four-digit trail-surrogate escape forms one code point according to
  RegExpUnicodeEscapeSequence. Do not combine raw and escaped pieces or
  brace escapes with adjacent escapes.
  For a pair high in D800..DBFF and low in DC00..DFFF, the value is
  0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00). A lone surrogate
  is a literal in either mode and is outside the provider's identifier
  repertoire. In Unicode an identity escape
  admits a SyntaxCharacter or slash, with class-specific \- also admitted.
  In Unit an identity escape admits a code point outside Unicode
  ID_Continue, including slash and literal dash. The special escapes take
  precedence. Unknown escape letters and malformed intended escapes
  become Pattern when no production applies. In particular, Unit \p
  and \P are Pattern, and \k outside a class requires a GroupName.
  Unit permits an identity escape for a line terminator in a constructor
  pattern if that code point is outside ID_Continue.
  Preserve the property frontend's identifier query order during
  admission, including any query needed to dispatch an identity escape
  before deciding whether to consume its marker.
- **REFSCOPE-CLASS-1** — In a non-v class, the leading unescaped ^ sets
  the complement bit, the first unescaped ] closes it, and raw [ is
  ordinary. Empty and complemented-empty classes are valid.
  Emit singleton ranges for character atoms, including \b as U+0008
  inside a class and raw slash. Neither \B nor a nonzero decimal escape
  is a ClassEscape. Map d, w and s to matching sets, and D, W and S
  to complemented members, inside or outside a class. For a class range
  consume its start atom, raw separator dash, and end atom in order.
  Treat a raw dash immediately before ] as a standalone character instead
  of a separator. To select a range after consuming an atom, require a raw
  dash followed by a code point other than a closing bracket. EOF in a
  class is Pattern.
  A raw dash atom is eligible as the start of a range only at the beginning
  of ClassContents. After a singleton remain in the no-dash continuation
  and after a range restart ClassContents. An escaped dash is eligible as
  a character endpoint in either continuation. After consuming the
  complete end atom, immediately reject a set endpoint or reversed
  endpoints with Pattern, before consuming any further class text or the
  closing bracket. These tests use decoded character values before case
  canonicalization. Visit members in source order, without deduplication.
- **REFSCOPE-CONTROL-1** — Recognize `(?=` and `(?!` as positive and
  negative lookahead assertions and `(?<=` and `(?<!` as deferred
  lookbehind assertions. Consume the full opener and parse the child
  disjunction through the required closing parenthesis, in the current mode.
  An empty child becomes Empty. On close, treat the production as an
  assertion for quantifier lookahead, including `{` regardless of suffix.
  Lookbehind records Feature::Lookaround at its opening parenthesis.
  Neither polarity of lookahead records a deferral.
  Dispatch `(?:` as the ordinary noncapturing group.
  If the next code point fails a required opener test, return Pattern at that test.
- **REFSCOPE-OPENER-1** — Immediately after consuming `(?` at a group
  opener, call the [modifier prefix](regexp-modifier-prefix.md) on the
  existing decoded suffix beginning at the parser's current code point.
  On `Ok(None)`, continue ordinary group-suffix dispatch at the same
  cursor with no debit for the declined call.
  In particular an initial `:` uses the ordinary noncapturing production.
  Dispatch is limited to this position in the grammar. A parenthesis in
  a class or an escaped parenthesis cannot initiate this operation.
  On `Some(prefix)`, retain the exact opaque `prefix.modifiers` for
  the group, apply the ordinary depth check at this complete opener and
  parse its child disjunction through the required closing parenthesis.
  The Scope record has the lexical operand without combining it with
  inherited flags. A successfully closed scope is an atom, including if its child is
  empty or consists only of assertions. It can take a quantifier.
  Scope flags leave root options and decoding intact.
- **REFSCOPE-CURSOR-1** — Each prefix callback invokes the parser's ordinary
  Consume action at its current offset. Debit before advancing and advance
  the shared parser cursor and the corresponding UTF-16 coordinate once
  per successful callback. A failed debit leaves that constituent
  unconsumed and propagates the same frontend error through `Charge(e)`.
  The initial suffix index plus `body_start` is the cursor already reached
  on success. Use that boundary with no second advancement, scan or debit.
  `Pattern` maps to frontend Pattern at the point returned by the leaf.
  A mismatching delimiter is left unconsumed. A present colon takes its
  Consume before the list early errors. List early errors precede the
  completed-opener depth check. If the callback fails first, its error
  precedes both. No group frame, capture count change or output occurs
  from a rejected modifier opener.
- **REFSCOPE-REFERENCE-1** — A capturing opener without `?` contributes
  one capture when its frame is opened. Count from one in source opening
  parenthesis order, including captures in either assertion polarity,
  lookbehind, modifier groups, all alternatives and repeated bodies.
  Count each syntactic capture once. Other openers contribute none.
  The count is exact to the source quota. The core early-error threshold
  of 2^32 - 1 captures cannot be reached under that quota.
  At an escape outside a class, a marker `1` through `9` begins a
  DecimalEscape. Consume the maximal run of ASCII decimal digits and
  record one pending reference in encounter order, anchored at the
  backslash. The escape is an atom and can take a quantifier. No octal
  or non-octal decimal escape fallback applies.
  Only after complete grammar validation, visit the recorded references
  in source order. Pay CheckReference before each check. Compare its
  exact value to the total capture count as in REFSCOPE-DECIMAL-1. Stop
  at the first out-of-range reference with Pattern. On success, lower
  the reference to Backreference with zero-based slot equal to its
  value minus one. Forward, self and backward references use this same
  rule. A reference's target may lie in an unrelated branch or a
  syntactically checked deferred construct. The effect of a slot being
  undefined during execution is governed by the successor matcher reference rule.
  In a class a marker `1` through `9` after a backslash yields Pattern
  without consuming the digit, even if a target capture exists.
  In either context `\0` yields literal zero only when no ASCII decimal
  digit follows it. Following ASCII digits yield Pattern after consuming
  `0` and before consuming that next digit.
- **REFSCOPE-UNCHECKED-1** — Beyond v, stop at the first recognized unchecked
  introducer encountered by the grammar. Consume its introducer before
  returning Unchecked: `(?<` in atom position excluding `(?<=` and
  `(?<!` and `\k<` in atom position. No body following the introducer is
  inspected by grammar parsing in this version. `(?<` at EOF is therefore
  Unchecked. `\k` without `<` is Pattern. A recognized Unchecked result
  claims neither full-pattern validity nor invalidity. Raw lexical
  failures and flag errors are still determined before these branches.
- **REFSCOPE-TOKEN-1** — In Unicode mode, consume a p or P marker after
  the backslash and require an opening brace in class or atom position.
  Consume the longest nonempty run of ASCII letters, digits and
  underscores. Track whether that run has a digit as it is consumed.
  If an equals sign follows, the first run must contain no digit.
  Consume the equals sign and then the longest nonempty run of ASCII
  letters, digits and underscores. Require the closing brace immediately
  after the lone run or second run. A missing run or delimiter and a digit
  in a name before an equals sign yield Pattern before consuming the
  unexpected code point, if any. Pass the original UTF-16 spelling slice
  or pair of slices to the property data resolver. Its exact aliases
  determine the identity, and failure to resolve yields Pattern.
  Keep all strict unit-mode identity rules and flag precedence.
- **REFSCOPE-OPERAND-1** — The result of a valid property escape is one
  ClassMember::Property with its resolved PropertyId and negate true
  exactly for uppercase P. Outside brackets emit one nonnegated Class
  containing that member. In brackets store the member in source order
  with outer bracket negation independent. Treat the member as a set at
  the ordinary range-endpoint check. Trailing and escaped literal dashes
  retain ordinary class parsing. Preserve source offsets and spelling by
  leaving the caller's original body unchanged. Emit, limit and project
  this term and member as for any other class, independently of its
  membership cardinality. No normalization inspects the property set.
- **REFSCOPE-ALIAS-WORK-1** — After Consume of the closing brace for a
  structurally complete property token, pay exactly one ResolveProperty
  before calling the resolver. This also applies to unknown aliases and
  syntactically valid but unsupported pairs. Malformed token syntax
  stops without ResolveProperty. If its debit fails, do not resolve or
  classify the token. Track UTF-16 offsets during ordinary Consume with
  bounded work per code point. Borrow spelling slices of the existing
  source for the resolution call and perform no extra scan or allocation
  for alias comparison. The [property data contract](regexp-property-data.md) limits resolution
  to at most two binary searches and ten comparisons per search, with
  at most 28 UTF-16 units per comparison after length handling. Reject
  overlength slices before inspecting their spelling in the resolver.
  This lookup work is independent of raw token length and set size.
- **REFSCOPE-DECIMAL-1** — Consume the maximal run of ASCII digits at each
  quantifier bound, rejecting a missing required bound or delimiter,
  and permitting leading zeroes. Represent arbitrary values as an
  empty span for zero or a retained significant-digit span within
  the prepared source. Validation compares significant lengths, then
  equal-length significant digits left to right through the first
  difference. Apply this after consuming the closing brace and before
  consuming a lazy suffix. Any reversed bounds yield Pattern including
  bounds beyond machine word width. A singleton bound needs no
  comparison with itself, and an absent maximum means infinity.
  Compare numeric references against the full capture count by the same
  method, using its ordinary ASCII decimal representation with zero
  represented by an empty significant span. Unequal significant lengths
  settle the comparison with no CompareDigit. Each digit pair, including
  the first unequal pair, costs one CompareDigit. No digit run is
  rescanned to convert a slot. During the Consume digit run, retain a
  numeric value saturated at 1,048,577 for later conversion. On a
  successful exact comparison this value is unsaturated because the
  final capture count is at most 1,048,576. Only after integer
  syntax and ordering succeed, classify an otherwise valid quantifier
  as Deferred(RepeatBound) when either finite value exceeds 65535.
  Determine this threshold by accumulating a saturated value capped at
  65536 during the digit run. Apply an analogous saturating accumulation
  capped at 0x110000 to detect out-of-range brace hex escapes.
  Consume the maximal hex digit run, then check the CodePoint value before
  consuming the closing brace. An empty run or a value above 0x10FFFF
  yields Pattern without consuming the closing brace. Saturated
  values never stand in for the exact integer when determining ordering.
- **REFSCOPE-NORMAL-1** — Resolve concrete grammar failures as encountered.
  Range endpoint checks, bound ordering and modifier-list checks run at
  their specified local actions. A failed local check takes precedence
  over an unchecked introducer later in the source. Decimal target
  eligibility is the whole-body check in REFSCOPE-REFERENCE-1.
  A recognized unchecked introducer terminates grammar traversal after
  its specified Consume events. This happens before reference checks,
  deferral selection and output limits, even if an earlier pending
  reference would fail or an earlier deferral was recorded.
  A complete body must pass the numeric reference postpass before
  selecting the earliest remaining deferral by introducer offset.
  Introducers are the opening parenthesis for lookbehind and the opening
  brace of the out-of-profile quantifier. Supported lookahead, valid
  numeric references and modifier groups contribute no deferral.
  A selected deferral produces no Emit.
  Successful normalization uses the successor matcher tree tags and
  strips noncapturing groups. Collect the immediate terms and alternatives of each
  disjunction in source-ordered lists, then encode each list as a
  left-associated binary tree. A nested disjunction defines its own
  lists, including when its noncapturing group is stripped. A singleton
  list introduces no tag and an empty alternative gets Empty.
  A quantified atom gets Repeat before its child. Captures get Capture
  before their child and therefore keep left-parenthesis numbering.
  Positive lookahead gets LookAhead { negate: false } before its child,
  and negative lookahead gets LookAhead { negate: true } before its child.
  A recognized modifier atom contributes one unary Scope containing the
  validated modifier operand before its child, even if its update is
  redundant with inherited flags. Backreference is a leaf. A Repeat may
  have LookAhead as its immediate child when a noncapturing wrapper was stripped, or Capture as its
  immediate child when a capturing wrapper was retained.
  A standalone class escape gets a nonnegated Class with one member.
  No canonicalization or optimization alters the output. Admit stores
  owned term records and immutable owned class members. No admitted tree
  contains a Deferred term.
- **REFSCOPE-PROJECT-1** — On each call to terms, project the normalized
  tags in prefix order into a caller-owned vector. Before reserving
  capacity, reading a tag's fields, or borrowing its class members for
  that tag, pay one Project. Reserve fallibly as needed to append that
  tag, within the existing bound of 1024 terms. A class borrows its
  complete stable member slice from Admitted without traversing or
  copying the members. Each tag takes bounded logical work, and
  reservations and teardown add no events. With zero fuel, the
  nonempty normalized tree reaches Resource(Fuel) before allocating
  or accessing the first tag. No additional work scales with the tree
  before this debit. Allocation failure after a Project is
  Resource(Allocation). An error discards the partial vector.
  The caller keeps Admitted alive through matcher::compile, which
  receives the borrowed projection and options and builds an owned
  Program under the separate matcher meter. The caller handles
  matcher errors and may release projection and Admitted once compile
  returns. Frontend and matcher meters are distinct.
- **REFSCOPE-WORK-1** — Frontend events cost one before their associated
  actions. A new meter starts with spent zero and remaining equal to
  its fuel, leaving the trace buffer untouched. Each successful debit
  increases spent and decreases remaining by one and stores its event
  at the previous spent index if that index is in the trace buffer.
  At zero remaining the next debit fails as Resource(Fuel), without
  modifying counters or trace or performing the associated action.
  Counts and trace positions are cumulative across scanner, admission
  and projection calls using that meter. Exhausting trace space leaves
  charging and outcomes intact.
  After Decode completes, pay Consume once before advancing over a
  pattern code point. Use predictive dispatch with bounded lookahead,
  without trial parsing or reparsing. Successful productions consume
  their constituents in increasing offset order, including escapes and
  delimiters. At a required symbol test, a mismatching next code point
  is not consumed. EOF is never consumed. At an escape, consume the
  backslash, then dispatch on the next code point. A recognized escape
  consumes its marker before reading its remaining required payload.
  An invalid identity escape consumes only the backslash. Consume a
  recognized zero escape marker before testing for a following digit.
  Outside a class, consume k before requiring the < of its named reference.
  In Unicode CharacterClassEscape position, consume p or P before requiring
  the opening brace. Testing for a trailing four-digit surrogate escape is bounded
  lookahead and leaves any unmatched subsequent escape for separate
  parsing. At a group, consume ( and then ? if present before selecting
  the suffix. Reject a misplaced quantifier or unmatched closing delimiter
  without consuming it. After an assertion, reject a quantifier without
  consuming it. At EOF no trailing event is due.
  Pay CompareDigit before each paired significant-digit inspection in
  comparisons under REFSCOPE-DECIMAL-1. Use CheckReference before each
  post-parse numeric-reference check. No further source or tree walk is
  needed to find pending references. A CheckReference pays for bounded
  descriptor work and length comparison. CompareDigit pays separately
  for digit-pair reads. Pay Emit before visiting each output term and
  each class member in matcher validation order.
  Syntax operations that take more than bounded work require these events.
  In particular, no repeated subtrees, rescanning long digits or repeated
  flattening of nested groups. Failed calls return no partial token or
  admitted result. Fuel, capacity, resource and syntax errors are
  returned at their designated action, before later work.
- **REFSCOPE-LIMIT-1** — In scanner operations permit at most 1,048,576
  consumed units total, including delimiters and flags, excluding following
  source. Check before the Lex that would cross that cap. Within
  admission permit depth 256 of open groups, including noncapturing,
  asserting and modifier groups. Test after consuming a recognized
  opener before creating the frame. Use iterative parsing with storage
  linear in consumed input and output. Cap normalized output at 1024
  terms, 64 captures and 1024 members in a class, inclusive. Check
  before writing the item that would exceed its limit, after its Emit.
  These output limits apply only after syntax and references pass and
  deferral selection finds none. Count Capture tags in the Emit traversal,
  and check the capture and term caps after the triggering Emit before
  writing that Capture. Every Scope counts as one term under Emit and
  Project. Only Capture counts toward the capture limit. Ordinary
  noncapturing groups are stripped, but still count toward group depth,
  as do both assertion polarities, lookbehind and scopes. A successful
  result exposes the full proven count as capture_count(). Allocations
  must be fallible, bounded by these quotas and
  performed after the initiating event. An allocation failure ends
  the operation without retry. A resource failure makes no syntax claim.

## Vectors

In the tables, a backslash denotes one raw backslash. `<NUL>` is one
U+0000 code unit, and – denotes an empty flags field or event tail.
`S(text)` is Scope with the operand obtained from the named lists and
`L(x)` is Literal. `C` is Capture, `B(n)` is Backreference with slot n,
`Y` and `N` are positive and negative LookAhead, and
`R(min,max,lazy)` is Repeat. A tree is in prefix order followed by its
capture count. Class singleton members are nonnegated equal-endpoint
ranges in the stated order. A standalone positive property class has
both its outer and member negate bits clear.

Start with one Flag per supplied flag, then the listed Decode and
Consume runs in that order, then the tail. K is CheckReference, D is
CompareDigit, E is Emit, @ is ResolveProperty, and lowercase c is one
Consume. Every fresh fuel budget below the length of this trace gives
Resource(Fuel) with exactly its paid prefix. The full budget and a
surplus budget yield the stated result and complete trace, assuming
allocations succeed. Compare absent, empty, truncated and oversized
trace buffers. Verify the full projected prefix and the capture count
on success. For every projection use a fresh meter at all budgets
from zero through its term count. Expect Resource(Fuel) for every
shorter budget and one Project per term, including Scope, for success.
Repeating projection of the same artifact produces the same terms and
Project trace. Projection of a class borrows its members without one
Project per member.

| ID | Constructor body | Flags | Decode | Consume | Tail | Outcome | Requirements |
| --- | --- | --- | ---: | ---: | --- | --- | --- |
| V1 | `(?i-:)` | – | 6 | 6 | EE | [S(i-), Empty], 0 | REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1, REFSCOPE-NORMAL-1, REFSCOPE-PROJECT-1 |
| V2 | `(?i:(?i:))` | – | 10 | 10 | EEE | [S(i), S(i), Empty], 0 | REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1, REFSCOPE-NORMAL-1 |
| V3 | `(a)(?i:\1)` | – | 10 | 10 | KDEEEEE | [Seq, C, L(a), S(i), B(0)], 1 | REFSCOPE-NORMAL-1, REFSCOPE-REFERENCE-1 |
| V4 | `(?imsi:a)` | – | 9 | 7 | – | Pattern | REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1 |
| V5 | `(?1:a)` | – | 6 | 2 | – | Pattern | REFSCOPE-CONTROL-1, REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1 |
| V6 | `(?-ii:a)` | u | 8 | 6 | – | Pattern | REFSCOPE-CURSOR-1, REFSCOPE-WORK-1 |
| V7 | `(?i-i:)` | – | 7 | 6 | – | Pattern | REFSCOPE-CURSOR-1, REFSCOPE-WORK-1 |
| V8 | `(?i-ix:)` | – | 8 | 5 | – | Pattern | REFSCOPE-CURSOR-1, REFSCOPE-WORK-1 |
| V9 | `(?-:)` | – | 5 | 4 | – | Pattern | REFSCOPE-CURSOR-1, REFSCOPE-WORK-1 |
| V10 | `(?i：a)` | – | 6 | 3 | – | Pattern | REFSCOPE-CURSOR-1, REFSCOPE-WORK-1 |
| V11 | `(?i:` | – | 4 | 4 | – | Pattern | REFSCOPE-OPENER-1, REFSCOPE-WORK-1 |
| V12 | `(?i:(?=a))?` | – | 11 | 11 | EEEE | [R(0,1,false), S(i), Y, L(a)], 0 | REFSCOPE-OPENER-1, REFSCOPE-CONTROL-1, REFSCOPE-NORMAL-1 |
| V13 | `(?:(?=a))?` | – | 10 | 10 | EEE | [R(0,1,false), Y, L(a)], 0 | REFSCOPE-CONTROL-1, REFSCOPE-NORMAL-1 |
| V14 | `(?=a)*` | – | 6 | 5 | – | Pattern | REFSCOPE-CONTROL-1, REFSCOPE-PATTERN-1, REFSCOPE-WORK-1 |
| V15 | `\1(?i:)` | – | 7 | 7 | K | Pattern | REFSCOPE-REFERENCE-1, REFSCOPE-NORMAL-1 |
| V16 | `(?i:(a))\2(?<=(b))` | – | 18 | 18 | KD | Deferred(Lookaround) | REFSCOPE-REFERENCE-1, REFSCOPE-NORMAL-1 |
| V17 | `(?i:a{65536})(?<=b)` | – | 19 | 19 | – | Deferred(RepeatBound) | REFSCOPE-DECIMAL-1, REFSCOPE-NORMAL-1 |
| V18 | `\9(?i:a)(?<` | – | 11 | 11 | – | Unchecked(NamedCapture) | REFSCOPE-UNCHECKED-1, REFSCOPE-NORMAL-1 |
| V19 | `(?ii:(?<` | – | 8 | 5 | – | Pattern | REFSCOPE-CURSOR-1, REFSCOPE-UNCHECKED-1, REFSCOPE-NORMAL-1 |
| V20 | `(?i:\p{L})` | u | 10 | 9 | @cEEE | [S(i), Class(positive gc Letter)], 0 | REFSCOPE-OPERAND-1, REFSCOPE-TOKEN-1, REFSCOPE-ALIAS-WORK-1, REFSCOPE-PROJECT-1 |
| V21 | `(?i:\P{NoSuchProperty})` | u | 23 | 22 | @ | Pattern | REFSCOPE-OPERAND-1, REFSCOPE-TOKEN-1, REFSCOPE-ALIAS-WORK-1 |
| V22 | `(?i:😀)` | u | 6 | 6 | EE | [S(i), L(U+1F600)], 0 | REFSCOPE-FLAGS-1, REFSCOPE-PATTERN-1, REFSCOPE-OPENER-1 |
| V23 | `(?i:😀)` | – | 7 | 7 | EEEE | [S(i), Seq, L(U+D83D), L(U+DE00)], 0 | REFSCOPE-FLAGS-1, REFSCOPE-PATTERN-1, REFSCOPE-OPENER-1 |
| V24 | `(?i:<NUL>)` | – | 6 | 6 | EE | [S(i), L(U+0000)], 0 | REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1 |
| V25 | `[(?i:)]` | – | 7 | 7 | EEEEEE | [Class(singletons (, ?, i, :, ))], 0 | REFSCOPE-OPENER-1, REFSCOPE-CLASS-1, REFSCOPE-NORMAL-1 |
| V26 | `\(\?i:` | – | 6 | 6 | EEEEEEE | [Seq, Seq, Seq, L(U+0028), L(?), L(i), L(:)], 0 | REFSCOPE-OPENER-1, REFSCOPE-ESCAPE-1, REFSCOPE-NORMAL-1 |
| V27 | `(?s-im:(a)(?!b)(?:c))\1` | imu | 23 | 23 | KDEEEEEEEEEE | [Seq, S(s-im), Seq, Seq, C, L(a), N, L(b), L(c), B(0)], 1 | REFSCOPE-FLAGS-1, REFSCOPE-OPENER-1, REFSCOPE-CONTROL-1, REFSCOPE-REFERENCE-1, REFSCOPE-NORMAL-1 |
| V28 | `(?i:[\1])` | u | 9 | 6 | – | Pattern | REFSCOPE-CLASS-1, REFSCOPE-REFERENCE-1 |
| V29 | `(?mi-s:a)(?im-s:a)` | ims | 18 | 18 | EEEEE | [Seq, S(mi-s), L(a), S(im-s), L(a)], 0 | REFSCOPE-FLAGS-1, REFSCOPE-OPENER-1, REFSCOPE-NORMAL-1 |
| V30 | `(?i:\p{L})` | v | 0 | 0 | – | Unchecked(UnicodeSets) | REFSCOPE-FLAGS-1, REFSCOPE-UNCHECKED-1 |
| V31 | `(?i:\p{L})` | uv | 0 | 0 | – | Flags | REFSCOPE-FLAGS-1 |
| V32 | `😀(?m:\p{L})` | u | 11 | 10 | @cEEEEE | [Seq, L(U+1F600), S(m), Class(positive gc Letter)], 0 | REFSCOPE-CURSOR-1, REFSCOPE-OPERAND-1, REFSCOPE-ALIAS-WORK-1 |

V1–V5 are native observations for expressions from these exact
[Test262 originals](../registries/regexp-test262.md), at corpus commit
`380d42b73e4b386bdd4364655ca130b03c3ba735`. Paths are relative to
`test/built-ins/RegExp/` and identify the strict original.

| Vector | Original | Original SHA-256 |
| --- | --- | --- |
| V1 | `regexp-modifiers/syntax/valid/add-and-remove-modifiers-can-have-empty-remove-modifiers.js` | fba2d6bcfdd47ca07055fbb81e66c1034aaf79221f4c10c8b0489a6ed77940dd |
| V2 | `regexp-modifiers/syntax/valid/add-modifiers-when-nested.js` | d2d8f20e57ded4eaeabac653151471d2b04a773e3943c5e761504940a89e6222 |
| V3 | `regexp-modifiers/add-ignoreCase-affects-backreferences.js` | 24b85bc5d386f76f1fb817ca245ec45aa24566bd1105de344da7e8358cf95586 |
| V4 | `early-err-modifiers-code-point-repeat-i-2.js` | 9f9dc109e33fd3a2296fd28829bc77c0670f27cc335f585da6d4f2f72345ddd9 |
| V5 | `early-err-modifiers-other-code-point-arbitrary.js` | 9c34a129020cd7404a8efea25082e496eb1a49bbbb2d5ed9cca348a04f0041e2 |

For V1–V3 also scan the original literal spelling under Goal::RegExp
and pass the resulting slices to admit. Native checks cover those
expressions and leave the full originals' Script and harness
qualification to the integration profile.

Replay V6 with empty flags and the same Decode and Consume counts.
In V7 budget 12 gives Resource(Fuel) before the colon and budget 13
gives Pattern. Its colon costs one Consume even though the parsed
lists overlap.

### Scanner, metadata and caller handoff

- Under RegExp goal, `/(?i:😀)\p{L}/u;` returns body 1..13,
  flags 14..15 and end 15 after 14 Lex. The provider sees U+0075
  and U+003B in that order after the closing slash. At budget 13 the
  provider has seen U+0075 and the scan fails before consuming it.
  Under Div goal, the same source returns Division end 1 after one Lex,
  without calls to the provider. Under RegExp goal, Boundary on empty
  input and Comment on `//(?i:a)` have zero events and callbacks.
  For a slash followed by `(?s:`, one LF, `)` and a slash, scanning
  under RegExp returns Lexical after five Lex events. Admitting the
  corresponding six-unit body directly yields [S(s), L(U+000A)], with
  six Decode, six Consume and two Emit.
- Reuse the RegExp scanner's meter with the returned spans. Admit pays
  Flag, Decode ×11, Consume ×11, ResolveProperty, Emit ×5. The last
  Consume before ResolveProperty belongs to the property closing brace.
  The result is [Seq, S(i), L(U+1F600), Class(positive gc Letter)] with
  zero captures. Projection costs four Project. The resulting cumulative
  frontend total is 47, flags is 0x20, and options is Unicode with
  i, m, s clear. The same admission and projection with fresh meters
  yield identical observations for constructor slices.
  Independently compile the projection with the matcher: four ValidateTerm,
  one ValidateMember, four BuildTerm, one BuildMember.
  The frontend meter is unchanged by matcher compilation.
- V27 preserves flags 0x2c and Unicode options with i and m set and s clear.
  V29 preserves flags 0x1c and Unit options with i, m and s set.
  The two opaque Scope operands in V29 compare equal. Applying either
  to all three flags clear gives i and m set and s clear. In V1 the
  operand compares equal to the operand from `(?i:)`.

### Limits and migration

Let G(n) be n opening parentheses followed by n closing parentheses.
Let D(n) be a backslash followed by the ASCII decimal for n.
Let W(body) be `(?:` followed by `(?=` then `(?i:`, the given body,
and three closing parentheses. All examples have empty flags.

- D(64) W(G(64)) pays Decode ×144, Consume ×144, KDD and Emit ×69.
  It projects [Seq, B(63), Y, S(i), 64 C tags, Empty], with 64 captures.
  D(65) W(G(65)) pays Decode ×146, Consume ×146, KDD and Emit ×69.
  The last Emit is the 65th Capture and gives Resource(Program).
  Replace D(65) with D(66) to get Pattern after KDD and zero Emit.
  Replacing the positive lookahead opener in W with `(?<=` in that
  failing-cap example gives Deferred(Lookaround) after KDD and zero Emit.
- Each U(n) consists of n nested plain noncapturing groups around its
  argument. U(255) around `(?i:)` is admitted as [S(i), Empty] and has
  1025 Decode, 1025 Consume and two Emit. U(256) around `(?i:)` gives Resource(Depth)
  after 1029 Decode and 772 Consume. U(256) around `(?ii:)` instead gives
  Pattern after 1030 Decode and 773 Consume. In both overflowing cases a
  budget one short returns Resource(Fuel).
  In the valid example replace the 255 noncapturing openers with alternating
  positive and negative lookahead openers, starting with positive: the
  trace gains 255 Emit events. Its prefix is the 255 alternating assertion
  tags, S(i), Empty.
- A scope around 512 consecutive a atoms gives exactly 1024 terms and
  projects all 1024. A scope around 513 gives Resource(Program) after
  1025 Emit. A scope around a bracket class of 1025 a members gives
  Resource(Program) on Emit 1027, after the Scope, Class and the first
  1024 members. A budget one short of each triggering Emit yields
  Resource(Fuel).
- A body or flags slice of 1,048,577 units gives Resource(Source)
  at zero fuel. A literal with exactly 1,048,574 a units between its
  slashes and then flag g gives Resource(Source) after the 1,048,576th
  Lex, before the flag's Lex.

Translate nominal types across the v3 and v4 native frontends.
Compare the scanner's full outcome, trace and provider call order on
the same source and lexical goal. In admission compare flags, options,
captures, tags and class members, as applicable, and trace on all inputs
whose admission and selected feature stay the same. Compare the identifier
provider call order as well as meter events, including distinguishing
the ordinary identity escape callback from a prefix Consume callback.
Include empty input,
`abc`, `a|b|c`, `[a-b-c]`, `a{12,19}`, `(?=(a))\1`,
`(?:(?!(a)))*\1`, `(?<=a)`, `\0８`, `\p{L}` with u,
`\p{X}` with u, `\%`, `\_`, and `\k<` with u. Include V4–V11, V13–V15,
V18, V19, V21, V25, V26, V28, V30 and V31 in those unchanged tests.
At minimum, vary fuel at every paid prefix and test each with trace
capacity zero, shorter than the full trace, and longer than the trace.

For V1–V3, V12, V16, V17, V20, V22–V24, V27, V29 and V32, v3
reports Deferred(Modifiers), while the successor reaches the admission
or residual deferral stated above. The shared sequence runs through the
last numeric reference check, or through the final Consume and any
interleaved property resolution for a body with no reference. A residual
deferral pays no Emit. A v4 admission pays its ordinary Emit suffix,
which can exhaust fuel or reach a quota that v3 never inspects.
Scope-free prefix trees can be translated into the v4 matcher's Term
type and retain their meanings. Feature::Modifiers remains available
through the v4 matcher's shared Feature type for an explicitly
supplied Deferred tag. This frontend emits neither that tag nor that
classification for a modifier atom.

## Decisions

- The [scoped front-end boundary](../decisions/regexp-frontend-modifiers-v4-boundary.md)
  applies the matcher successor's typed operand at the shared parser cursor
  and keeps the scanner and grammar schedule
  (REFSCOPE-OPENER-1, REFSCOPE-CURSOR-1, REFSCOPE-NORMAL-1, REFSCOPE-LIMIT-1).

## Open questions

Guest profile selection and corpus qualification belong to the
[scoped modifier registry](../registries/regexp-scoped-modifiers.md).
