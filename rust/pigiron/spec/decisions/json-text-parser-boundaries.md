---
id: json-text-parser-boundaries
kind: decision
target: rust
status: convention
affects: [JSONTEXT-INPUT-1, JSONTEXT-GRAMMAR-1, JSONTEXT-NUMBER-1, JSONTEXT-STRING-1, JSONTEXT-EVENTS-1, JSONTEXT-FUEL-1]
sources: [upstream:ecma262-json-parse]
---

# Bound and separate JSON token scanning

## Decision

Give the JSON text leaf one borrowed UTF-16 input and a pull interface for
container boundaries, member names and primitive values.
The input maximum matches PigIron's existing 65,536-unit guest String
representation. The VM can enforce the same maximum from string metadata
before fetching a stored body.
All offsets fit in u32 by the admitted input range.
The caller selects its allowed open-container depth according to the live
resources of that profile. The parser's memory is additionally bounded by
input length because each frame requires its opener in the source.

Debit one credit per first inspection of a unit. This accounts for every
input-controlled scanner step, including rejected input, while allowing
short budgets to stop before reading distant suffixes.
Cache lookahead in the logical inspection state for consistent boundaries.
String token inspection counts decoded units while checking grammar.
Keep its raw span until the consumer requests decoding. Borrow an
unescaped token and charge a bounded second pass for an escaped one.
This supports syntax verification without materializing strings, and
allows the guest to preserve UTF-16 code units without a UTF-8 roundtrip.
Hand the original validated number lexeme to the VM for existing Number
conversion and its separately accounted work.

The final EOF result proves full validation. A consumer can use the
stream for syntax validation alone, or materialize private results in
one pass. Any guest-observable effects, including reviver execution,
follow full validation.
Emitting each duplicate member preserves enough information for direct
VM materialization and keeps duplicate comparison and property order
under the actual object model.

## Alternatives

A tree of parsed values would retain the entire intermediate document and
require a second traversal for guest materialization.
An API based on borrowed UTF-8 would require conversion before reading
guest text and would need an additional representation for lone surrogates.
Passing a caller callback into the text leaf would entangle native and
guest failure handling. The pull interface lets the caller release any
exclusive fuel borrow before materializing the event.
Calling the Script compiler would introduce unrelated syntax, compiler
resources and code-admission dependencies.
