---
id: regexp-matcher-modifiers-v4
kind: behaviour
target: rust
world: closed
prefix: REMSCOPE
depends: [regexp-matcher-properties-v3, regexp-modifier-prefix, regexp-property-data]
sources: [upstream:ecma262-regexp-compile, upstream:ecma262-regexp-execution, upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-modifier-grammar, upstream:ecma262-regexp-modifier-early-errors]
---

# Native RegExp matcher with scoped modifiers

## Contract

```rust
pub use pigiron_regexp_matcher_properties_v3::{
    Canonicalize16, ClassMember, Error, Event, Feature, Member, Mode, Options,
    PropertyId, Resource, Set, Span,
};
pub use pigiron_regexp_modifier_prefix::Modifiers;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Term<'a> {
    Empty, Seq, Alt, Capture,
    Repeat { min: u32, max: Option<u32>, lazy: bool },
    Literal(u32), Dot, Class { negate: bool, members: &'a [ClassMember] },
    Begin, End, WordBoundary { negate: bool }, Deferred(Feature),
    LookAhead { negate: bool }, Backreference { slot: u32 },
    Scope(Modifiers),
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

The safe Rust library is `pigiron-regexp-matcher-modifiers-v4` and uses the
canonical featureless Rust target manifest.
Re-exports retain the exact identities of the declarations in the
[property matcher](regexp-matcher-properties-v3.md) and
[modifier prefix](regexp-modifier-prefix.md) contracts.
In particular, the caller supplies an `Options` with a `Mode` of Unit or
Unicode and three independent booleans `i`, `m` and `s`, and can use the
same Unicode 16 provider and typed class members throughout both matcher versions.
The re-exported declarations for the provider and shared values are shown
below for reference. All enums and structs in this block are Clone, Copy,
Debug, PartialEq and Eq.

```rust
pub trait Canonicalize16 {
    fn canonicalize(&self, mode: Mode, ch: u32) -> u32;
    fn variants(&self, mode: Mode, ch: u32, out: &mut [u32; 4]) -> usize;
}
pub enum Mode { Unit, Unicode }
pub struct Options { pub mode: Mode, pub i: bool, pub m: bool, pub s: bool }
pub enum Set { Digit, Word, Space }
pub enum Feature {
    Backreference, NamedGroup, Lookaround, Modifiers, Property, UnicodeSets,
    RepeatBound,
}
pub enum Resource { Fuel, Input, Program, Scratch, Allocation }
pub enum Error {
    InvalidProgram, Boundary, Deferred(Feature), Resource(Resource),
}
pub struct Span { pub start: u32, pub end: u32 }
```

This unit owns Term, Program, Input, Matched and Meter.
Trusted Rust callers provide normalized prefix trees and raw UTF-16 units,
both of which may carry guest-derived values.
Prepared input, programs and match results own their data.
Parser grammar, original source spelling, guest operations and profile selection
belong to the caller.

## Requirements

- **REMSCOPE-PARSE-1** — Compile reads a single nonempty prefix tree.
  Seq and Alt have two children. Capture, Repeat, LookAhead and Scope have one.
  All other terms have zero children. Scope and LookAhead can occur anywhere a
  term is valid, including directly under Repeat and at the root.
  The opaque operand of Scope is a validated Modifiers value from the prefix leaf.
  The Scope tag consumes one term position and contributes no capture of its own.
  Its child participates in all tree, field, capture and reference checks.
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
  order, including candidates in a Scope child.
  The latter maps to Deferred(RepeatBound).
  Deferred(Modifiers) remains an ordinary deferred leaf when explicitly supplied.
  For a deferred construct with children or payload, the frontend supplies a
  Deferred leaf for the whole construct. No executable Program can contain a Deferred term.
- **REMSCOPE-LIMIT-1** — The program accepts at most 1024 terms, 64 captures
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
- **REMSCOPE-BUILD-1** — Only after validation succeeds without deferral, build
  owned program state in prefix order with BuildTerm once per term and
  BuildMember once per class member, in class order immediately after its
  BuildTerm. This includes indexing extents and assigning captures or
  equivalent bounded bookkeeping. The nested captures of a Repeat are all
  captures in its child subtree, ordered by capture identifier. There is no
  requirement to persist a built Program.
- **REMSCOPE-SCOPE-1** — At the root, effective flags are the three supplied options.
  During Build, each child of Seq, Alt, Capture, Repeat or LookAhead inherits
  its parent's effective flags.
  At Scope, apply its Modifiers to the inherited ScopedFlags after the tag's
  BuildTerm and supply the resulting flags to its single child.
  Each boolean becomes true for an addition, false for a removal and otherwise
  retains its inherited value.
  Each scope is lexical and affects only that child subtree.
  Carry the original Mode through the entire program.
  Bind the effective options of each consuming or asserting operation in the
  owned program during build.
  The three booleans used in the predicate and provider rules below are the
  effective booleans of the operation being executed, including backreference
  use sites whose capture can belong to a different scope.
- **REMSCOPE-SCOPE-2** — After paying Visit for Scope, enter its child at the
  same cursor, with the same captures and unchanged continuation.
  The child executes with its compiled options on every entry.
  Scope issues no separate debit, pending choice, continuation action, capture
  slot or assertion frame.
  An alternative retry, assertion resolution, capture close, repetition entry,
  and transfer to an enclosing continuation each execute subsequent operations
  with their own compiled options.
  The scope value is not mutable execution state and requires no save or restore.
- **REMSCOPE-UTF16-1** — In Unit mode, prepare one character per source unit.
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
- **REMSCOPE-ORDER-1** — Each attempt pays Start then Init for each capture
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
  failure under REMSCOPE-ASSERTION-1 in an assertion scope. The first root
  success discards all saved choices without further discard events. Pay Accept followed by one Emit for each capture slot in capture
  order before returning Some, preserving undefined slots. Search executes
  complete fresh attempts at start through len inclusive in increasing order
  until one returns Some or Error. A search returning None has tried len,
  even for a nonnullable program. No extra search event or prefilter applies.
- **REMSCOPE-CAPTURE-1** — Save the current cursor locally at Capture entry,
  run its child, then pay Save to write Some(entry..current) to the capture
  slot before the parent continuation. This includes empty captures.
  Save is repeated on each alternative success reaching that close.
  Resume restores exactly the state of its saved choice, including capture
  open positions in the saved continuation. An entered repetition iteration
  clears all slots in its child subtree, paying Clear for each slot in
  ascending order even when already undefined. On a failed or abandoned
  iteration, its writes and clears are restored by Resume where applicable.
- **REMSCOPE-REPEAT-1** — After Visit on a Repeat, initialize its completed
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
  otherwise increment count under REMSCOPE-LIMIT-1 and run the next decision.
  This rejection can backtrack inside the child before attempting an earlier
  exit. Required empty iterations are allowed. A finite maximum, including
  zero, prevents entry after that count.
- **REMSCOPE-ATOM-1** — After Visit, Literal, Dot and Class each pay Read and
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
  the class has only one member or the range has equal endpoints. A Set member applies REMSCOPE-SET-1; NotSet complements
  that member. A Property member applies REMSCOPE-PROPERTY-1 and
  REMSCOPE-PROPERTYWORK-1. Stop on the first true member, with result false if none
  succeeds. Complement the union result if negate is true. On success the
  consuming term advances exactly one character, then runs its continuation.
- **REMSCOPE-PROPERTY-1** — A property escape projects to one Property member
  in its bracket class or to a single-member unnegated Class term standing alone.
  A Property member with negate false succeeds if any candidate is in the
  registered raw property. With negate true it succeeds if any candidate is
  outside that property. Each candidate is a code point, including surrogates.
  The bracket class's own negate bit applies once to the union of all members.
  A property occupies one member position and costs one ValidateMember and
  one BuildMember in the ordinary class order. Build stores the typed
  identity and the inner negate bit. Keep empty and full properties as
  consuming operands with their ordinary membership tests.
- **REMSCOPE-PROPERTYWORK-1** — For a Class, charge Visit then Read before
  any member work. An available character reaches Member in source order.
  With i clear a reached Property pays one Candidate for that character.
  With i set, it pays Variants before calling the case provider once, then
  visits the returned equivalence list of at most four characters in order,
  paying Candidate before each. Each Candidate calls the bounded, immutable
  property-data `contains(property, candidate)` query once; no other membership
  work is performed. Stop at the first satisfying candidate, then apply the
  ordinary class continuation or failure. For a standalone Property after
  Visit, end of input costs Read alone. With a present character the cost
  before continuation or ordinary failure is at most three further events
  with i clear or seven with i set, including Read. Every fuel shortage
  stops before recording or acting on that event.
- **REMSCOPE-SET-1** — Digit means U+0030 through U+0039. Space is precisely
  U+0009, U+000A, U+000B, U+000C, U+000D, U+0020, U+00A0, U+1680,
  U+2000 through U+200A, U+2028, U+2029, U+202F, U+205F, U+3000, U+FEFF.
  Word means ASCII letters, digits and underscore. With both Unicode mode
  and i, Word also admits a character whose canonicalized value is an ASCII
  letter, digit or underscore. No extra events apply within these predicates.
- **REMSCOPE-ASSERT-1** — Begin at cursor zero and End at cursor len succeed
  with no Read. Otherwise with m false these assertions fail with no Read.
  With m true pay Read and check the preceding character for Begin and the
  following character for End, testing for a line terminator. WordBoundary
  pays Read for predecessor then for successor, even when either is outside
  the input. Each absent character is nonword; each present character uses
  Word. Succeed if the results differ, or if they are equal when negate is
  true. Assertion success preserves the cursor and runs its continuation.
- **REMSCOPE-CASE-1** — With i false the provider has zero invocations.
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
  The provider is invoked only at the sites specified here, independently of
  how it represents the Unicode data.
- **REMSCOPE-WORK-1** — Each named event costs exactly one. Before its action,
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
- **REMSCOPE-SCRATCH-1** — Cap pending choices at 4096 across all active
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
- **REMSCOPE-STORAGE-1** — Use safe Rust and iterative processing and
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
- **REMSCOPE-ASSERTION-1** — After Visit at LookAhead, pay LookEnter. Save
  the parent state and install the barrier at the current choice count.
  Start the child at the parent cursor with incoming capture values and a
  local success delimiter. Run forward using the same input and meter, with
  lexical options compiled into the child operations. Failure resumes only choices above this barrier, newest first,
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
- **REMSCOPE-REFERENCE-1** — After Visit at Backreference, pay RefSlot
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
- **REMSCOPE-TERMINATE-1** — Fuel, allocation and scratch errors at any
  assertion depth or in a reference abort the entire call. Only ordinary
  path failure invokes Resume or LookFail. Only ordinary child success
  invokes LookDiscard or LookPass. On error there is no further debit or
  attempt and no partial result. For term slices containing no Scope tag,
  the preceding rules apply with the root options at every operation.
  These rules preserve the deterministic outcomes and event sequences of
  the property matcher, including for rejected term slices.

## Vectors

Each `S(flags)` is Scope with the opaque value obtained by calling
`parse_prefix` on the `u32` code points of those ASCII flags followed
by `:`, with a successful callback. In particular, `S(-i)` clears i.
Terms are listed in prefix order.
`L(x)` is Literal, `C` is Capture, `B(n)` is Backreference(slot n), `Y` and `N`
are positive and negative LookAhead, and `R(min,max)` is greedy Repeat,
where `*` is an absent maximum.
`Class(member)` is an unnegated singleton class, with Range, Set, NotSet,
and Property taking their declared arguments.
Resolve `Ll`, `Lu`, and `Any` as lone spellings and `sc=Dsrt` as the Script pair
with the property-data contract.
For these vectors a provider fixture can use the following Unicode 16 data
for the characters reached by calls. In both modes, ASCII letters fold
with their counterparts. The canonical representative is the uppercase
letter in Unit and the lowercase letter in Unicode.
In Unicode, U+212A joins the class of k and U+017F joins the class of s.
U+10400 and U+10428 form a class with canonical representative U+10428.
U+00DF and U+1E9E form a class with canonical representative U+00DF.
In Unit, U+212A, U+017F, and U+00DF are fixed points for the canonicalize
calls exercised here. The other non-ASCII inputs reached by provider calls
in these vectors, including lone surrogates, U+0378, and U+1F600, are
singleton classes. Return each requested equivalence class in increasing
integer order. The fixture can use constant-work ASCII arithmetic and the
fixed classes above, with identity canonicalization and singleton variants
for all other inputs. Its outputs are specified for this finite set of
vector calls.
A case table below gives root flags `-` when all flags are false and `u`
when the Mode is Unicode. Unlisted i, m and s are false.
Compile vectors without an options annotation use Unit mode with i, m and s false.
Use successful allocations unless specifically testing allocation failure.

For each exact trace of length n, use a fresh invocation at each budget
from zero through n and at n + 1, with any prior phases funded separately.
Before n, expect Resource(Fuel) and exactly the recorded prefix of that
length, including when the terminal outcome at n is another error.
From n onward expect the stated outcome and exactly n debits.
Compare disabled, zero-length, truncated and oversized sentinel-filled trace
buffers. Beyond the recorded prefix, the buffer retains its previous values.
For a large exact trace at least test zero and the fuel boundaries immediately
before and at its final two events.
`VT`, `VM`, `VR`, `BT`, and `BM` stand for ValidateTerm, ValidateMember,
ValidateReference, BuildTerm and BuildMember.
A multiplier denotes consecutive repetitions of the preceding event or
parenthesized list.

| ID | Compile or prepare input | Trace and outcome | Requirements |
| --- | --- | --- | --- |
| V1 | Compile empty slice | Empty trace, InvalidProgram | REMSCOPE-PARSE-1 |
| V2 | `S(i)` | VT, InvalidProgram | REMSCOPE-PARSE-1, REMSCOPE-WORK-1 |
| V3 | `S(i), Empty` | VT ×2, BT ×2, success | REMSCOPE-PARSE-1, REMSCOPE-BUILD-1, REMSCOPE-SCOPE-1 |
| V4 | `S(i), Empty, Class(Range(9,0))` | VT ×3, InvalidProgram, with no VM for the trailing term | REMSCOPE-PARSE-1 |
| V5 | `Seq, Deferred(Modifiers), S(i), Class(Range(9,0))` | VT ×4, VM, InvalidProgram | REMSCOPE-PARSE-1 |
| V6 | `Seq, Deferred(Modifiers), S(i), B(0)` | VT ×4, VR, InvalidProgram. Replacing B(0) with Empty instead ends after VT ×4 with Deferred(Modifiers). | REMSCOPE-PARSE-1 |
| V7 | `Seq, S(i), R(65536,*), Empty, Deferred(Modifiers)` | VT ×5, Deferred(RepeatBound) | REMSCOPE-PARSE-1 |
| V8 | `Seq, B(0), S(i), C, Class(Range(97,122))` | VT ×5, VM, VR, BT ×5, BM, success | REMSCOPE-PARSE-1, REMSCOPE-BUILD-1 |
| V9 | `S(i), Class(Property(Ll,false))` in Unit | VT ×2, VM, InvalidProgram | REMSCOPE-PARSE-1 |
| V10 | 1023 copies of `S(i)` then Empty | VT ×1024, BT ×1024, success. Adding one scope gives Resource(Program) with zero debits. | REMSCOPE-LIMIT-1, REMSCOPE-STORAGE-1 |
| V11 | `S(i)`, then 65 copies of C, then Empty | VT ×66, Resource(Program). With 64 copies of C, VT ×66, BT ×66, success. | REMSCOPE-LIMIT-1 |
| V12 | `S(i), Class` with 1025 members all Range(9,0) | VT ×2, Resource(Program) | REMSCOPE-LIMIT-1 |
| V13 | Prepare [D801 DC28 D800] in Unicode | Decode ×2, len 2 and offsets [0,2,3]. In Unit, Decode ×3, len 3 and offsets [0,1,2,3]. | REMSCOPE-UTF16-1 |

All attempts below start at character boundary zero unless stated otherwise.
`E` is Empty in these tables. `U` is an undefined capture.
All reported spans are half-open character boundaries.
Provider invocations, when listed, are in order and are part of the expected
observation. A comparison at a literal uses the candidate first.
Traces beginning with Start use an already built program and prepared input.
Use attempt unless the vector specifies search.

| ID | Prefix terms, flags and input | Exact trace and outcome | Requirements |
| --- | --- | --- | --- |
| V14 | `S(i), E`, -, empty | Start Visit Visit Accept. 0..0, no captures. | REMSCOPE-SCOPE-2, REMSCOPE-WORK-1 |
| V15 | `Seq, S(s), Alt, Seq, Dot, Dot, Dot, L(X)`, -, `\nX` | Start Visit Visit Visit Fork Visit Visit Read Visit Read Visit Read Resume Visit Read Visit Read Compare Accept. 0..2. | REMSCOPE-SCOPE-1, REMSCOPE-SCOPE-2, REMSCOPE-ORDER-1 |
| V16 | `Seq, R(2,2), S(s), Dot, Dot`, -, `\n\nx` | Start Visit Visit Repeat (Enter Visit Visit Read Progress Repeat) ×2 Visit Read Accept. 0..3. Change final x to LF and omit Accept, yielding None. | REMSCOPE-REPEAT-1, REMSCOPE-ATOM-1, REMSCOPE-SCOPE-2 |
| V17 | `Seq, Y, S(i), Alt, L(a), L(b), L(a)`, -, `A` | Start Visit Visit LookEnter Visit Visit Fork Visit Read Compare LookDiscard LookPass Visit Read Compare. None. Only the first Compare invokes canonicalize(A), then canonicalize(a), in Unit. | REMSCOPE-ASSERTION-1, REMSCOPE-CASE-1, REMSCOPE-TERMINATE-1 |
| V18 | `Seq, N, S(-i), L(a), L(a)`, i, `A` | Start Visit Visit LookEnter Visit Visit Read Compare LookFail Visit Read Compare Accept. 0..1. Only the second Compare invokes canonicalize(A), then canonicalize(a), in Unit. | REMSCOPE-ASSERTION-1, REMSCOPE-SCOPE-2 |
| V19 | `Seq, C, L(k), Seq, S(i), B(0), B(0)`, u, [006B 212A 006B] | Start Init Visit Visit Visit Read Compare Save Visit Visit Visit RefSlot RefPair Visit RefSlot RefPair Accept Emit. 0..3, [0..1]. Only the first RefPair invokes canonicalize(006B), then canonicalize(212A), in Unicode. | REMSCOPE-REFERENCE-1, REMSCOPE-CAPTURE-1, REMSCOPE-SCOPE-1 |
| V20 | `Seq, S(i), Class(Range(0x10400,0x10400)), S(-i), Class(Property(sc=Dsrt,false))`, u, [D801 DC28 D801 DC28] | Start Visit Visit Visit Read Member Variants Candidate Visit Visit Read Member Candidate Accept. 0..2, projecting to units 0..4. One variants call at U+10428 in Unicode gives [10400,10428] (hex). | REMSCOPE-ATOM-1, REMSCOPE-CASE-1, REMSCOPE-PROPERTYWORK-1, REMSCOPE-UTF16-1 |
| V21 | `Seq, S(i), Class(Property(Ll,true)), S(-i), Class(Property(Lu,false))`, iu, `aA` | Start Visit Visit Visit Read Member Variants Candidate Visit Visit Read Member Candidate Accept. 0..2. Only the first class calls variants, with a in Unicode and result [A,a]. | REMSCOPE-PROPERTY-1, REMSCOPE-PROPERTYWORK-1 |
| V22 | `Seq, S(i), Seq, WordBoundary(false), Class(Set(Word)), S(-i), WordBoundary(true)`, u, [212A] | Start Visit Visit Visit Visit Read Read Visit Read Member Visit Visit Read Read Accept. 0..1. Two canonicalize(212A) calls in Unicode, from the first boundary and the Word member. | REMSCOPE-SET-1, REMSCOPE-ASSERT-1, REMSCOPE-CASE-1 |
| V23 | `Seq, S(-m), Begin, End`, m, `\na`, start 1 | Start Visit Visit Visit. None. With S(m) and root flags -, trace is Start Visit Visit Visit Read Visit, still None because End sees root m=false. | REMSCOPE-ASSERT-1, REMSCOPE-SCOPE-1 |
| V24 | `Seq, S(i), Class(Property(Lu,false)), S(-i), Class(Property(Lu,false))`, u, [D801 DC28 D801 DC00] | Start Visit Visit Visit Read Member Variants Candidate Visit Visit Read Member Candidate Accept. 0..2, projecting to units 0..4. Only the first class calls variants, with U+10428 in Unicode. | REMSCOPE-PROPERTY-1, REMSCOPE-PROPERTYWORK-1, REMSCOPE-CASE-1 |

| ID | Additional witnesses | Outcome | Requirements |
| --- | --- | --- | --- |
| V25 | `Seq, S(i), Seq, L(a), Seq, S(-i), L(b), L(c), L(d)`, -, on AbCd, ABCd and AbCD | 0..4, None and None, respectively. Calls for AbCd are canonicalize(A), canonicalize(a), canonicalize(C), canonicalize(c), in Unit. | REMSCOPE-SCOPE-1, REMSCOPE-CASE-1 |
| V26 | `Alt, S(i), Seq, L(a), L(b), L(a)`, -, on a and A | 0..1 on a and None on A. Both runs restore the saved right branch after the left branch consumes one character and fails. | REMSCOPE-SCOPE-2, REMSCOPE-ORDER-1 |
| V27 | `Seq, S(m), Seq, Begin, Seq, L(a), End, Seq, L(0xA), End`, -, `a\n` | 0..2. At cursor 1 the inner End reads the following LF. The final End succeeds at len without a Read. | REMSCOPE-ASSERT-1 |
| V28 | `Seq, S(i), C, L(k), S(-i), B(0)`, u, `Kk` | None. The capture contains K and the reference compares K with k directly. With input KK, 0..2 with capture 0..1. | REMSCOPE-REFERENCE-1, REMSCOPE-CAPTURE-1 |
| V29 | `R(2,2), S(i), Alt, Seq, C, L(a), L(x), C, L(b)`, -, `AxB` | 0..3, [U, 2..3]. Each entry pays two Clear events, and the failed second left branch resumes the right branch. | REMSCOPE-REPEAT-1, REMSCOPE-CAPTURE-1 |
| V30 | `Y, S(i), C, Class(Property(sc=Dsrt,false))`, u, [D801 DC28] | 0..0 with capture 0..1, projecting to units 0..0 and 0..2. Start 1 is valid and gives None. Start 2 gives Boundary with zero debits, as does preparing the same units in Unit and using start 0. | REMSCOPE-ASSERTION-1, REMSCOPE-UTF16-1 |
| V31 | `R(0,*), S(i), L(a)`, -, 4096 copies of a | Resource(Scratch) at event 32772, the Fork at count 4096. Fuel 32771 instead gives Resource(Fuel). Search also aborts at its initial attempt with no later Start. | REMSCOPE-SCRATCH-1, REMSCOPE-TERMINATE-1 |
| V32 | Attempt the program from V10 on empty | Start, Visit ×1024, Accept gives 0..0 with no captures. Iterative build and execution fit the ordinary limits with no scope exit frames. | REMSCOPE-SCOPE-2, REMSCOPE-STORAGE-1 |
| V33 | Search `S(i), L(b)` on `aB`, - | Start Visit Visit Read Compare Start Visit Visit Read Compare Accept, 1..2. On a only, also try terminal boundary and end with Start Visit Visit Read, None. | REMSCOPE-ORDER-1, REMSCOPE-UTF16-1 |

### Programs without scope terms

The following compile, prepare and match vectors cover normalized terms with
root options alone.
The same operation, fuel and trace conventions above apply.
`R(min,max,lazy)` specifies the lazy boolean explicitly.
An ASCII letter in a literal or range denotes its integer code point.
Bracketed input values consisting of space-separated four-digit hexadecimal
numbers are UTF-16 units.
Use `resolve_pair` for `sc=Hrkt` as for `sc=Dsrt`.
A class described with a list of members has negate false unless stated otherwise.

| ID | Input and outcome | Requirements |
| --- | --- | --- |
| V34 | `[Seq, Deferred(Property), Literal(0x10000)]` in Unit is InvalidProgram after three ValidateTerm. Replacing the literal with Empty gives Deferred(Property) with the same trace. Replacing Seq with Alt does not affect either classification. | REMSCOPE-PARSE-1 |
| V35 | 1025 Empty terms yield Resource(Program) at zero fuel. Exactly 1024 terms comprising 1023 `R(0,1,false)` terms followed by Empty validate and build. 65 Capture terms followed by Empty reach Resource(Program) after 65 ValidateTerm. | REMSCOPE-LIMIT-1 |
| V36 | `[Class { negate:false, members:[Range(1,2), Set(Word)] }]` emits ValidateTerm, ValidateMember, ValidateMember, BuildTerm, BuildMember, BuildMember. Five fuel yields Resource(Fuel) and the length-five prefix. | REMSCOPE-BUILD-1 |
| V37 | For [D83D DE00 D800], offsets are [0,1,2,3] in Unit and [0,2,3] in Unicode. Unicode dot at start 1 returns 1..2, start 2 returns None, and start 3 returns Boundary. | REMSCOPE-UTF16-1 |
| V38 | `[Seq, Capture, Alt, L(a), Seq, L(a), L(a), L(b)]` on aab matches 0..3 with capture 0..2. The longer branch is reached only by failing the continuation from the first branch. | REMSCOPE-ORDER-1 |
| V39 | `[R(1,*,false), Capture, Alt, L(a), Capture, L(b)]` on ba returns 0..2, [Some(1..2), None]. `[Alt, Seq, Capture, L(a), L(c), Seq, L(a), L(b)]` on ab returns 0..2, [None]. | REMSCOPE-CAPTURE-1 |
| V40 | `[R(0,*,false), Capture, Empty]` on empty returns 0..0, [None]. Change min to 1 to obtain 0..0, [Some(0..0)]. For `[R(1,*,lazy), L(a)]` on aaa end is 1 when lazy, 3 otherwise. | REMSCOPE-REPEAT-1 |
| V41 | Unnegated Class with members `[Range(a,c), Range(x,z)]` matches b with one Member and one Candidate under i=false. With iu and Unicode 16 provider, B matches with one Member, one Variants(B) and two Candidate (B, b in order). Dot on LF returns None with s clear and 0..1 with s set. | REMSCOPE-ATOM-1 |
| V42 | With `Class(Set(Space))`, [FEFF] gives 0..1 and [0085] gives None. With `Class(Set(Word))`, [212A] gives 0..1 in iu and None in u, i or Unit with all flags clear. | REMSCOPE-SET-1 |
| V43 | End at boundary 1 on [0061 000A] with m clear returns None. Begin at boundary 2 of [000D 000A 0078] with m set gives 2..2. WordBoundary(false) at 1 of a! gives 1..1. On empty at 0 each polarity pays both Read events. WordBoundary(false) gives None and WordBoundary(true) gives 0..0. | REMSCOPE-ASSERT-1 |
| V44 | Under i, `L(k)` on [212A] and `L(s)` on [017F] give None in Unit and 0..1 in Unicode. Under i in Unit, `L(S)` on [00DF] gives None. Each Compare calls canonicalize first with the input code point or unit, then with the literal. No variant calls occur. | REMSCOPE-CASE-1 |
| V45 | On ab, search for `L(b)` from 0 emits Start Visit Read Compare Start Visit Read Compare Accept. Budget 8 returns Resource(Fuel) after the second Compare; budget 9 returns 1..2. An anchored attempt of the same program at boundary 2 of ab emits Start Visit Read only and returns None. | REMSCOPE-WORK-1 |
| V46 | Anchored greedy `[R(0,*,false), L(a)]` on 4096 copies of a, with sufficient fuel, fails Resource(Scratch) at event 28676, the Fork at count 4096. Lazy form on the same input succeeds at 0..0 before entering the child. | REMSCOPE-SCRATCH-1 |
| V47 | `[R(0,*,false), Capture, Empty]` on empty emits Start Init Visit Repeat Fork Enter Clear Visit Visit Save Progress Resume Accept Emit. Budget 13 fails before Emit. Budget 14 gives 0..0, [U]. `Class(Set(Word))` attempted at boundary 1 of a emits Start Visit Read and returns None. | REMSCOPE-REPEAT-1, REMSCOPE-WORK-1, REMSCOPE-ATOM-1 |
| V48 | Compile `[Seq, B(0), Y, C, Empty]` with Unit options. Trace is five ValidateTerm, ValidateReference, five BuildTerm. Change B(0) to B(1) and get InvalidProgram after the first six events, with zero BuildTerm. | REMSCOPE-PARSE-1, REMSCOPE-BUILD-1 |
| V49 | `[Seq, B(0), Deferred(Lookaround)]` is InvalidProgram after three ValidateTerm and ValidateReference. Change B(0) to Empty and obtain Deferred(Lookaround) after three ValidateTerm. Append Empty to the first tree and get InvalidProgram after four ValidateTerm, with zero ValidateReference. `[Y]` is InvalidProgram after one ValidateTerm. | REMSCOPE-PARSE-1 |
| V50 | `[Seq, B(0), Seq, B(1), N, C, Empty]` is InvalidProgram after seven ValidateTerm and two ValidateReference events. With eight fuel the first reference validates and the second returns Resource(Fuel). | REMSCOPE-PARSE-1, REMSCOPE-WORK-1 |
| V51 | Compile Seq, B(63), Y, 64 nested C tags, Empty. With successful allocation it costs 68 ValidateTerm, one ValidateReference, 68 BuildTerm. Insert a 65th C immediately before Empty and get Resource(Program) after 68 ValidateTerm with no ValidateReference. | REMSCOPE-LIMIT-1, REMSCOPE-PARSE-1 |
| V52 | `[Y, C, R(1,*,false), L(a)]` on aaa gives 0..0 with [0..3]. `[C, Y, C, L(a)]` on a gives 0..0 with [0..0, 0..1]. | REMSCOPE-ASSERTION-1, REMSCOPE-CAPTURE-1 |
| V53 | `[Seq, Seq, Y, C, Alt, L(a), Seq, L(a), L(a), B(0), L(b)]` on aab gives None at 0. Search from 0 gives 1..3 with [1..2]. The completed first assertion branch cannot retry. | REMSCOPE-ASSERTION-1, REMSCOPE-ORDER-1 |
| V54 | `[Seq, Seq, Y, C, Alt, Seq, L(a), L(b), L(a), B(0), L(c)]` on ac gives 0..2 with [0..1]. The failing first child branch resumes inside the assertion before resolution. | REMSCOPE-ASSERTION-1 |
| V55 | `[Alt, Seq, Y, C, L(a), L(c), Seq, B(0), C, L(a)]` on a gives 0..1 with [U, 0..1]. `[Seq, Seq, N, Seq, C, L(a), L(b), B(0), L(a)]` on a gives 0..1 with [U]. `[Alt, N, C, L(a), C, L(a)]` on a gives 0..1 with [U, 0..1]. | REMSCOPE-ASSERTION-1, REMSCOPE-CAPTURE-1 |
| V56 | `[Seq, Seq, C, L(a), Y, B(0), B(0)]` on aa gives 0..2 with [0..1]. `[Seq, Y, Seq, Y, C, L(a), B(0), B(0)]` on a gives 0..1 with [0..1]. `[Seq, Seq, N, Seq, Y, C, L(a), L(b), B(0), L(a)]` on a gives 0..1 with [U]. | REMSCOPE-ASSERTION-1, REMSCOPE-REFERENCE-1 |
| V57 | `[Y, L(a)]` on ba gives None at 0 and search yields 1..1. `[Y, End]` on empty gives 0..0. With `[Y, End]` and empty input, compile in Unit and prepare in Unicode for a mode mismatch at start 0, or use Unit for both and start 1. Both give Boundary with zero debits even with zero fuel. | REMSCOPE-ASSERTION-1, REMSCOPE-UTF16-1 |
| V58 | `[Seq, B(0), C, L(a)]` and `[C, Seq, B(0), L(a)]` on a each give 0..1 with [0..1] and no RefPair. `[Seq, C, Empty, B(0)]` on empty gives 0..0 with [0..0] and no RefPair. | REMSCOPE-REFERENCE-1, REMSCOPE-CAPTURE-1 |
| V59 | `[Seq, R(0,*,false), Y, C, L(a), B(0)]` on a gives 0..0 with [U]. Change the repeat to R(1,1,false) and get 0..1 with [0..1]. `[Seq, Seq, R(1,*,false), Alt, Seq, Y, C, L(a), L(a), L(b), B(0), End]` on ab gives 0..2 with [U]. | REMSCOPE-REPEAT-1, REMSCOPE-CAPTURE-1 |
| V60 | `[Seq, Seq, Y, C, Seq, L(a), L(a), L(a), B(0)]` on aaa gives 0..3 with [0..2]. The two RefPair reads are offsets (0,1) and (1,2). | REMSCOPE-REFERENCE-1 |
| V61 | `[Seq, C, Dot, B(0)]` on [006B 212A] with i gives None in Unit and 0..2 with [0..1] in Unicode. The RefPair calls canonicalize(006B), then canonicalize(212A), in the selected mode. On [006B 006B] with i there are two canonicalize calls with 006B and one RefPair. With i clear there are zero provider calls. No variant calls occur in these vectors. | REMSCOPE-REFERENCE-1, REMSCOPE-CASE-1 |
| V62 | `[Seq, C, Dot, B(0)]` on units [D801 DC00 D801 DC28] with i gives 0..2 with [0..1] in Unicode and None in Unit. In Unicode, offsets 0, 1 and 2 map to 0, 2 and 4 units. One RefPair calls canonicalize on [10400 10428] in Unicode or [D801 DC00] in Unit, in hexadecimal call order. On [D800 D800] with i it gives 0..2 with [0..1] in either mode and calls canonicalize with D800 twice. On [00DF 0073 0073] with i it gives None in Unicode and calls canonicalize with 00DF then 0073. No variant calls occur. | REMSCOPE-REFERENCE-1, REMSCOPE-UTF16-1 |
| V63 | `[Seq, Y, Alt, L(a), L(b), L(a)]` on a emits Start Visit Visit LookEnter Visit Fork Visit Read Compare LookDiscard LookPass Visit Read Compare Accept and returns 0..1. Fuel 9 fails before LookDiscard, 10 before LookPass, and 15 succeeds. | REMSCOPE-WORK-1, REMSCOPE-ASSERTION-1 |
| V64 | `[Y, Alt, Alt, Empty, Empty, Empty]` on empty emits Start Visit LookEnter Visit Fork Visit Fork Visit LookDiscard LookDiscard LookPass Accept and returns 0..0. Fuel 9 fails before the second LookDiscard. | REMSCOPE-WORK-1, REMSCOPE-ASSERTION-1 |
| V65 | `[Seq, N, L(a), L(b)]` on b emits Start Visit Visit LookEnter Visit Read Compare LookFail Visit Read Compare Accept and returns 0..1. Fuel 7 fails before LookFail. With fuel 6, both attempt and search return Resource(Fuel) after the child Read with no fallback or later Start. | REMSCOPE-WORK-1, REMSCOPE-ASSERTION-1, REMSCOPE-TERMINATE-1 |
| V66 | `[Seq, C, Seq, L(a), L(a), B(0)]` on aaaa emits Start Init Visit Visit Visit Visit Read Compare Visit Read Compare Save Visit RefSlot RefPair RefPair Accept Emit, giving 0..4 with [0..2]. Fuel 15 fails before the second RefPair, and 18 succeeds. On aaa the trace stops at RefSlot and returns None. On aaab it stops at the second RefPair and returns None. On aaba it stops at the first RefPair and returns None. | REMSCOPE-WORK-1, REMSCOPE-REFERENCE-1 |
| V67 | `[Seq, R(0,4096,false), L(a), N, Alt, L(b), L(c)]` on 4096 copies of a, with fuel 28680, returns Resource(Scratch) on the assertion's Fork at event 28680. Fuel 28679 returns Resource(Fuel) before that Fork. Both attempt and search stop immediately. | REMSCOPE-SCRATCH-1, REMSCOPE-TERMINATE-1 |
| V68 | Compile 1023 Y tags followed by Empty. Attempt on empty emits Start, 1023 Visit LookEnter pairs, Visit, 1023 LookPass, Accept. Fuel 3071 fails before Accept and 3072 returns 0..0. Dropping the result and releasing the deeply nested attempt require no recursion. | REMSCOPE-SCRATCH-1, REMSCOPE-STORAGE-1 |
| V69 | A stress input for bounded retention is `[R(65535,65535,false), Y, Alt, Empty, Empty]` on empty. It gives 0..0 with 655354 debits. Each iteration saves and discards one choice, so scratch backing for discarded histories must be reusable across iterations. Allocation fault injection, when a reservation is made, yields Resource(Allocation) after the triggering debit and no later event. | REMSCOPE-STORAGE-1 |
| V70 | On a, the class member Property(Ll, false) succeeds under u and Property(Ll, true) fails. Both succeed under iu and both fail when enclosed in an outer negated singleton class under iu. | REMSCOPE-PROPERTY-1 |
| V71 | Attempt `Class(Property(Any,false))` and `Class(Property(sc=Hrkt,true))` in u and iu on each of [D800], [D83D DE00] and [0378]. Both give 0..1 on each input, with the supplementary match projecting to units 0..2. With the member polarity inverted they give None on every input. All four classes give None on empty. | REMSCOPE-PROPERTY-1 |
| V72 | `[Y, C, Class(Property(sc=Dsrt,false))]` on [D801 DC00] under u gives full span 0..0 and capture span 0..1, projected to 0..0 and 0..2 source units. | REMSCOPE-PROPERTY-1, REMSCOPE-UTF16-1, REMSCOPE-ASSERTION-1 |
| V73 | `Class(Property(Any,false))` on a under u emits Start Visit Read Member Candidate Accept, giving 0..1. At boundary 1 it emits Start Visit Read and gives None. Under iu at boundary 0, insert Variants before Candidate and obtain the same result. | REMSCOPE-PROPERTYWORK-1 |
| V74 | On a under iu, `Class(Property(Ll,false))` reaches two Candidate events and `Class(Property(Ll,true))` reaches one. Both give 0..1. In an unnegated class with members `[Set(Word), Property(Ll,false)]`, only Set(Word) is tested and no Candidate occurs. Reverse the order and only Property is tested, with two Candidate events. Both classes give 0..1. | REMSCOPE-PROPERTYWORK-1 |

Test the same Meter across prepare, compile and attempt.
For V3 and V14 with empty input, the complete trace is VT ×2, BT ×2,
Start Visit Visit Accept and the combined spent value is eight.

## Decisions

- [Scoped matcher boundary](../decisions/regexp-matcher-modifiers-v4-boundary.md)
  uses one ordinary prefix tag and binds options during build, charging
  ValidateTerm, BuildTerm and Visit for Scope
  (REMSCOPE-PARSE-1, REMSCOPE-BUILD-1, REMSCOPE-SCOPE-1, REMSCOPE-SCOPE-2,
  REMSCOPE-SCRATCH-1, REMSCOPE-WORK-1).
- The existing [compile pin](../upstream/ecma262-regexp-compile.md)
  covers CompileAtom and UpdateModifiers at pinned source lines 37919–37932 and
  38085–38108 (REMSCOPE-SCOPE-1, REMSCOPE-SCOPE-2).
  The [modifier prefix contract](regexp-modifier-prefix.md) covers the
  [opener grammar](../upstream/ecma262-regexp-modifier-grammar.md) and
  [early errors](../upstream/ecma262-regexp-modifier-early-errors.md)
  (REMSCOPE-PARSE-1).

## Open questions

None for the native matcher.
