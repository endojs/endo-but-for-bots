---
id: regexp-frontend
kind: behaviour
target: rust
world: open
prefix: REFRONT
depends: [regexp-matcher]
sources: [upstream:ecma262-regexp-literal-lex, upstream:ecma262-regexp-literal, upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-construction]
---

# RegExp literal scanner and strict pattern frontend, version 1

## Contract

The safe Rust library `pigiron-regexp-frontend` depends on
`pigiron-regexp-matcher`. It handles lexical token boundaries and restricted
pattern admission. The Script parser chooses lexical goals. The frontend
neither constructs guest objects nor reads their fields.

~~~rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Units { pub start: u32, pub end: u32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Literal { pub body: Units, pub flags: Units, pub end: u32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slash { Comment, Division { end: u32 }, Literal(Literal) }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal { Div, RegExp }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unchecked { NamedCapture, NamedReference, Property, UnicodeSets }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource { Fuel, Source, Depth, Program, Allocation }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Boundary, Lexical, Flags, Pattern,
    Unchecked(Unchecked), Deferred(matcher::Feature),
    Resource(Resource),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event { Lex, Flag, Decode, Consume, CompareDigit, CheckReference, Emit, Project }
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

`matcher` is the library providing REMATCH. `Admitted` owns its normalized
terms and class members and borrows neither source nor identifier data.
The caller retains the exact source and flag slices when needed. Offsets are
half-open UTF-16 code-unit coordinates relative to the supplied slice.
The trusted provider implements exact Unicode 16.0 `ID_Continue` from the
[`DerivedCoreProperties.txt` pin](../registries/strict-parse-slice.md)
with total deterministic bounded work per call.
It returns false for out-of-domain values and surrogate code points.
The same provider identity applies to both operations. XID_Continue, Rust
identifier syntax and host locale predicates do not implement this interface.

## Requirements

- **REFRONT-GOAL-1** — Call `scan_slash` on the suffix starting at a slash.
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
- **REFRONT-LEX-1** — In RegExp goal pay Lex for the opening delimiter. Scan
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
- **REFRONT-FLAGS-1** — At entry to `admit`, reject lengths over 1,048,576
  units in either slice as Resource(Source) before events. Visit flags in
  original order, one Flag per unit before testing it. Empty flags select
  Unit with every flag clear and pay zero Flag events. The only valid units
  are ASCII `d g i m s u v y`, with bit numbers 0 to 7 in that order.
  Invalid units, duplicates and a second member of the u/v pair are Flags.
  After all flags pass, v yields Unchecked(UnicodeSets), with no claim
  about the body. The remaining options map u to Unicode and its absence
  to Unit, with i, m and s mapped directly. d, g and y remain caller metadata.
- **REFRONT-PATTERN-1** — Prepare the body after flags pass, paying Decode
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
- **REFRONT-ESCAPE-1** — In both modes parse \f, \n, \r, \t, \v, \c followed
  by an ASCII letter (letter value modulo 32), \0 with no following
  decimal digit, \x followed by exactly two hex digits, and \u followed
  by exactly four hex digits. The four digits in Unit form one unit.
  In Unicode parse \u{CodePoint} with one or more hex digits, no separator,
  and exact value at most 0x10FFFF. Surrogate values are allowed.
  In Unicode only, a four-digit lead-surrogate escape immediately followed
  by a four-digit trail-surrogate escape forms one code point according to
  RegExpUnicodeEscapeSequence. Do not combine raw and escaped pieces or
  brace escapes with adjacent escapes. In Unicode an identity escape
  admits a SyntaxCharacter or slash, with class-specific \- also admitted.
  In Unit an identity escape admits a code point outside Unicode
  ID_Continue, including slash and literal dash. The special escapes take
  precedence. Unknown escape letters and malformed intended escapes
  become Pattern when no production applies. In particular, Unit \p
  and \P are Pattern, and \k outside a class requires a GroupName.
  Unit permits an identity escape for a line terminator in a constructor
  pattern if that code point is outside ID_Continue.
- **REFRONT-CLASS-1** — In a non-v class, the leading unescaped ^ sets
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
  a character endpoint in either continuation. Reject ranges with a set
  endpoint or reversed endpoints in both modes. These tests use decoded
  character values before case canonicalization. Visit members in source order, without deduplication.
- **REFRONT-CONTROL-1** — Recognize lookahead and lookbehind openers as
  assertions and validate their entire child disjunction and closing
  delimiter. Recognize scoped i/m/s modifier groups as atoms, checking
  repetitions within a list, overlap between lists and a nonempty
  combined list when the minus is present. Consume modifier letters,
  an optional minus, and the required colon before these checks.
  `(?:` is a noncapturing group.
  At a nonzero DecimalEscape outside a class, consume all consecutive
  ASCII decimal digits. After the entire body parses, check each numeric
  reference in source order against the total number of capturing
  parentheses, including those under lookaround and modifiers.
  A reference to a later group is eligible. Return Pattern for an
  out-of-range reference. After syntax and early errors, lookaround,
  modifiers and eligible numeric references are genuine deferrals.
- **REFRONT-UNCHECKED-1** — Beyond v, stop at the first recognized unchecked
  introducer encountered by the grammar. Consume its introducer before
  returning Unchecked: `(?<` in atom position excluding `(?<=` and
  `(?<!`, `\k<` in atom position, and `\p{` or `\P{` in Unicode mode
  where a CharacterClassEscape is allowed. No body following the
  introducer is inspected by grammar parsing in this version. `(?<`
  at EOF and `\p{` at EOF are therefore Unchecked. `\k` without `<`
  and Unicode `\p` without `{` are Pattern. A recognized Unchecked
  result claims neither full-pattern validity nor invalidity. Raw lexical
  failures and flag errors are still determined before these branches.
- **REFRONT-DECIMAL-1** — Consume the maximal run of ASCII digits at each
  quantifier bound, rejecting a missing required bound or delimiter,
  and permitting leading zeroes. Represent arbitrary values as an
  empty span for zero or a retained significant-digit span within
  the prepared source. Validation compares significant lengths, then
  equal-length significant digits left to right through the first
  difference. Apply this after consuming the closing brace and before
  consuming a lazy suffix. Any reversed bounds yield Pattern including
  bounds beyond machine word width. A singleton bound needs no
  comparison with itself, and an absent maximum means infinity.
  Compare numeric references against the capture count by the same
  method, using its ASCII decimal representation. Only after integer
  syntax and ordering succeed, classify an otherwise valid quantifier
  as Deferred(RepeatBound) when either finite value exceeds 65535.
  Determine this threshold by accumulating a saturated value capped at
  65536 during the digit run. Apply an analogous saturating accumulation
  capped at 0x110000 to detect out-of-range brace hex escapes.
  Consume the maximal hex digit run, then check the CodePoint value before
  consuming the closing brace. An empty run or a value above 0x10FFFF
  yields Pattern without consuming the closing brace. Saturated
  values never stand in for the exact integer when determining ordering.
- **REFRONT-NORMAL-1** — Resolve concrete grammar failures as encountered
  and check numeric references after successful complete parsing. Only
  then return the first genuine deferral by introducer source offset:
  Backreference, Lookaround, Modifiers or RepeatBound. Successful
  normalization uses the matcher tree tags and strips noncapturing
  groups. Collect the immediate terms and alternatives of each
  disjunction in source-ordered lists, then encode each list as a
  left-associated binary tree. A nested disjunction defines its own
  lists, including when its noncapturing group is stripped. A singleton
  list introduces no tag and an empty alternative gets Empty.
  A quantified atom gets Repeat before its child. Captures get Capture
  before their child and therefore keep left-parenthesis numbering.
  A standalone class escape gets a nonnegated Class with one member.
  No canonicalization or optimization alters the output. Admit stores
  owned term records and immutable owned class members. No admitted tree
  contains a Deferred term.
- **REFRONT-PROJECT-1** — On each call to terms, project the normalized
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
  returns. Apply frontend projection debits to the shared ingress or
  guest budget before invoking the matcher with the remaining balance.
- **REFRONT-WORK-1** — Frontend events cost one before their associated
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
  comparisons under REFRONT-DECIMAL-1. Use CheckReference before each
  post-parse numeric-reference check. Pay Emit before visiting each
  output term and each class member in matcher validation order.
  Syntax operations that take more than bounded work require these events.
  In particular, no repeated subtrees, rescanning long digits or repeated
  flattening of nested groups. Failed calls return no partial token or
  admitted result. Fuel, capacity, resource and syntax errors are
  returned at their designated action, before later work.
- **REFRONT-LIMIT-1** — In scanner operations permit at most 1,048,576
  consumed units total, including delimiters and flags, excluding following
  source. Check before the Lex that would cross that cap. Within
  admission permit depth 256 of open groups, including noncapturing,
  asserting and modifier groups. Test after consuming a recognized
  opener before creating the frame. Use iterative parsing with storage
  linear in consumed input and output. Cap normalized output at 1024
  terms, 64 captures and 1024 members in a class, inclusive. Check
  before writing the item that would exceed its limit, after its Emit.
  These output limits apply only after syntax checks and deferral
  selection. Allocations must be fallible, bounded by these quotas and
  performed after the initiating event. An allocation failure ends
  the operation without retry. A resource failure makes no syntax claim.

## Vectors

Backslashes in the table denote raw pattern units. Syntax claims come from the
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
| Empty, `a/b`, `a\|`, `[]`, `[^]` | Admit as Empty, Seq(Seq(a,/),b), Alt(a,Empty), empty Class and complemented empty Class, respectively. |
| `[a-b-c]`, `[--a]`, `[a-\d]`, `[z-a]` | Both modes yield range a–b then singleton dash and c, range dash–a, P, and P, respectively. |
| `\cZ`, `[\b]`, `[\B]`, `\01`, `\q` | U+001A, class singleton U+0008, P, P, P. Both modes. |
| `[\-]`, `\-` | First is accepted in both modes. Second is accepted in Unit and P with u. |
| `[D83D DE00 D800]`, `\uD83D\uDE00`, `\u{D83D}\uDE00` | In u, respectively code points 1F600 and D800, one literal 1F600, and two literals D83D and DE00. The first two use separate surrogate literals in Unit. |
| `a{000065535}`, `a{65536}`, `a{999999999999999999999,0001}` | Admitted bound 65535, Deferred(RepeatBound), P. |
| `\1(a)`, `\2(a)`, `(?=(a))\1`, `(?=a)*`, `(?i-mi:a)` | Deferred(Backreference), P, Deferred(Lookaround), P, P. |
| `(?=a)[z-a]`, `a{65536})` | P in each despite an earlier genuine deferral candidate. |
| `(?<x`, `\k<x`, `\p{wrong}` / u, `[` / v, `[` / uv | Unchecked(NamedCapture), Unchecked(NamedReference), Unchecked(Property), Unchecked(UnicodeSets), Flags. |
| Constructor body `a`, flags `i` | Flag Decode Consume Emit. Three fuel returns Resource(Fuel) with those first three events. Four succeeds. |
| Constructor body `a{12,19}`, no flags | Eight Decode, eight Consume, two CompareDigit, two Emit. Budget 17 fails before the second CompareDigit. |
| Constructor body `\1(a)`, no flags | Five Decode, five Consume, CheckReference, CompareDigit, then Deferred(Backreference). Budget 10 fails before CheckReference and budget 11 fails before CompareDigit. Budget 12 gives the deferral. |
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
pays five validation and five build events. A shared balance of 12 at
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

Script-level goal witnesses for the integrating parser include
`if (true) /x/.test("x");`, `(12) / 3 / 2`, `a /= 2`,
`a = b\n/x/g.exec(c)`, `function f() { return\n/x/; }`, and the template
interpolation below. Here `\n` denotes a source line break.

~~~js
`x${/x/.test("x")}`
~~~

In the first and last, slash opens a literal. After the parenthesized
expression and in the assignment it is division syntax. The newline
following b preserves division. The newline after return ends that
statement and the slash opens an expression statement.

## Decisions

See the [frontend decision](../decisions/regexp-frontend-v1.md) for
admission boundaries and independent verification.

## Open questions

The successor registry must bind the pinned identifier table to the provider,
connect token goals to the Script parser, assign guest constructor failure
policy and publish the integrated work schedule and native tuple. The guest
profile decision tracks interior-surrogate projection separately.
