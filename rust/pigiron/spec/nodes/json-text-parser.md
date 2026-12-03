---
id: json-text-parser
kind: behaviour
target: rust
world: closed
prefix: JSONTEXT
depends: [fuel-balance]
sources: [upstream:ecma262-json-parse]
---

# UTF-16 JSON text parser

## Contract

The safe Rust library `pigiron-json-text-parser` recognizes JSON text for
[guest JSON.parse](json-guest-family.md).
Its sole dependency is `pigiron-fuel-balance`.
Use the generated Rust target's ordinary library and integration test targets.

~~~rust
use std::borrow::Cow;

pub const MAX_INPUT_UNITS: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InputLimit,
    DepthLimit { offset: u32 },
    Syntax { offset: u32 },
    Fuel,
    Allocation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StringToken<'a> { /* private */ }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind<'a> {
    StartObject,
    EndObject,
    StartArray,
    EndArray,
    MemberName(StringToken<'a>),
    String(StringToken<'a>),
    Number(&'a [u16]),
    True,
    False,
    Null,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event<'a> {
    pub span: Span,
    pub kind: Kind<'a>,
}

pub struct Parser<'a> { /* private */ }

impl<'a> Parser<'a> {
    pub fn new(input: &'a [u16], max_depth: u32) -> Result<Self, Error>;
    pub fn advance(&mut self, remaining: &mut u64) -> Result<Option<Event<'a>>, Error>;
}

impl<'a> StringToken<'a> {
    pub fn raw(self) -> &'a [u16];
    pub fn decoded_len(self) -> u32;
    pub fn decode(self, remaining: &mut u64) -> Result<Cow<'a, [u16]>, Error>;
}
~~~

Spans are zero-based half-open UTF-16 offsets relative to the supplied input.
Each delimiter, string token, number and literal event spans its own source
units. Quotes are part of string event spans and outside `StringToken::raw`.
Number payloads borrow their exact spanned source.
A number lexeme conveys no conversion result, including whether the eventual
Number is finite. The consumer converts it under its own schedule.

A successful prefix may be followed by an error.
Only `Ok(None)` certifies the entire text, including trailing whitespace.
The caller can run validation alone by discarding events.
Alternatively, the VM can materialize each event into private state while
parsing. A partial result must remain confined, including on an error, and
reviver execution can begin only after `Ok(None)` and successful materialization.
Object members, including duplicate keys and `__proto__`, arrive in lexical
order for the VM's own data property operations.
This leaf performs no allocations of guest objects, property selection,
number conversion, Script compilation or guest calls.

## Requirements

- **JSONTEXT-INPUT-1** — `new` checks the borrowed slice length before any unit
  access or allocation. Lengths above `MAX_INPUT_UNITS` return `InputLimit`.
  All smaller lengths and the exact limit create a parser in its initial state.
  An empty slice is invalid JSON and is diagnosed by `advance`.
  A scalar root has depth zero. Each open Array or Object contributes one
  to active depth. Accept an opener up to `max_depth` and fail with
  `DepthLimit` at the opener that would exceed it. Validate depth after
  charging the opener's inspection and before retaining the frame or emitting
  the opener event. A limit of zero admits scalar roots. A closed container
  releases its frame before a later sibling opens.

- **JSONTEXT-GRAMMAR-1** — Accept one value surrounded by any combination of
  U+0009, U+000A, U+000D and U+0020. These are the only whitespace units outside
  strings. Recursively apply the same four-unit whitespace rule around
  separators and delimiters. An Array contains a comma-separated sequence
  of zero or more values. An Object contains a comma-separated sequence of
  zero or more members, each with a quoted string name, colon and value.
  No container allows a trailing comma. A value is a container, String or
  Number token, or exactly `true`, `false` or `null`.
  Take the first unit at which the grammar cannot continue as the syntax
  error offset. When a required unit is missing, use the input length.
  Match required literal units in order.
  A completed literal or String may be emitted before inspecting its
  following separator or trailing text.
  After a completed root accept only the four whitespace units up to EOF.

- **JSONTEXT-NUMBER-1** — Take an optional ASCII minus followed by either
  a single zero or a nonzero digit and zero or more digits.
  A digit immediately after the single zero is a syntax error at that digit.
  A decimal point, if present, must be followed by one or more digits.
  The exponent marker `e` or `E`, if present, may have one ASCII plus or
  minus and must have one or more digits. Use only ASCII digits.
  Inspect the next available unit to decide each optional extension or the
  end of the token. A nonextension unit that validly ends the lexeme remains
  in place for the caller grammar's next inspection, even if that grammar
  later rejects it. No digit count or exponent magnitude rule applies beyond
  the source length and fuel.

- **JSONTEXT-STRING-1** — Read from an opening U+0022 through its matching
  unescaped U+0022. An unescaped unit below U+0020 is a syntax error.
  Accept the JSON backslash escapes for quote, reverse solidus, solidus,
  backspace, form feed, line feed, carriage return and tab. The lower-case
  `u` escape takes exactly four ASCII hexadecimal digits of either case
  and contributes exactly one code unit. An invalid escape errors at the
  offending unit. A missing unit errors at EOF. Every other unescaped
  unit is preserved, including U+2028, U+2029 and surrogates.
  Report the exact decoded length with no Unicode normalization, replacement
  or pair combination. `decode` borrows raw units when there are no escapes.
  Otherwise it checks and debits the entire raw interior length before
  accessing that interior or allocating its decoded copy. Failure returns
  `Fuel` with the balance unchanged. Success returns owned exact UTF-16
  units, preserving lone and paired surrogates regardless of how represented.
  Allocating a required copy can return `Allocation`.
  Repeated escaped decoding pays the same charge per request.
  Escaped decoding has linear work in the raw length and retains one copy
  proportional to the decoded length. A caller pays independently for any
  copying needed for guest retention.

- **JSONTEXT-EVENTS-1** — `advance` returns at most one event per call,
  beginning and ending containers at their delimiters. Every Object member
  produces a distinct MemberName event, followed by its value's event or
  container events. An Array emits its child values in order.
  Whitespace, commas and colons have no events.
  A name token may be emitted before checking the required colon.
  The stream contains each duplicate member occurrence and performs no
  name comparison or deduplication.
  `Ok(None)` and any error each latch its own terminal outcome.
  All subsequent advances repeat that outcome without work or additional
  debit. Recover from preliminary failure by constructing a fresh parser.
  Any previously returned events still borrow only the original input.

- **JSONTEXT-FUEL-1** — From construction, first inspection of each input
  code unit in increasing order costs one fuel credit, debited before
  reading it. Fail with `Fuel` before a read whose debit is refused, with
  no charge for that failed debit. Retain an inspected lookahead in the
  parser's logical state so no unit is charged twice during `advance`.
  EOF has no inspection charge. Advancing to a punctuation event from an
  already inspected delimiter uses the earlier credit.
  All in-bounds successful documents cost exactly their input length to
  parse, excluding optional String decoding.
  Total work is linear in inspected units and the number of advance calls,
  including parser maintenance and all stack growth. Use explicit bounded
  state for containers and tokens. Parser state uses at most
  `min(max_depth, input.len())` live container frames and constant other
  state. No Rust recursion depends on document nesting. Grow the stack
  only as frames are entered rather than reserving by the requested maximum.
  A required host allocation failure returns `Allocation`, distinct from
  fuel and logical limits. Use fallible allocation for stack growth and
  decoded output. Wrapper encodings, guest value retention, number
  conversion and aggregate limits across reentry remain consumer work.

## Vectors

- **JSONTEXT-INPUT-1** — Accept 65,535 spaces followed by `0`,
  and reject an input of 65,537 units at construction.
  With depth zero, accept `null` and report `DepthLimit { offset: 0 }`
  for `[]` given fuel. With depth two, accept `[[],[]]` and report
  `DepthLimit { offset: 2 }` on `[[[]]]`.
- **JSONTEXT-GRAMMAR-1** — Accept the four whitespace units around
  `{"a":[],"b":[true,false,null]}`. Reject BOM at offset 0, the second
  comma of `[0,,1]` at offset 3, the closing delimiter of `[0,]` at
  offset 3, the missing colon in `{"x"0}` at offset 4, and an unfinished
  `[true` at offset 5. After a root event from `truefalse`, report Syntax
  at offset 4.
- **JSONTEXT-NUMBER-1** — In `[ -0,0.0,1e-2,2E+400 ]` read four
  exact lexemes with no conversion. Reject `01` at offset 1,
  `-.1` at offset 1, `1.` at offset 2, `1e+` at offset 3 and
  `+1` at offset 0. Accept a lexeme with an exponent much larger than
  integers used for offsets.
- **JSONTEXT-STRING-1** — A string containing the escapes
  `\ud800\uDFFF\n\/` decodes to code units D800, DFFF, 000A and 002F.
  The raw token spans 16 interior units and a 15-credit decode fails
  without altering its balance. Check unescaped lone surrogates and
  U+2028/U+2029 in an input slice and assert borrowed exact outputs.
  Check `"\u12g4"` at offset 5 and an unescaped U+0000 at offset 1.
- **JSONTEXT-EVENTS-1** — In `{"a":1,"\u0061":[null]}`,
  observe both MemberName events even though decoding gives the same
  name, and the exact spans `1..4` and `7..15` respectively.
  Observe each start and end event and repeated terminal success.
  In `{"x"` the name event can precede the terminal syntax error,
  which repeats with the same offset and unchanged balance thereafter.
- **JSONTEXT-FUEL-1** — For `[0]` with three credits, the start event
  leaves two, the Number event leaves zero after inspecting the next
  delimiter, and the end and EOF use the prior inspection.
  Two credits return Fuel while selecting the number end, and further
  advances return Fuel even if given a fresh balance.
  On `[[]]` with depth one, a one-credit budget reports Fuel before
  inspecting the second opener. Two credits report DepthLimit at
  offset 1 with no credits remaining. Parse 32,768 open Array delimiters
  followed by 32,768 closing delimiters with depth limit 32,768 and
  65,536 credits. It succeeds with zero remaining. The same source
  with depth limit 32,767 stops at offset 32,767 after 32,768 credits.

## Decisions

[Bound and separate JSON token scanning](../decisions/json-text-parser-boundaries.md).

## Open questions

None for the text leaf. The consumer profile still owns the selected
parser depth, live aggregate VM limits and materialization schedule.
