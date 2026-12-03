---
id: regexp-matcher
kind: behaviour
target: rust
world: open
prefix: REMATCH
depends: []
sources: [upstream:ecma262-regexp-compile, upstream:ecma262-regexp-execution, upstream:ecma262-regexp-pattern]
---

# Ordered RegExp matcher, version 1

## Contract

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Unit, Unicode }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options { pub mode: Mode, pub i: bool, pub m: bool, pub s: bool }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set { Digit, Word, Space }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Member { Range(u32, u32), Set(Set), NotSet(Set) }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Backreference, NamedGroup, Lookaround, Modifiers, Property, UnicodeSets,
    RepeatBound,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Term<'a> {
    Empty, Seq, Alt, Capture,
    Repeat { min: u32, max: Option<u32>, lazy: bool },
    Literal(u32), Dot, Class { negate: bool, members: &'a [Member] },
    Begin, End, WordBoundary { negate: bool }, Deferred(Feature),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource { Fuel, Input, Program, Scratch, Allocation }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidProgram, Boundary, Deferred(Feature), Resource(Resource),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    ValidateTerm, ValidateMember, BuildTerm, BuildMember, Decode,
    Start, Init, Visit, Read, Compare, Member, Variants, Candidate,
    Fork, Resume, Repeat, Enter, Progress, Clear, Save, Accept, Emit,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span { pub start: u32, pub end: u32 }
pub struct Program { /* private */ }
pub struct Input { /* private */ }
pub struct Matched { /* private */ }
pub struct Meter<'a> { /* private */ }

pub trait Canonicalize16 {
    fn canonicalize(&self, mode: Mode, ch: u32) -> u32;
    fn variants(&self, mode: Mode, ch: u32, out: &mut [u32; 4]) -> usize;
}
impl<'a> Meter<'a> {
    pub fn new(fuel: u64, trace: Option<&'a mut [Event]>) -> Self;
    pub fn spent(&self) -> u64;
    pub fn remaining(&self) -> u64;
}
impl Input {
    pub fn len(&self) -> u32;
    pub fn is_empty(&self) -> bool;
    pub fn unit_offset(&self, boundary: u32) -> Option<u32>;
}
impl Matched {
    pub fn span(&self) -> Span;
    pub fn captures(&self) -> &[Option<Span>];
}
pub fn compile(terms: &[Term<'_>], options: Options, meter: &mut Meter<'_>)
    -> Result<Program, Error>;
pub fn prepare(units: &[u16], mode: Mode, meter: &mut Meter<'_>)
    -> Result<Input, Error>;
pub fn attempt(program: &Program, input: &Input, start: u32,
    canonicalize: &dyn Canonicalize16, meter: &mut Meter<'_>)
    -> Result<Option<Matched>, Error>;
pub fn search(program: &Program, input: &Input, start: u32,
    canonicalize: &dyn Canonicalize16, meter: &mut Meter<'_>)
    -> Result<Option<Matched>, Error>;
```

The generated unit is the safe Rust library crate `pigiron-regexp-matcher`
at `gen/regexp-matcher/`, with the Rust target's normal check entry point.
The library has no dependencies. The signatures omit bodies.
Program and Input own their data and remain usable after their source slices
are dropped. A returned match owns its spans. The canonicalization provider
is a trusted data dependency of the caller. Only Version 1 semantics are
specified for the normalized program, coordinates and event stream.

## Requirements

- **REMATCH-PARSE-1** — Compile reads a single nonempty prefix tree.
  Seq and Alt have two children, Capture and Repeat one, all other terms zero.
  Walk in slice order. An initially empty slice, trailing term after the root
  closes, or missing child is InvalidProgram. Each present term receives
  ValidateTerm before testing for trailing term or validating its fields.
  After a Class tag, visit members in order with ValidateMember before checking
  fields. Ranges are inclusive. Reject reversed ranges, literal and range
  endpoints outside the mode's domain, or Repeat with min greater than its
  finite max as InvalidProgram. The domains include the surrogate range and
  are 0 through FFFF in Unit and 0 through 10FFFF in Unicode (hexadecimal).
  Capture identifiers are implicit, zero-based and assigned in prefix order.
  The parser visits the entire tree before reporting Deferred, selecting the
  earliest Deferred term or Repeat with a bound greater than 65535 in prefix
  order. The latter maps to Deferred(RepeatBound). For a deferred construct
  with children or payload, the frontend supplies a Deferred leaf for the
  whole construct. No executable Program can contain a Deferred term.
- **REMATCH-LIMIT-1** — The program accepts at most 1024 terms, 64 captures
  and 1024 members in any individual class. The input permits 1,048,576 source
  units inclusive. Oversized term slices or source inputs return
  Resource(Program) or Resource(Input), respectively, before events. Check
  class member count immediately after ValidateTerm and before ValidateMember.
  Check capture count immediately after ValidateTerm. Crossing either program
  limit returns Resource(Program), even if a later term would be invalid.
  A tree with at most 1024 terms permits depth up to 1024, including all unary
  chains. Infinite repetition has no numeric counter overflow: saturate the
  number of completed iterations at min once min is satisfied. Use exact
  completed counts for finite repetitions.
- **REMATCH-BUILD-1** — Only after validation succeeds without deferral, build
  owned program state in prefix order with BuildTerm once per term and
  BuildMember once per class member, in class order immediately after its
  BuildTerm. This includes indexing extents and assigning captures or
  equivalent bounded bookkeeping. The nested captures of a Repeat are all
  captures in its child subtree, ordered by capture identifier. There is no
  requirement to persist a built Program.
- **REMATCH-UTF16-1** — In Unit mode, prepare one character per source unit.
  In Unicode mode, combine an adjacent high then low surrogate using
  `0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)`; every other unit,
  including lone surrogates, forms one character. Prepare pays Decode once per
  produced character before reading the one or two units and appending its
  entry. `len` counts characters, `is_empty` means len is zero,
  and `unit_offset(k)` gives the number of source units before boundary k
  for 0 ≤ k ≤ len, otherwise None. A mode mismatch or start greater than len
  returns Boundary before any event. Positions zero and len are valid for every
  valid input. Every result is a half-open character-boundary span in this same
  Input. The full span starts at the successful attempt's start. No input API
  accepts a UTF-16 guest probe or maps interior UTF-16 offsets to boundaries.
- **REMATCH-ORDER-1** — Each attempt pays Start then Init for each capture
  slot in ascending order and starts with all slots undefined.
  Execute the root with cursor at start and with implicit acceptance
  continuation. Use the following depth-first continuation order.
  Pay Visit on entry to each term, including Seq, Alt, Capture, Repeat and
  Empty. Empty continues. Seq runs the left child with the right child
  prepended to the continuation. Alt pays Fork to save the right child with
  current cursor, captures and continuation, then enters the left child.
  Failed predicates or continuations resume the newest saved choice with
  one Resume and all its saved logical state restored. With no choices left,
  return None with no additional event. The first success discards all saved
  choices. Pay Accept followed by one Emit for each capture slot in capture
  order before returning Some, preserving undefined slots. Search executes
  complete fresh attempts at start through len inclusive in increasing order
  until one returns Some or Error. A search returning None has tried len,
  even for a nonnullable program. No extra search event or prefilter applies.
- **REMATCH-CAPTURE-1** — Save the current cursor locally at Capture entry,
  run its child, then pay Save to write Some(entry..current) to the capture
  slot before the parent continuation. This includes empty captures.
  Save is repeated on each alternative success reaching that close.
  Resume restores exactly the state of its saved choice, including capture
  open positions in the saved continuation. An entered repetition iteration
  clears all slots in its child subtree, paying Clear for each slot in
  ascending order even when already undefined. On a failed or abandoned
  iteration, its writes and clears are restored by Resume where applicable.
- **REMATCH-REPEAT-1** — After Visit on a Repeat, initialize its completed
  count to zero, and pay Repeat at each decision (including the initial one).
  Exit is available if count ≥ min. Enter is available if max is absent or
  count < max. If both are available, pay Fork; put the exit continuation on
  the choice stack and enter first for greedy, or put the enter action on the
  choice stack and exit first for lazy. If only one is available, take it
  directly. Exit runs the enclosing continuation. Enter pays Enter, clears
  its nested capture slots, and runs the child with an iteration-close
  continuation. At that close pay Progress, then reject this path if the
  cursor is unchanged and the count before this iteration was already ≥ min;
  otherwise increment count under REMATCH-LIMIT-1 and run the next decision.
  This rejection can backtrack inside the child before attempting an earlier
  exit. Required empty iterations are allowed. A finite maximum, including
  zero, prevents entry after that count.
- **REMATCH-ATOM-1** — After Visit, Literal, Dot and Class each pay Read and
  fetch the character at cursor or fail at len. Literal then pays Compare and
  tests its value against the fetched character, by equality of their
  canonicalized values when i is set and by integer equality otherwise. Dot
  has no Compare event and admits every fetched character except line
  terminators when s is false. Line terminators are LF, CR, 2028 and 2029
  (hexadecimal except the named characters). Class tests members in order,
  paying Member for each consulted member. For a Range with i set, pay
  Variants and ask the provider for the fetched character's equivalence list.
  Visit its entries in returned order, paying Candidate before each numeric
  inclusive-range test, stopping at the first hit. For a Range with i clear,
  test just the fetched character, paying one Candidate. A first hit makes the
  member true. With no hit the member is false. These rules apply even when
  the class has only one member or the range has equal endpoints. A Set member applies REMATCH-SET-1; NotSet complements
  that member. Stop on the first true member, with result false if none
  succeeds. Complement the union result if negate is true. On success the
  consuming term advances exactly one character, then runs its continuation.
- **REMATCH-SET-1** — Digit means U+0030 through U+0039. Space is precisely
  U+0009, U+000A, U+000B, U+000C, U+000D, U+0020, U+00A0, U+1680,
  U+2000 through U+200A, U+2028, U+2029, U+202F, U+205F, U+3000, U+FEFF.
  Word means ASCII letters, digits and underscore. With both Unicode mode
  and i, Word also admits a character whose canonicalized value is an ASCII
  letter, digit or underscore. No extra events apply within these predicates.
- **REMATCH-ASSERT-1** — Begin at cursor zero and End at cursor len succeed
  with no Read. Otherwise with m false these assertions fail with no Read.
  With m true pay Read and check the preceding character for Begin and the
  following character for End, testing for a line terminator. WordBoundary
  pays Read for predecessor then for successor, even when either is outside
  the input. Each absent character is nonword; each present character uses
  Word. Succeed if the results differ, or if they are equal when negate is
  true. Assertion success preserves the cursor and runs its continuation.
- **REMATCH-CASE-1** — With i false the provider has zero invocations.
  With i true, each Literal Compare invokes canonicalize on the fetched
  character and then the pattern character, even if they are equal.
  Each Variants event invokes variants once. Its return count is 1 through 4.
  The first count entries are exactly the distinct characters in the mode's
  domain whose canonicalized value equals that of the input character,
  including the input character, in strictly increasing numeric order.
  Remaining output entries are unspecified. Both provider methods must
  respect this contract. The contract for nonconforming providers makes no
  matching or resource guarantee. A Word test calls the provider once only when i is true,
  mode is Unicode and the present character is outside ASCII Word.
  Mode Unit takes Unicode 16 Default Case Conversion uppercase if the result
  is exactly one UTF-16 code unit and does not map a non-ASCII unit to
  ASCII, or returns the original unit. Mode Unicode applies the single
  common/simple case fold in Unicode 16 CaseFolding, excluding full and
  Turkic mappings, with identity for an absent mapping. Surrogates map to
  themselves. A conforming provider is total, side-effect-free, deterministic,
  bounded per call and installed from independently reviewed pinned data.
  Its [Unicode table contract](../registries/regexp-unicode-16.md) bounds the work inside the provider.
- **REMATCH-WORK-1** — Each named event costs exactly one. Before its action,
  test remaining fuel; return Resource(Fuel) if zero, with no event recorded
  and no action taken. Otherwise decrement remaining and append that event
  to the optional caller trace while there is space, overwriting from
  index zero on the first debit. Meter creation leaves the buffer untouched.
  Beyond trace capacity, continue charging
  without storing; no trace event is asynchronous. Initially spent is zero;
  spent equals initial fuel minus remaining. Trace and spent are cumulative
  across operations using the same meter. A partial compile, prepare or
  match result is never returned. Each API returns the first error in its
  specified operation order. Dropping internal temporary state and reading
  returned results are unmetered. No cache, table shortcut or optimization
  changes the event sequence or outcomes at any fuel boundary.
- **REMATCH-SCRATCH-1** — Cap pending choices at 4096 and the continuation
  entries in any single logical state at 2049, counting saved Capture close,
  Seq right-child and iteration-close actions but excluding implicit Accept.
  Check the choice ceiling after debit for Fork, before saving a new choice.
  Check continuation growth after the triggering term's Visit or Enter, before
  its push. On overflow return Resource(Scratch) without backtracking. Use
  safe Rust, iterative processing, no host stack recursion or per-event
  unbounded physical processing. An implementation may share stack tails
  and represent register restore differently, provided state and events are
  equivalent. Program-sized bookkeeping is bounded by the program limits.
  Storage reservations that fail return Resource(Allocation), without retry
  or guest effects. Pay the event requiring a reservation before attempting it;
  capacity growth and deallocation introduce no additional trace events.

## Vectors

Notation `L(x)` gives Literal of ASCII x, `R(min,max,lazy)` gives Repeat,
`*` in a maximum means None, and prefix terms are shown in array order.
Use the identity canonicalizer for the i=false rows.

| Requirements | Independently evaluated expectation |
| --- | --- |
| REMATCH-PARSE-1 | `[Seq, Deferred(Property), Literal(0x10000)]` in Unit is InvalidProgram after three ValidateTerm. Replacing the literal with Empty gives Deferred(Property) with the same trace. Replacing Seq with Alt does not affect either classification. |
| REMATCH-LIMIT-1 | 1025 Empty terms yield Resource(Program) at zero fuel. Exactly 1024 terms comprising 1023 Capture-free unary repeats and Empty validate and build. A 65th nested Capture reaches Resource(Program) after 65 ValidateTerm. |
| REMATCH-BUILD-1 | `[Class { negate:false, members:[Range(1,2), Set(Word)] }]` emits ValidateTerm, ValidateMember, ValidateMember, BuildTerm, BuildMember, BuildMember. Five fuel yields Resource(Fuel) and the length-five prefix. |
| REMATCH-UTF16-1 | For [D83D DE00 D800], offsets are [0,1,2,3] in Unit and [0,2,3] in Unicode. Unicode dot at start 1 returns 1..2, start 2 returns None, and start 3 returns Boundary. |
| REMATCH-ORDER-1 | `[Seq, Capture, Alt, L(a), Seq, L(a), L(a), L(b)]` on aab matches 0..3 with capture 0..2. The longer branch is reached only by failing the continuation from the first branch. |
| REMATCH-CAPTURE-1 | `[R(1,*,false), Capture, Alt, L(a), Capture, L(b)]` on ba returns 0..2, [Some(1..2), None]. `[Alt, Seq, Capture, L(a), L(c), Seq, L(a), L(b)]` on ab returns 0..2, [None]. |
| REMATCH-REPEAT-1 | `[R(0,*,false), Capture, Empty]` on empty returns 0..0, [None]; change min to 1 to obtain 0..0, [Some(0..0)]. For `[R(1,*,lazy), L(a)]` on aaa end is 1 when lazy, 3 otherwise. |
| REMATCH-ATOM-1 | Class with members [Range(a,c), Range(x,z)] matches b with one Member and one Candidate under i=false. With iu and Unicode 16 provider, B matches with one Member, one Variants(B) and two Candidate (B, b in order). Dot on LF fails unless s. |
| REMATCH-SET-1 | U+FEFF is Space and U+0085 is not. U+212A is Word in iu with Unicode 16 canonicalization and fails Word otherwise. |
| REMATCH-ASSERT-1 | End starting before final LF fails when m=false. In m=true, Begin at boundary 2 of CR LF x succeeds. WordBoundary at 1 of a! succeeds. WordBoundary on empty always pays both Read events and matches only with negate. |
| REMATCH-CASE-1 | Compare Unit U+212A to ASCII k under i fails; Unicode under i succeeds. Unit U+017F to ASCII s under i fails; Unicode under i succeeds. Unit U+00DF to ASCII S fails. |
| REMATCH-WORK-1 | On ab, search for `L(b)` from 0 emits Start Visit Read Compare Start Visit Read Compare Accept. Budget 8 returns Resource(Fuel) after the second Compare; budget 9 returns 1..2. An anchored attempt at end emits Start Visit Read only and returns None. |
| REMATCH-SCRATCH-1 | Anchored greedy `[R(0,*,false), L(a)]` on 4096 copies of a, with sufficient fuel, fails Resource(Scratch) at event 28676, the Fork at count 4096. Lazy form on the same input succeeds at 0..0 before entering the child. |

For a second exact trace, `[R(0,*,false), Capture, Empty]` on empty emits
Start Init Visit Repeat Fork Enter Clear Visit Visit Save Progress Resume
Accept Emit. Budget 13 fails before Emit; budget 14 succeeds with undefined
capture. For a Class attempted at cursor len, Read occurs and member events
are absent because the attempt fails before consultation.

## Decisions

The [native matcher boundary](../decisions/regexp-matcher-v1.md) defines its
normalization and deployment interface. The normalized terms and prepared
input are guest-derived, so limits and validation apply at this typed boundary.

## Open questions

None for the matcher boundary.
