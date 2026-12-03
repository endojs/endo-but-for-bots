---
id: regexp-frontend-properties-v3
kind: behaviour
target: rust
world: closed
prefix: REFPROP
depends: [regexp-frontend, regexp-matcher-properties-v3, regexp-property-data]
sources: [upstream:ecma262-regexp-literal-lex, upstream:ecma262-regexp-literal, upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-construction]
---

# Native RegExp frontend with Unicode property escapes

## Contract

The safe Rust library `pigiron-regexp-frontend-properties-v3` scans literal
boundaries and admits counted UTF-16 into the successor matcher tree.
Callers select lexical goals and supply original source and flags.
Only the native APIs and their observations are specified here.
Use the [Rust target profile](../../targets/rust/README.md) and
[RUST-UNIT-1](../../targets/rust/constraints/rust-unit.md).
Generate the canonical manifest with `rust-manifest regexp-frontend-properties-v3`.
The default featureless Rust 1.91.1 build has the three declared sibling
path dependencies, `pigiron-regexp-frontend`,
`pigiron-regexp-matcher-properties-v3` and `pigiron-regexp-property-data`. Forbid unsafe code at the library
and check crate roots. The predecessor dependency supplies the native
differential checks.

~~~rust
use pigiron_regexp_matcher_lookahead_v2 as matcher;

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
This frontend extends the [locked lookahead frontend](regexp-frontend-lookahead-v2.md)
with the grammar and property operand in the [property integration proposal](../registries/script-regexp-unicode-properties.md). `Admitted` owns its normalized
terms and class members and borrows neither source nor identifier data.
The caller retains the exact source and flag slices when needed. Offsets are
half-open UTF-16 code-unit coordinates relative to the supplied slice.
The trusted provider implements exact Unicode 16.0 `ID_Continue` from the
[`DerivedCoreProperties.txt` pin](../registries/strict-parse-slice.md)
with total deterministic bounded work per call.
It returns false for out-of-domain values and surrogate code points.
A caller uses the same provider identity for both operations. XID_Continue, Rust
identifier syntax and host locale predicates do not implement this interface.

## Requirements

- **REFPROP-GOAL-1** — Call `scan_slash` on the suffix starting at a slash.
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
- **REFPROP-LEX-1** — In RegExp goal pay Lex for the opening delimiter. Scan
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
  flag scan. Return the exact body and flag spans of the longest lexical
  token under RegExp goal. A successful scan certifies this extent only.
  Admission checks the flag letters and the pattern grammar separately.
- **REFPROP-FLAGS-1** — At entry to `admit`, reject lengths over 1,048,576
  units in either slice as Resource(Source) before events. Visit flags in
  original order, one Flag per unit before testing it. Empty flags select
  Unit with every flag clear and pay zero Flag events. The only valid units
  are ASCII `d g i m s u v y`, with bit numbers 0 to 7 in that order.
  Invalid units, duplicates and a second member of the u/v pair are Flags.
  After all flags pass, v yields Unchecked(UnicodeSets), with no claim
  about the body. The remaining options map u to Unicode and its absence
  to Unit, with i, m and s mapped directly. d, g and y remain caller metadata.
- **REFPROP-PATTERN-1** — Prepare the body after flags pass, paying Decode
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
- **REFPROP-ESCAPE-1** — In both modes parse \f, \n, \r, \t, \v, \c followed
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
- **REFPROP-CLASS-1** — In a non-v class, the leading unescaped ^ sets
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
- **REFPROP-CONTROL-1** — Recognize `(?=` and `(?!` as positive and
  negative lookahead assertions and `(?<=` and `(?<!` as deferred
  lookbehind assertions. Consume the full opener and parse the child
  disjunction through the required closing parenthesis, in the current mode.
  An empty child becomes Empty. On close, treat the production as an
  assertion for quantifier lookahead, including `{` regardless of suffix.
  Lookbehind records Feature::Lookaround at its opening parenthesis.
  Recognize scoped i/m/s modifier groups as atoms, checking repetitions
  within a list, overlap between lists and a nonempty combined list when
  the minus is present. Consume modifier letters, an optional minus and
  the required colon before these checks. An accepted modifier opener
  records Feature::Modifiers at its opening parenthesis.
  Neither polarity of lookahead records a deferral.
  Dispatch `(?:` as the ordinary noncapturing group, with no deferral.
  Recognize modifier syntax starting with an i, m, s or minus after `(?`.
  If the next code point fails a required opener test, return Pattern at that test.
- **REFPROP-REFERENCE-1** — A capturing opener without `?` contributes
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
  exact value to the total capture count as in REFPROP-DECIMAL-1. Stop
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
- **REFPROP-UNCHECKED-1** — Beyond v, stop at the first recognized unchecked
  introducer encountered by the grammar. Consume its introducer before
  returning Unchecked: `(?<` in atom position excluding `(?<=` and
  `(?<!` and `\k<` in atom position. No body following the introducer is
  inspected by grammar parsing in this version. `(?<` at EOF is therefore
  Unchecked. `\k` without `<` is Pattern. A recognized Unchecked result
  claims neither full-pattern validity nor invalidity. Raw lexical
  failures and flag errors are still determined before these branches.
- **REFPROP-TOKEN-1** — In Unicode mode, consume a p or P marker after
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
- **REFPROP-OPERAND-1** — The result of a valid property escape is one
  ClassMember::Property with its resolved PropertyId and negate true
  exactly for uppercase P. Outside brackets emit one nonnegated Class
  containing that member. In brackets store the member in source order
  with outer bracket negation independent. Treat the member as a set at
  the ordinary range-endpoint check. Trailing and escaped literal dashes
  retain ordinary class parsing. Preserve source offsets and spelling by
  leaving the caller's original body unchanged. Emit, limit and project
  this term and member as for any other class, independently of its
  membership cardinality. No normalization inspects the property set.
- **REFPROP-ALIAS-WORK-1** — After Consume of the closing brace for a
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
- **REFPROP-DECIMAL-1** — Consume the maximal run of ASCII digits at each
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
- **REFPROP-NORMAL-1** — Resolve concrete grammar failures as encountered.
  Range endpoint checks, bound ordering and modifier-list checks run at
  their specified local actions. A failed local check takes precedence
  over an unchecked introducer later in the source. Decimal target
  eligibility is the whole-body check in REFPROP-REFERENCE-1.
  A recognized unchecked introducer terminates grammar traversal after
  its specified Consume events. This happens before reference checks,
  deferral selection and output limits, even if an earlier pending
  reference would fail or an earlier deferral was recorded.
  A complete body must pass the numeric reference postpass before
  selecting the earliest remaining deferral by introducer offset.
  Introducers are the opening parenthesis for lookbehind or modifiers
  and the opening brace of the out-of-profile quantifier. Neither a
  supported lookahead nor a valid numeric reference participates in
  deferral selection. A selected deferral produces no Emit.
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
  Backreference is a leaf. A Repeat may have LookAhead as its immediate
  child when a noncapturing wrapper was stripped, or Capture as its
  immediate child when a capturing wrapper was retained.
  A standalone class escape gets a nonnegated Class with one member.
  No canonicalization or optimization alters the output. Admit stores
  owned term records and immutable owned class members. No admitted tree
  contains a Deferred term.
- **REFPROP-PROJECT-1** — On each call to terms, project the normalized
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
- **REFPROP-WORK-1** — Frontend events cost one before their associated
  actions, with the same cumulative trace truncation, untouched buffer
  on creation, and exhaustion behavior as REMATCH-WORK-1.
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
  comparisons under REFPROP-DECIMAL-1. Use CheckReference before each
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
- **REFPROP-LIMIT-1** — In scanner operations permit at most 1,048,576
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
  writing that Capture. A successful result exposes the full proven count
  as capture_count(). Allocations must be fallible, bounded by these quotas and
  performed after the initiating event. An allocation failure ends
  the operation without retry. A resource failure makes no syntax claim.

## Vectors

The backslash before the pipe in `a\|` is table formatting.
Other backslashes in the table denote raw pattern units. Syntax claims come from the
pinned core grammar, with Annex B disabled. Hexadecimal values in square
brackets are raw code units. `P` means Error::Pattern.

| Input | Independent expected observation |
| --- | --- |
| `/=x/g` | RegExp goal body 1..3, flags 4..5, end 5. Div goal Division end 2. |
| `/[\/\]]/gu` | The slash and bracket following backslashes are consumed as class content. Body 1..7, flags 8..10, end 10. |
| `/[a[b]/v` | One lexical bracket state. Body 1..6, flags 7..8, end 8. Admission is Unchecked(UnicodeSets). |
| `/x/π9$` and `/x/\u0067` | First flags extend to 6 and fail on π. Second flags are empty and end at 3, leaving the backslash for Script parsing. |
| `/x/𐐀` | Flag span 3..5 covers one non-BMP ID_Continue character. Four Lex events occur. Flag rejects its first UTF-16 unit. |
| Slash, backslash, U+2028, slash | Lexical after two Lex events. The corresponding two-unit backslash/line-separator body in Unit is admissible through the constructor path. |
| Empty, `a/b`, `a\|`, escaped-bar body `[0061 005C 007C]`, `[]`, `[^]` | Admit as Empty, Seq(Seq(a,/),b), Alt(a,Empty), Seq(a,vertical bar), empty Class and complemented empty Class, respectively. |
| `[a-b-c]`, `[--a]`, `[a-\d]`, `[z-a]` | Both modes yield range a–b then singleton dash and c, range dash–a, P, and P, respectively. |
| `\cZ`, `[\b]`, `[\B]`, `\01`, `\q` | U+001A, class singleton U+0008, P, P, P. Both modes. |
| `[\-]`, `\-` | First is accepted in both modes. Second is accepted in Unit and P with u. |
| `[D83D DE00 D800]`, `\uD83D\uDE00`, `\u{D83D}\uDE00` | In u, respectively code points 1F600 and D800, one literal 1F600, and two literals D83D and DE00. The first two use separate surrogate literals in Unit. |
| `a{000065535}`, `a{65536}`, `a{999999999999999999999,0001}` | Admitted bound 65535, Deferred(RepeatBound), P. |
| `\1(a)`, `\2(a)`, `(?=(a))\1`, `(?=a)*`, `(?i-mi:a)` | Seq(Backreference(0),Capture(a)), P, Seq(LookAhead(Capture(a)),Backreference(0)), P, P. |
| `(?=a)[z-a]`, `a{65536})` | P in each. The reversed range follows an admitted lookahead. The unmatched parenthesis follows a deferred repeat bound. |
| `(?<x`, `\k<x`, `\p{wrong}` / u, `[` / v, `[` / uv | Unchecked(NamedCapture), Unchecked(NamedReference), Pattern, Unchecked(UnicodeSets), Flags. |
| Constructor body `a`, flags `i` | Flag Decode Consume Emit. Three fuel returns Resource(Fuel) with those first three events. Four succeeds. |
| Constructor body `a{12,19}`, no flags | Eight Decode, eight Consume, two CompareDigit, two Emit. Budget 17 fails before the second CompareDigit. |
| Constructor body `\1(a)`, no flags | Five Decode, five Consume, CheckReference, CompareDigit and four Emit. Budget 10 fails before CheckReference, 11 before CompareDigit, and 12 before Emit. Budget 16 succeeds. |
| `/a/;` | The scanner returns body 1..2, flags 3..3 and end 3 after three Lex events. The next input element begins at the semicolon. |
| Constructor body `a`, flags `ygd` | Three Flag events. Flags mask 0x83 and Unit with i, m and s clear. |
| Constructor body `[`, flags `vv` or `vu` | Two Flag events then Flags, before Decode. |
| Constructor body `a{65535,65536}`, `a{65536,65535}`, `a{65535,}` | First pays five CompareDigit events and is Deferred(RepeatBound). Second pays five and is Pattern. Third pays none and is admitted with minimum 65535 and no maximum. |
| Constructor bodies `^*`, `\xG0`, `a)`, without flags | Each yields Pattern. After Decode, Consume lengths are one, two and one respectively. |
| Constructor body `\u{110000}`, flag `u` | Flag, ten Decode and nine Consume, then Pattern before the closing brace. Nineteen fuel stops before the final digit and twenty yields Pattern. |

For a fresh projection of admitted [ab]c, budget zero returns
Resource(Fuel) with an untouched trace and without reservation.
Budget two records Project Project, then returns Resource(Fuel) without
exposing a vector. Budget three records Project Project Project and
returns Seq, a nonnegated Class borrowing [Range(a,a), Range(b,b)] and
Literal(c). The class adds zero Project events for its members.
Without changing the admitted artifact, another projection pays the
same three events. After projection, matcher::compile independently
pays three ValidateTerm, two ValidateMember, three BuildTerm and two
BuildMember events in the matcher's specified order. A shared balance of 12 at
projection entry therefore fails on the last matcher BuildTerm. A
balance of 13 suffices for projection and matcher compilation given
a successful allocation.

Use L(x) for a literal term, and reset the matcher meter after compile and
prepare for these anchored-at-zero execution vectors:

- `abc` emits `[Seq, Seq, L(a), L(b), L(c)]`.
  On input x, attempt emits Start Visit Visit Visit Read Compare. Matcher
  fuel 5 fails before Compare and 6 returns None. A right-associated tree
  would already return None with fuel 5.
- `a|b|c` emits `[Alt, Alt, L(a), L(b), L(c)]`.
  On input a, attempt emits Start Visit Fork Visit Fork Visit Read Compare
  Accept. Matcher fuel 8 fails before Accept and 9 yields 0..1. A
  right-associated tree would already succeed with fuel 7.

With sufficient fuel, one capture around 512 consecutive copies of a emits
1024 terms. Removing the capture and adding a 513th copy yields
Resource(Program) at the 1025th Emit. A class consisting of 1025 copies of a
crosses its member quota at the 1026th Emit, including the Class tag.
At depth 257, the 257th recognized group opener consumes its source before
Resource(Depth). An oversized pattern slice at zero fuel yields
Resource(Source). A literal with exactly 1,048,574 copies of a between
its two slashes can consume both delimiters. Appending one valid flags unit
crosses the scanner quota before the flag's Lex event.

## Successor traces

In the table, Y and N are unary LookAhead with negate false and true,
C is Capture, B(n) is Backreference with slot n, and R(min,max,lazy) is
Repeat with * denoting None.
L is Literal and hexadecimal literal values appear without 0x.
Rows with raw surrogate input show those units in square brackets, with
the rest of the body concatenated literally. Every backslash in those
rows outside the square brackets denotes an ASCII backslash.
The pipe escaped for table formatting is one raw pipe code point.

For a row, take one Flag per displayed flag, then the listed counts of
Decode and Consume in that order, then its tail.
K means CheckReference, D means CompareDigit, E means Emit.
For each fresh fuel k below the total, expect Resource(Fuel) with
exactly the first k events. At the total and with surplus fuel, expect
the stated outcome with exactly the complete trace.
For a successful row, separately project and verify its listed terms
with one Project per tag and zero per class member.
For example, the three Emit events for `(?=[\0])` count Y, Class and
its one member, while projection costs two.
Test absent, zero-length, truncated and oversized sentinel traces.

| Body | Flags | Decode | Consume | Tail | Total | Outcome or prefix tree |
| --- | --- | ---: | ---: | --- | ---: | --- |
| `(?=)` | – | 4 | 4 | EE | 10 | [Y, Empty] |
| `(?!(a\|))\1` | – | 10 | 10 | KDEEEEEEE | 29 | [Seq, N, C, Alt, L(a), Empty, B(0)] |
| `\1(?=(a))` | – | 9 | 9 | KDEEEEE | 25 | [Seq, B(0), Y, C, L(a)] |
| `(\1a)` | – | 5 | 5 | KDEEEE | 16 | [C, Seq, B(0), L(a)] |
| `(?=(a))\1{2}?` | – | 13 | 13 | KDEEEEEE | 34 | [Seq, Y, C, L(a), R(2,2,true), B(0)] |
| `(?:(?=(a)))*\1` | – | 14 | 14 | KDEEEEEE | 36 | [Seq, R(0,*,false), Y, C, L(a), B(0)] |
| `((?!a))*` | – | 8 | 8 | EEEE | 20 | [R(0,*,false), C, N, L(a)] |
| `(?=a)*` | – | 6 | 5 | – | 11 | Pattern |
| `(?!){bad}` | u | 9 | 4 | – | 14 | Pattern |
| `(?=(a)` | – | 6 | 6 | – | 12 | Pattern |
| `(?=(a))\2` | – | 9 | 9 | KD | 20 | Pattern |
| `\1\2(a)` | – | 7 | 7 | KDKD | 18 | Pattern |
| `\10(a)` | – | 6 | 6 | K | 13 | Pattern |
| `\1(?<=(a))` | – | 10 | 10 | KD | 22 | Deferred(Lookaround) |
| `(?<=(a))\2` | – | 10 | 10 | KD | 22 | Pattern |
| `\2(?<=(a))(?i:(b))` | – | 18 | 18 | KD | 38 | Deferred(Lookaround) |
| `(?i:(a))\2(?<=(b))` | – | 18 | 18 | KD | 38 | Deferred(Modifiers) |
| `a{65536}(?=(b))\1(?<=c)` | – | 23 | 23 | KD | 48 | Deferred(RepeatBound) |
| `(?=(a{65536}))(?<=b)` | – | 20 | 20 | – | 40 | Deferred(RepeatBound) |
| `(?<=a{65536})` | – | 13 | 13 | – | 26 | Deferred(Lookaround) |
| `(?=a)[z-a]` | – | 10 | 9 | – | 19 | Pattern |
| `\9(?<=x)(?<` | – | 11 | 11 | – | 22 | Unchecked(NamedCapture) |
| `(?=\k<` | – | 6 | 6 | – | 12 | Unchecked(NamedReference) |
| `(?=[\p{` | u | 7 | 7 | – | 15 | Pattern |
| `[z-a](?<` | – | 8 | 4 | – | 12 | Pattern |
| `[\d-\p{` | u | 7 | 7 | – | 15 | Pattern |
| `a{2,1}(?<` | – | 9 | 6 | D | 16 | Pattern |
| `(?ii:(?<` | – | 8 | 5 | – | 13 | Pattern |
| `\kX(?<` | – | 6 | 2 | – | 8 | Pattern |
| `\pX(?<` | u | 6 | 2 | – | 9 | Pattern |
| `\pX(?<` | – | 6 | 1 | – | 7 | Pattern |
| `\9[\p{` | – | 6 | 4 | – | 10 | Pattern |
| `(a)[\1]` | – | 7 | 5 | – | 12 | Pattern |
| `(a)[\B]` | u | 7 | 5 | – | 13 | Pattern |
| `(?=[\0])` | u | 8 | 8 | EEE | 20 | [Y, Class(Range(0,0))] |
| `(?=[\01])` | u | 9 | 6 | – | 16 | Pattern |
| `\0８` | u | 3 | 3 | EEE | 10 | [Seq, L(0), L(FF18)] |
| `(?=\uDBFF\uDFFF)` | u | 16 | 16 | EE | 35 | [Y, L(10FFFF)] |
| `(?=\uDBFF\uDFFF)` | – | 16 | 16 | EEEE | 36 | [Y, Seq, L(DBFF), L(DFFF)] |
| `(?=[DBFF DFFF])` | u | 5 | 5 | EE | 13 | [Y, L(10FFFF)] |
| `(?=[DBFF DFFF])` | – | 6 | 6 | EEEE | 16 | [Y, Seq, L(DBFF), L(DFFF)] |
| `(?=[DBFF]\uDFFF)` | u | 11 | 11 | EEEE | 27 | [Y, Seq, L(DBFF), L(DFFF)] |
| `(?=\u{DBFF}\uDFFF)` | u | 18 | 18 | EEEE | 41 | [Y, Seq, L(DBFF), L(DFFF)] |
| `(?=\uD800\uD801\uDC00)` | u | 22 | 22 | EEEE | 49 | [Y, Seq, L(D800), L(10400)] |

Use `G(n)` for n opening parentheses immediately followed by n closing
parentheses, and `Bsrc(n)` for a backslash followed by the ASCII decimal
representation of n. Concatenation below is literal concatenation.

- `Bsrc(64) G(64)` costs 131 Decode, 131 Consume, KDD and 67 Emit,
  for 332 debits. It projects Seq, B(63), 64 C tags and Empty.
  The result's capture_count is 64.
- `Bsrc(65) G(65)` costs 133 Decode, 133 Consume, KDD and 67 Emit,
  for 336 debits. The 67th Emit belongs to the 65th C and returns
  Resource(Program). Budget 335 instead returns Resource(Fuel).
  Change Bsrc(65) to Bsrc(66) and get Pattern at debit 269 with zero Emit.
- Enclose G(65) in lookbehind in the previous pair of cases. For Bsrc(65)
  the outcome is Deferred(Lookaround) at debit 279. For Bsrc(66) it is
  Pattern at debit 279. Neither passes into output quota checks.
- `Bsrc(10) G(11)` compares two digit pairs and succeeds with slot 9.
  `Bsrc(20) G(11)` compares one pair and returns Pattern without Emit.
  An escape of 100,000 digits (all 9), followed by `(a)`, consumes all
  100,004 body code points, then pays one CheckReference and returns
  Pattern with no CompareDigit. No machine-word conversion changes
  the decision or its event sequence.
- For n = 256, nest n copies of the `(?=` opener and n closing
  parentheses. The admitted output has n Y tags followed by Empty.
  For n = 257, decoding costs 1028 events, then the 771st Consume
  completes the offending opener and returns Resource(Depth).
  One less fuel returns Resource(Fuel).
- Scan `/(?=(a))\1/dgu;` under RegExp goal and reuse the same frontend
  meter to admit the exact spans and project them. The scan pays 14 Lex
  and yields body 1..10, flags 11..14 and end 14. Admission pays three
  Flag, nine Decode, nine Consume, K, D and five Emit. The prefix is
  Seq, Y, C, L(a), B(0). Projection pays five Project.
  The cumulative frontend total is 47 and the flags mask is 0x23.
  Independently compile the borrowed projection in Unicode with the successor matcher.
  It pays five ValidateTerm, one ValidateReference and five BuildTerm.
  A total balance of 57 stops before the last BuildTerm. A total of 58
  builds the program. On prepared `a` at 0 it matches span 0..1 with
  capture 0..1.

## Predecessor equivalence

On inputs on which neither admitted syntax nor the selected deferral changes,
compare the successor to the locked frontend after translating the
nominal frontend types and their equal-named events.
For unchanged admissions compare flags, options, capture_count and projected
prefix tags and members. Apply the same fuels and trace capacities to both.
Scanner behavior is identical on its whole domain. An input which reaches
Pattern, Flags, Boundary, Lexical, Unchecked or Resource(Depth) before
deferral selection has the same deterministic terminal outcome and trace
in both leaves, subject to fuel exhaustion at the same prefix.
The reference validation checks are shared, even when a successful
successor reference would normalize to a new tag.
Where the successor admits or selects a different residual deferral,
expect equal debits up to and including the last reference check,
or through the last Consume when there are no references.
The successor can then charge the additional Emit events for admission,
including quota enforcement. If the predecessor defers and the successor
also defers with the same feature, no Emit is due in either.
Allocation failure occurrence is environment dependent in both leaves.

For explicit differential anchors, verify `abc`, `a|b|c`, the
escaped-bar body [0061 005C 007C], `[ab]c`, `a{12,19}`,
`a{65536}`, `(?i:a)`, `(?<=a)`, `(?=(a))\2`, `(?=a)*`,
and `\9(?<=x)(?<`, in both Unit and Unicode where appropriate.
Then verify the changed classifications for `\1(a)`, `(?=a)`,
`\1(?<=(a))` and `(?=(a{65536}))(?<=b)`.
The predecessor reports Backreference, Lookaround, Backreference and
Lookaround respectively. The successor emits the first two and reports
Lookaround and RepeatBound for the last two.

## Decisions

The [frontend roadmap](../decisions/regexp-lookahead-frontend-roadmap.md)
selects the increment. The [locked frontend](./regexp-frontend.md) is the
source of the preserved lexical and admission schedule.
The [locked matcher successor](./regexp-matcher-properties-v3.md) defines
the target typed representation and independent execution meter.

## Open questions

Guest ingress, profile routing and registry selection belong to the separate
integration specification in the frontend roadmap.

### Property token and operand observations

Each example starts at a fresh meter and uses Unicode flags unless stated.
Fuel one short of the event needed for the stated result stops before that
event. Pattern errors after an event can occur with zero fuel remaining.

| Body or token | Expected observation |
| --- | --- |
| `\p{L}` | Flag, Decode × 5, Consume × 5, ResolveProperty, Emit × 2. Admitted Class with one positive General_Category Letter member. Projection costs one Project. |
| `\p{X}` | Same through ResolveProperty, then Pattern. |
| `\p{Dsrt}` | A lone script alias; Pattern after ResolveProperty at event 18. |
| `\p{L-}` | Flag, Decode × 6, Consume × 4, then Pattern without consuming the hyphen. |
| `\p{}` | Flag, Decode × 4, Consume × 3, then Pattern without consuming the closing brace. |
| `\p{1=L}` | Flag, Decode × 7, Consume × 4, then Pattern without consuming the equals sign. |
| `\P{gc=Ll}` and `[^a\P{Lowercase_Letter}0]` with iu | Same typed property and inner negate bit in both. Bracket term has independently true outer negation and keeps the three members in source order. |
| `[a-\p{Any}]` and `[\P{Any}-a]` | Resolve the complete property token once. Return Pattern at the endpoint check before consuming the closing bracket. |
| `[\p{sc=Hrkt}-]` and `[\p{sc=Hrkt}\-]` | Admit one property member and one literal dash, even though the script set is empty. |
| `/😀\p{Script=Deseret}/iu;` | Body 1..21, flags 22..24, end 24, after 23 Lex. Admission costs 45 and projection costs three, giving Seq, one supplementary literal and one positive property class. |
| `\p{Any}` with no flags, with uv, with v | Pattern, Flags, Unchecked(UnicodeSets) respectively. |
