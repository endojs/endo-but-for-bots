---
id: regexp-matcher-properties-v3
kind: behaviour
target: rust
world: closed
prefix: REMPROP
depends: [regexp-matcher-lookahead-v2, regexp-property-data]
sources: [upstream:ecma262-regexp-compile, upstream:ecma262-regexp-execution, upstream:ecma262-regexp-pattern]
---

# Native RegExp matcher with Unicode property operands

## Contract

```rust
pub use pigiron_regexp_matcher_lookahead_v2::{
    Canonicalize16, Error, Feature, Mode, Options, Resource, Set, Span,
};
pub use pigiron_regexp_property_data::PropertyId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassMember {
    Range(u32, u32), Set(Set), NotSet(Set),
    Property { property: PropertyId, negate: bool },
}
pub use ClassMember as Member;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Term<'a> {
    Empty, Seq, Alt, Capture,
    Repeat { min: u32, max: Option<u32>, lazy: bool },
    Literal(u32), Dot, Class { negate: bool, members: &'a [ClassMember] },
    Begin, End, WordBoundary { negate: bool }, Deferred(Feature),
    LookAhead { negate: bool }, Backreference { slot: u32 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    ValidateTerm, ValidateMember, BuildTerm, BuildMember, Decode,
    Start, Init, Visit, Read, Compare, Member, Variants, Candidate,
    Fork, Resume, Repeat, Enter, Progress, Clear, Save, Accept, Emit,
    ValidateReference, LookEnter, LookDiscard, LookPass, LookFail, RefSlot, RefPair,
}
pub struct Program { /* private */ }
pub struct Input { /* private */ }
pub struct Matched { /* private */ }
pub struct Meter<'a> { /* private */ }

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

The generated crate is `pigiron-regexp-matcher-properties-v3`.
Its re-exports are the exact locked v1 types, so a caller can pass the same
options, built-in set identities and provider, and inspect errors and spans in the same
types. The successor owns `Term`, `Event`, `Program`, `Input`, `Matched`
and `Meter`, and extends the class member domain with `ClassMember`.
`Member` is an alias for this successor member type. Trusted Rust callers provide typed normalized trees and UTF-16
slices, which can contain guest-derived values. The prepared input, program and
match results own their data. Parser grammar, source escapes, guest operations
and profile routing are separate boundaries.

## Requirements

- **REMPROP-PARSE-1** — Compile reads a single nonempty prefix tree.
  Seq and Alt have two children. Capture, Repeat and LookAhead have one.
  All other terms have zero children. LookAhead is valid anywhere a term is
  valid, including directly under Repeat in the normalized tree.
  Walk in slice order. An initially empty slice is InvalidProgram without a debit.
  A trailing term after the root closes or a missing child at the end
  of the slice is InvalidProgram. Each present term receives
  ValidateTerm before testing for a trailing term.
  Reject a trailing term immediately, before inspecting its fields or applying its field quotas.
  After a Class tag, visit members in order with ValidateMember before checking
  fields. Ranges are inclusive. Reject reversed ranges, literal and range
  endpoints outside the mode's domain, or Repeat with min greater than its
  finite max as InvalidProgram. The domains include the surrogate range and
  are 0 through FFFF in Unit and 0 through 10FFFF in Unicode (hexadecimal).
  After its ValidateMember, a Property member in Unit mode returns InvalidProgram;
  in Unicode mode the opaque PropertyId establishes validity of the property identity.
  Capture identifiers are implicit, zero-based and assigned in prefix order.
  After all structural and field checks and program quotas succeed, validate
  backreferences in prefix order, visiting only the recorded references.
  Pay ValidateReference before checking that the zero-based slot is less
  than the final capture count. An out-of-range slot returns InvalidProgram.
  A reference may precede its target or occur within it. Captures in both
  polarities of LookAhead count in ordinary prefix order. This postpass
  follows validation of all terms and members, precedes Deferred selection
  and Build, and emits no events for a tree without Backreference.
  After the postpass succeeds, report Deferred if applicable, selecting the
  earliest Deferred term or Repeat with a bound greater than 65535 in prefix
  order. The latter maps to Deferred(RepeatBound). For a deferred construct
  with children or payload, the frontend supplies a Deferred leaf for the
  whole construct. No executable Program can contain a Deferred term.
- **REMPROP-LIMIT-1** — The program accepts at most 1024 terms, 64 captures
  and 1024 members in any individual class. The input permits 1,048,576 source
  units inclusive. Oversized term slices or source inputs return
  Resource(Program) or Resource(Input), respectively, before events. Check
  the member count of an in-tree Class immediately after ValidateTerm and before ValidateMember.
  Check the count of an in-tree Capture immediately after ValidateTerm. Crossing either program
  limit returns Resource(Program), even if a later term would be invalid.
  A tree with at most 1024 terms permits depth up to 1024, including all unary
  chains. Infinite repetition has no numeric counter overflow: saturate the
  number of completed iterations at min once min is satisfied. Use exact
  completed counts for finite repetitions.
- **REMPROP-BUILD-1** — Only after validation succeeds without deferral, build
  owned program state in prefix order with BuildTerm once per term and
  BuildMember once per class member, in class order immediately after its
  BuildTerm. This includes indexing extents and assigning captures or
  equivalent bounded bookkeeping. The nested captures of a Repeat are all
  captures in its child subtree, ordered by capture identifier. There is no
  requirement to persist a built Program.
- **REMPROP-UTF16-1** — In Unit mode, prepare one character per source unit.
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
- **REMPROP-ORDER-1** — Each attempt pays Start then Init for each capture
  slot in ascending order and starts with all slots undefined.
  Execute the root with cursor at start and with implicit acceptance
  continuation. Use the following depth-first continuation order.
  Pay Visit on entry to each term, including Seq, Alt, Capture, Repeat and
  Empty. Empty continues. Seq runs the left child with the right child
  prepended to the continuation. Alt pays Fork to save the right child with
  current cursor, captures and continuation, then enters the left child.
  Failed predicates or continuations resume the newest choice in the current scope with
  one Resume and all its saved logical state restored. With no choices left,
  return None with no additional event at the root, or resolve the child
  failure under REMPROP-ASSERTION-1 in an assertion scope. The first root
  success discards all saved choices without further discard events. Pay Accept followed by one Emit for each capture slot in capture
  order before returning Some, preserving undefined slots. Search executes
  complete fresh attempts at start through len inclusive in increasing order
  until one returns Some or Error. A search returning None has tried len,
  even for a nonnullable program. No extra search event or prefilter applies.
- **REMPROP-CAPTURE-1** — Save the current cursor locally at Capture entry,
  run its child, then pay Save to write Some(entry..current) to the capture
  slot before the parent continuation. This includes empty captures.
  Save is repeated on each alternative success reaching that close.
  Resume restores exactly the state of its saved choice, including capture
  open positions in the saved continuation. An entered repetition iteration
  clears all slots in its child subtree, paying Clear for each slot in
  ascending order even when already undefined. On a failed or abandoned
  iteration, its writes and clears are restored by Resume where applicable.
- **REMPROP-REPEAT-1** — After Visit on a Repeat, initialize its completed
  count to zero, and pay Repeat at each decision (including the initial one).
  Exit is available if count ≥ min. Enter is available if max is absent or
  count < max. If both are available, pay Fork; put the exit continuation on
  the choice stack and enter first for greedy, or put the enter action on the
  choice stack and exit first for lazy. If only one is available, take it
  directly. Exit runs the enclosing continuation. Enter pays Enter, clears
  its nested capture slots, including slots within either polarity of
  LookAhead, and runs the child with an iteration-close
  continuation. At that close pay Progress, then reject this path if the
  cursor is unchanged and the count before this iteration was already ≥ min;
  otherwise increment count under REMPROP-LIMIT-1 and run the next decision.
  This rejection can backtrack inside the child before attempting an earlier
  exit. Required empty iterations are allowed. A finite maximum, including
  zero, prevents entry after that count.
- **REMPROP-ATOM-1** — After Visit, Literal, Dot and Class each pay Read and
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
  the class has only one member or the range has equal endpoints. A Set member applies REMPROP-SET-1; NotSet complements
  that member. A Property member applies REMPROP-PROPERTY-1 and
  REMPROP-PROPERTYWORK-1. Stop on the first true member, with result false if none
  succeeds. Complement the union result if negate is true. On success the
  consuming term advances exactly one character, then runs its continuation.
- **REMPROP-PROPERTY-1** — A property escape projects to one Property member
  in its bracket class or to a single-member unnegated Class term standing alone.
  A Property member with negate false succeeds if any candidate is in the
  registered raw property. With negate true it succeeds if any candidate is
  outside that property. Each candidate is a code point, including surrogates.
  The bracket class's own negate bit applies once to the union of all members.
  A property occupies one member position and costs one ValidateMember and
  one BuildMember in the ordinary class order. Build stores the typed
  identity and the inner negate bit. Keep empty and full properties as
  consuming operands and apply no range expansion, complement materialization
  or case closure.
- **REMPROP-PROPERTYWORK-1** — For a Class, charge Visit then Read before
  any member work. An available character reaches Member in source order.
  With i clear a reached Property pays one Candidate for that character.
  With i set, it pays Variants before calling the case provider once, then
  visits the returned equivalence list of at most four characters in order,
  paying Candidate before each. Each Candidate calls the bounded, immutable
  [property-data query](regexp-property-data.md) once; no other membership
  work is performed. Stop at the first satisfying candidate, then apply the
  ordinary class continuation or failure. For a standalone Property after
  Visit, end of input costs Read alone. With a present character the cost
  before continuation or ordinary failure is at most three further events
  with i clear or seven with i set, including Read. Every fuel shortage
  stops before recording or acting on that event.
- **REMPROP-SET-1** — Digit means U+0030 through U+0039. Space is precisely
  U+0009, U+000A, U+000B, U+000C, U+000D, U+0020, U+00A0, U+1680,
  U+2000 through U+200A, U+2028, U+2029, U+202F, U+205F, U+3000, U+FEFF.
  Word means ASCII letters, digits and underscore. With both Unicode mode
  and i, Word also admits a character whose canonicalized value is an ASCII
  letter, digit or underscore. No extra events apply within these predicates.
- **REMPROP-ASSERT-1** — Begin at cursor zero and End at cursor len succeed
  with no Read. Otherwise with m false these assertions fail with no Read.
  With m true pay Read and check the preceding character for Begin and the
  following character for End, testing for a line terminator. WordBoundary
  pays Read for predecessor then for successor, even when either is outside
  the input. Each absent character is nonword; each present character uses
  Word. Succeed if the results differ, or if they are equal when negate is
  true. Assertion success preserves the cursor and runs its continuation.
- **REMPROP-CASE-1** — With i false the provider has zero invocations.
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
- **REMPROP-WORK-1** — Each named event costs exactly one. Before its action,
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
- **REMPROP-SCRATCH-1** — Cap pending choices at 4096 across all active
  assertion scopes and the root. Check after Fork and before saving a
  choice. Cap continuation actions in each logical state at 2049, summing
  actions in the active and suspended parent scopes for that state.
  Count Seq right-child, Capture close and iteration-close actions.
  Implicit root acceptance and assertion success delimiters are excluded.
  Check continuation growth after the triggering Visit or Enter and before
  pushing. An assertion frame holds the entry cursor, entry captures,
  suspended continuation and the pending-choice count at entry. Cap frames
  on the running path at 1024. Check after LookEnter and before creating
  its frame. Every nested assertion is a strict descendant in the bounded
  program, so a syntactically valid tree has at most 1023 live frames.
  Cross a scratch limit with Resource(Scratch) without resuming a choice.
- **REMPROP-STORAGE-1** — Use safe Rust and iterative processing and
  teardown. Bound retained scratch by the program and input quotas and by
  the running state plus 4096 saved logical states. Each logical state
  contains at most 2049 continuation actions and 1024 frames, with at
  most 64 capture slots per active or saved register set. A shared
  representation must reclaim or reuse storage for released states so
  backing storage stays bounded by these quotas regardless of fuel and
  execution length. Each event permits quota-bounded control bookkeeping
  and only its specified input reads and provider calls. There is one
  LookDiscard debit for each discarded local choice on assertion success.
  Discarding a choice requires no reservation.
  Ownership movement, restoration and release do not otherwise require
  debits beyond their triggering events. Before any fallible reservation
  for an action, debit the triggering event and check its deterministic
  capacity limits. Failure returns Resource(Allocation) immediately without
  retry. The allocation strategy and environment-dependent occurrence of
  Resource(Allocation) are outside deterministic equivalence.
- **REMPROP-ASSERTION-1** — After Visit at LookAhead, pay LookEnter. Save
  the parent state and install the barrier at the current choice count.
  Start the child at the parent cursor with incoming capture values and a
  local success delimiter. Run forward using the same input, options and
  meter. Failure resumes only choices above this barrier, newest first,
  with ordinary Resume. At the first path to the local success delimiter,
  pay LookDiscard before popping each remaining local choice, newest
  first. Then pay LookPass. On exhausting local choices without reaching
  the delimiter, pay LookFail instead. LookPass and LookFail refer to the
  child outcome regardless of polarity. Each resolution pops exactly its
  own frame. Both outcomes restore the parent cursor and continuation
  including enclosing capture-open positions and iteration state.
  A positive assertion on LookPass adopts all child capture slots,
  preserving their actual spans, and runs the parent continuation.
  A negative assertion on LookFail restores all entry captures and runs
  the parent continuation. The other polarity/outcome combinations restore
  all entry captures and fail the parent path. A saved outer choice can
  restore pre-assertion state or execute the assertion afresh. A discarded
  child choice cannot be resumed. The local delimiter emits no Accept or
  Emit. Entry emits no Start or Init and considers only the exact parent
  cursor, including at the terminal boundary. Capture spans can extend
  beyond the full match end.
- **REMPROP-REFERENCE-1** — After Visit at Backreference, pay RefSlot
  before reading the completed capture slot. An open capture position in
  the continuation does not change this slot. An undefined slot succeeds
  at the same cursor. A defined slot holds a half-open span. Compute
  its length in prepared characters. If length exceeds input length minus
  cursor, fail within RefSlot before reading either slice. Otherwise
  compare pairs from the two slice starts in increasing offset order,
  including when the slices overlap. Pay RefPair before reading each pair.
  With i set, call canonicalize on the captured character first and the
  candidate second, even when equal. Compare the results by integer
  equality. With i clear, compare the input characters by integer equality.
  Compare directly from the prepared input without allocating either slice,
  converting encodings or storing canonicalized characters in the capture.
  Stop at the first unequal pair and fail. On success advance the cursor
  by the captured length and continue, leaving captures intact. A defined
  zero-length capture needs no RefPair and retains its defined span.
- **REMPROP-TERMINATE-1** — Fuel, allocation and scratch errors at any
  assertion depth or in a reference abort the entire call. Only ordinary
  path failure invokes Resume or LookFail. Only ordinary child success
  invokes LookDiscard or LookPass. On error there is no further debit or
  attempt and no partial result. For trees consisting only of inherited
  tags and successful allocations, all deterministic outcomes and
  individual event sequences are identical to the locked
  [lookahead matcher](regexp-matcher-lookahead-v2.md).

## Vectors

Notation `L(x)` gives Literal of ASCII x, `R(min,max,lazy)` gives Repeat,
`*` in a maximum means None, and prefix terms are shown in array order.
Use the identity canonicalizer for the i=false rows.

| Requirements | Independently evaluated expectation |
| --- | --- |
| REMPROP-PARSE-1 | `[Seq, Deferred(Property), Literal(0x10000)]` in Unit is InvalidProgram after three ValidateTerm. Replacing the literal with Empty gives Deferred(Property) with the same trace. Replacing Seq with Alt does not affect either classification. |
| REMPROP-LIMIT-1 | 1025 Empty terms yield Resource(Program) at zero fuel. Exactly 1024 terms comprising 1023 Capture-free unary repeats and Empty validate and build. A 65th nested Capture reaches Resource(Program) after 65 ValidateTerm. |
| REMPROP-BUILD-1 | `[Class { negate:false, members:[Range(1,2), Set(Word)] }]` emits ValidateTerm, ValidateMember, ValidateMember, BuildTerm, BuildMember, BuildMember. Five fuel yields Resource(Fuel) and the length-five prefix. |
| REMPROP-UTF16-1 | For [D83D DE00 D800], offsets are [0,1,2,3] in Unit and [0,2,3] in Unicode. Unicode dot at start 1 returns 1..2, start 2 returns None, and start 3 returns Boundary. |
| REMPROP-ORDER-1 | `[Seq, Capture, Alt, L(a), Seq, L(a), L(a), L(b)]` on aab matches 0..3 with capture 0..2. The longer branch is reached only by failing the continuation from the first branch. |
| REMPROP-CAPTURE-1 | `[R(1,*,false), Capture, Alt, L(a), Capture, L(b)]` on ba returns 0..2, [Some(1..2), None]. `[Alt, Seq, Capture, L(a), L(c), Seq, L(a), L(b)]` on ab returns 0..2, [None]. |
| REMPROP-REPEAT-1 | `[R(0,*,false), Capture, Empty]` on empty returns 0..0, [None]; change min to 1 to obtain 0..0, [Some(0..0)]. For `[R(1,*,lazy), L(a)]` on aaa end is 1 when lazy, 3 otherwise. |
| REMPROP-ATOM-1 | Class with members [Range(a,c), Range(x,z)] matches b with one Member and one Candidate under i=false. With iu and Unicode 16 provider, B matches with one Member, one Variants(B) and two Candidate (B, b in order). Dot on LF fails unless s. |
| REMPROP-SET-1 | U+FEFF is Space and U+0085 is not. U+212A is Word in iu with Unicode 16 canonicalization and fails Word otherwise. |
| REMPROP-ASSERT-1 | End starting before final LF fails when m=false. In m=true, Begin at boundary 2 of CR LF x succeeds. WordBoundary at 1 of a! succeeds. WordBoundary on empty always pays both Read events and matches only with negate. |
| REMPROP-CASE-1 | Compare Unit U+212A to ASCII k under i fails; Unicode under i succeeds. Unit U+017F to ASCII s under i fails; Unicode under i succeeds. Unit U+00DF to ASCII S fails. |
| REMPROP-WORK-1 | On ab, search for `L(b)` from 0 emits Start Visit Read Compare Start Visit Read Compare Accept. Budget 8 returns Resource(Fuel) after the second Compare; budget 9 returns 1..2. An anchored attempt at end emits Start Visit Read only and returns None. |
| REMPROP-SCRATCH-1 | Anchored greedy `[R(0,*,false), L(a)]` on 4096 copies of a, with sufficient fuel, fails Resource(Scratch) at event 28676, the Fork at count 4096. Lazy form on the same input succeeds at 0..0 before entering the child. |

For a second exact trace, `[R(0,*,false), Capture, Empty]` on empty emits
Start Init Visit Repeat Fork Enter Clear Visit Visit Save Progress Resume
Accept Emit. Budget 13 fails before Emit; budget 14 succeeds with undefined
capture. For a Class attempted at cursor len, Read occurs and member events
are absent because the attempt fails before consultation.

In the following prefix vectors, `Y` and `N` are positive and negative
LookAhead respectively, `B(n)` is Backreference with zero-based slot n,
and `C` is Capture. `U` is None in the capture array. The default call is
attempt at 0 with Unit, i=m=s=false and successful allocations.
Every listed event costs one. For an exact trace of length n, each fresh
budget k < n returns Resource(Fuel) with the first k recorded events, except
when a vector specifies a different earlier terminal outcome at that k.
With fuel ≥ n the listed outcome consumes exactly n events.
For each exact trace compare no trace, length-zero trace, truncated trace
and an oversized sentinel-filled trace. Only the recorded prefix is overwritten.

| Requirements | Prefix input and independently evaluated outcome |
| --- | --- |
| REMPROP-PARSE-1, REMPROP-BUILD-1 | Compile `[Seq, B(0), Y, C, Empty]` with Unit options. Trace is five ValidateTerm, ValidateReference, five BuildTerm. Change B(0) to B(1) and get InvalidProgram after the first six events, with zero BuildTerm. |
| REMPROP-PARSE-1 | `[Seq, B(0), Deferred(Lookaround)]` is InvalidProgram after three ValidateTerm and ValidateReference. Change B(0) to Empty and obtain Deferred(Lookaround) after three ValidateTerm. Append Empty to the first tree and get InvalidProgram after four ValidateTerm, with zero ValidateReference. `[Y]` is InvalidProgram after one ValidateTerm. |
| REMPROP-PARSE-1, REMPROP-WORK-1 | `[Seq, B(0), Seq, B(1), N, C, Empty]` is InvalidProgram after seven ValidateTerm and two ValidateReference events. With eight fuel the first reference validates and the second returns Resource(Fuel). |
| REMPROP-LIMIT-1, REMPROP-PARSE-1 | Compile Seq, B(63), Y, 64 nested C tags, Empty. With successful allocation it costs 68 ValidateTerm, one ValidateReference, 68 BuildTerm. Insert a 65th C immediately before Empty and get Resource(Program) after 68 ValidateTerm with no ValidateReference. |
| REMPROP-ASSERTION-1, REMPROP-CAPTURE-1 | `[Y, C, R(1,*,false), L(a)]` on aaa gives 0..0 with [0..3]. `[C, Y, C, L(a)]` on a gives 0..0 with [0..0, 0..1]. |
| REMPROP-ASSERTION-1, REMPROP-ORDER-1 | `[Seq, Seq, Y, C, Alt, L(a), Seq, L(a), L(a), B(0), L(b)]` on aab gives None at 0. Search from 0 gives 1..3 with [1..2]. The completed first assertion branch cannot retry. |
| REMPROP-ASSERTION-1 | `[Seq, Seq, Y, C, Alt, Seq, L(a), L(b), L(a), B(0), L(c)]` on ac gives 0..2 with [0..1]. The failing first child branch resumes inside the assertion before resolution. |
| REMPROP-ASSERTION-1, REMPROP-CAPTURE-1 | `[Alt, Seq, Y, C, L(a), L(c), Seq, B(0), C, L(a)]` on a gives 0..1 with [U, 0..1]. `[Seq, Seq, N, Seq, C, L(a), L(b), B(0), L(a)]` on a gives 0..1 with [U]. `[Alt, N, C, L(a), C, L(a)]` on a gives 0..1 with [U, 0..1]. |
| REMPROP-ASSERTION-1, REMPROP-REFERENCE-1 | `[Seq, Seq, C, L(a), Y, B(0), B(0)]` on aa gives 0..2 with [0..1]. `[Seq, Y, Seq, Y, C, L(a), B(0), B(0)]` on a gives 0..1 with [0..1]. `[Seq, Seq, N, Seq, Y, C, L(a), L(b), B(0), L(a)]` on a gives 0..1 with [U]. |
| REMPROP-ASSERTION-1, REMPROP-UTF16-1 | `[Y, L(a)]` on ba gives None at 0 and search yields 1..1. `[Y, End]` on empty gives 0..0. A mismatch of input and program modes or start greater than len gives Boundary with zero debits even with zero fuel. |
| REMPROP-REFERENCE-1, REMPROP-CAPTURE-1 | `[Seq, B(0), C, L(a)]` and `[C, Seq, B(0), L(a)]` on a each give 0..1 with [0..1] and no RefPair. `[Seq, C, Empty, B(0)]` on empty gives 0..0 with [0..0] and no RefPair. |
| REMPROP-REPEAT-1, REMPROP-CAPTURE-1 | `[Seq, R(0,*,false), Y, C, L(a), B(0)]` on a gives 0..0 with [U]. Change the repeat to R(1,1,false) and get 0..1 with [0..1]. `[Seq, Seq, R(1,*,false), Alt, Seq, Y, C, L(a), L(a), L(b), B(0), End]` on ab gives 0..2 with [U]. |
| REMPROP-REFERENCE-1 | `[Seq, Seq, Y, C, Seq, L(a), L(a), L(a), B(0)]` on aaa gives 0..3 with [0..2]. The two RefPair reads are offsets (0,1) and (1,2). |
| REMPROP-REFERENCE-1, REMPROP-CASE-1 | `[Seq, C, Dot, B(0)]` on [006B 212A] with i gives None in Unit and 0..2 with [0..1] in Unicode. The RefPair calls canonicalize(006B), then canonicalize(212A), in the selected mode. On [006B 006B] with i there are two canonicalize calls with 006B and one RefPair. With i clear there are zero provider calls. No variant calls occur in these vectors. |
| REMPROP-REFERENCE-1, REMPROP-UTF16-1 | The same Dot tree on units [D801 DC00 D801 DC28] with i gives 0..2 with [0..1] in Unicode and None in Unit. In Unicode, offsets 0, 1 and 2 map to 0, 2 and 4 units. On [D800 D800] with i it gives 0..2 with [0..1] in either mode. On [00DF 0073 0073] with i it gives None in Unicode. |
| REMPROP-WORK-1, REMPROP-ASSERTION-1 | `[Seq, Y, Alt, L(a), L(b), L(a)]` on a emits Start Visit Visit LookEnter Visit Fork Visit Read Compare LookDiscard LookPass Visit Read Compare Accept and returns 0..1. Fuel 9 fails before LookDiscard, 10 before LookPass, and 15 succeeds. |
| REMPROP-WORK-1, REMPROP-ASSERTION-1 | `[Y, Alt, Alt, Empty, Empty, Empty]` on empty emits Start Visit LookEnter Visit Fork Visit Fork Visit LookDiscard LookDiscard LookPass Accept and returns 0..0. Fuel 9 fails before the second LookDiscard. |
| REMPROP-WORK-1, REMPROP-ASSERTION-1, REMPROP-TERMINATE-1 | `[Seq, N, L(a), L(b)]` on b emits Start Visit Visit LookEnter Visit Read Compare LookFail Visit Read Compare Accept and returns 0..1. Fuel 7 fails before LookFail. With fuel 6, both attempt and search return Resource(Fuel) after the child Read with no fallback or later Start. |
| REMPROP-WORK-1, REMPROP-REFERENCE-1 | `[Seq, C, Seq, L(a), L(a), B(0)]` on aaaa emits Start Init Visit Visit Visit Visit Read Compare Visit Read Compare Save Visit RefSlot RefPair RefPair Accept Emit, giving 0..4 with [0..2]. Fuel 15 fails before the second RefPair, and 18 succeeds. On aaa the trace stops at RefSlot and returns None. On aaab it stops at the second RefPair and returns None. On aaba it stops at the first RefPair and returns None. |
| REMPROP-SCRATCH-1, REMPROP-TERMINATE-1 | `[Seq, R(0,4096,false), L(a), N, Alt, L(b), L(c)]` on 4096 copies of a, with fuel 28680, returns Resource(Scratch) on the assertion's Fork at event 28680. Fuel 28679 returns Resource(Fuel) before that Fork. Both attempt and search stop immediately. |
| REMPROP-SCRATCH-1, REMPROP-STORAGE-1 | Compile 1023 Y tags followed by Empty. Attempt on empty emits Start, 1023 Visit LookEnter pairs, Visit, 1023 LookPass, Accept. Fuel 3071 fails before Accept and 3072 returns 0..0. Dropping the result and releasing the deeply nested attempt require no recursion. |
| REMPROP-STORAGE-1 | A stress input for bounded retention is `[R(65535,65535,false), Y, Alt, Empty, Empty]` on empty. It gives 0..0 with 655354 debits. Each iteration saves and discards one choice, so scratch backing for discarded histories must be reusable across iterations. Allocation fault injection, when a reservation is made, yields Resource(Allocation) after the triggering debit and no later event. |
| REMPROP-PROPERTY-1 | On a, the class member Property(Ll, false) succeeds under u and Property(Ll, true) fails. Both succeed under iu and both fail when enclosed in an outer negated singleton class under iu. |
| REMPROP-PROPERTY-1 | Any and inner-negated sc=Hrkt consume an available surrogate, supplementary pair, or unassigned value under u and iu. Their opposite polarities always fail. No property class consumes at end of input. |
| REMPROP-PROPERTY-1, REMPROP-UTF16-1, REMPROP-ASSERTION-1 | On [D801 DC00], a positive LookAhead containing Capture then Property(sc=Dsrt) has full span 0..0 and capture span 0..1, projected to 0..0 and 0..2 source units. |
| REMPROP-PROPERTYWORK-1 | Standalone Property(Any, false) with i clear on nonempty Unicode input attempts with Start, Visit, Read, Member, Candidate, Accept. At len it attempts with Start, Visit, Read. With i set a Variants precedes Candidate. First fuel stop is immediately before the first unpaid event. |
| REMPROP-PROPERTYWORK-1 | On Unicode input a with ordered variants A and a under i, positive Ll reaches two Candidate events, and negative Ll reaches one. A preceding successful built-in member avoids property work, and a successful property avoids all later members. |

## Decisions

- [regexp-matcher-properties-v3-boundary](../decisions/regexp-matcher-properties-v3-boundary.md)
  records the typed boundary, owned execution state and event schedule
  (REMPROP-PARSE-1, REMPROP-WORK-1, REMPROP-SCRATCH-1, REMPROP-STORAGE-1).
- The pattern and compile pins govern assertion atomicity and numeric
  reference semantics (REMPROP-ASSERTION-1, REMPROP-REFERENCE-1).

## Open questions

Guest adoption needs the separately reviewed frontend and profile registry.
The native leaf's event schedule and storage budgets follow the
[matcher convention](../decisions/regexp-matcher-properties-v3-boundary.md).
