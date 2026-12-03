# Unicode property frontend qualification

The contract preserves the lookahead frontend's source and projection work
for unchanged productions.
Property spelling syntax uses the Unicode mode CharacterClassEscape production
inside and outside classes.
Syntactically complete tokens pay ResolveProperty once after the closing brace
and before checking the immutable alias data.
Malformed delimiters and empty fields stop before alias resolution.
Unknown complete spellings stop after it.
Flag and lexical precedence remain in caller order.

The parser tracks the original UTF-16 offset alongside its prepared position.
This permits direct borrowed alias slices after supplementary characters.
Admission stores an opaque property identity and an inner complement bit for
each occurrence, preserving class order and the existing class and term quotas.
Projection uses an ordinary borrowed class-member slice.

The public checks combine inherited vectors and new exact fuel-cut cases,
including valid and invalid tokens, flag precedence, inner and outer negation,
alias and family distinctions, range rejection in either direction, literal
dashes and property-member quota boundaries.
The supplementary checks cover source at and beyond its cap, astral-prefix
literal scanner spans and admission parity, and a lone Script alias rejection.
All 27 test functions passed in an isolated Rust 1.91.1 build on native macOS
and under WASI Preview 1 using Node's WASI engine.

The graph accepted the requirement citations, pinned dependency closure,
isolated Cargo build and all 27 checks, and wrote the reviewed unit lock.
Mutation testing ran 17 variants: the 14 property-specific semantic edits
and three sampled mechanical edits.
Two mechanical edits did not compile.
All 15 valid mutants produced false test verdicts, with no survivor or timeout.
