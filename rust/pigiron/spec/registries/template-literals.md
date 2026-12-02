---
id: template-literals
kind: registry
target: rust
depends: [language, realm, aot, heap, meter, turn, script-template-literals, template-literals-test262]
affects: [LANG-PROFILE-1, LANG-FUNCTIONS-1, LANG-OBJECTS-1, REALM-DETERMINISM-1, AOT-LOWERING-1, AOT-VERIFY-1, AOT-RESTART-1, HEAP-ROOTS-1, METER-SCHEDULE-1, TURN-QUIESCENCE-1, TEST262-RUN-1]
---

# Strict Script template literals

## Contract

The existing Rust compiler, verifier, delivery and checkpoint entry points expose the
profile in the [instruction and storage registry](script-template-literals.md).
These Rust declarations describe the contract domains for the lowered site, with no new
public entry point or required implementation type.

```rust
struct TemplateSite {
    artifact: [u8; 32],
    function: u32,
    instruction_offset: u32,
}

struct TemplateSegment {
    cooked: Option<Vec<u16>>,
    raw: Vec<u16>,
}
```

The site belongs to the isolate's single Realm. The cooked `None` variant becomes an
own property whose Value is Undefined. An empty cooked String has zero code units.
Guest-visible results are ordinary Strings, Values and Arrays with inherited completion
and error routing. The engine's resource, fuel, admission and corruption errors retain
their existing categories and turn effect. Admission and loading remain untrusted-input
boundaries.

## Requirements

- **TEMPLATE-LEX-1** — Recognize template heads, middles, tails and no-substitution
  forms according to the lexical goal. Resume template scanning at the brace terminating
  the current interpolation, using a nesting discipline that also handles nested
  expressions, braces, comments, strings and templates. Thread Yield and Await and
  admit full Expression with In enabled. Treat a tagged suffix across a newline as
  a suffix when the grammar allows it. Preserve existing Script gates on other syntax.
- **TEMPLATE-LEX-2** — Derive TV and TRV as exact UTF-16 code units. Normalize literal
  CR and CRLF to LF in both. Omit a line continuation from TV and preserve its backslash
  and normalized line terminator in TRV. An invalid escape makes the whole cooked segment
  Undefined in a tagged template and produces parse-phase SyntaxError in an untagged
  template. Unterminated or syntactically invalid forms fail before execution.
- **TEMPLATE-LEX-3** — Reject an optional chain directly serving as a tag, and reject a template
  result as an assignment or update target even after grouping. These are parse-phase
  errors. A parenthesized optional chain used as a tag is valid ECMAScript syntax
  and remains subject to the independent optional-chaining profile gate.
  Admit tag Calls, MemberExpressions, tagged chains and the inherited construction
  precedence through an admitted tag result.
- **TEMPLATE-EVAL-1** — For an untagged template, apply GetValue and abstract ToString
  to each substitution left to right, converting one before evaluating the next. Object
  conversion supplies the String hint, and Symbol conversion throws TypeError. Preserve
  the first abrupt guest completion. Form the result by concatenating cooked literal
  segments and converted Values in order.
- **TEMPLATE-EVAL-2** — Evaluate the tag Reference and GetValue once, preserving the
  ordinary Call receiver. Get the template object before substitutions. Apply only
  GetValue to each substitution left to right. After argument evaluation call the
  tag with the template object first and the exact Values thereafter, or throw TypeError
  for a noncallable tag. Getter failures precede argument effects and a substitution
  failure precedes the noncallable diagnosis.
- **TEMPLATE-SITE-1** — The same verified tagged instruction in the same Realm yields
  the same cooked and raw Array identities, including across closures, authorized
  compartments, a cold reopen and resume. Different tagged instructions or artifact
  digests use different entries. Distinct Realms have independent registries.
- **TEMPLATE-SITE-2** — Build the two dense intrinsic Arrays described by
  GetTemplateObject. They are frozen before first exposure. The cooked Array's own
  raw data property is nonwritable, nonenumerable and nonconfigurable. Index data
  properties are enumerable, nonwritable and nonconfigurable. Length is nonenumerable,
  nonwritable and nonconfigurable. Raw has no own raw property. Construction makes no guest call.
- **TEMPLATE-AOT-1** — Compile and verify against the profile registry, including dead
  instruction metadata. Runtime-only admission executes verified code with exact source,
  artifact and compartment grant checks. Preserve predecessor tuples and schedules.
- **TEMPLATE-DURABLE-1** — Use point-based Realm cache, bounded verification and normal
  atomic delivery semantics. A suspended substitution retains ordinary operands.
  Resume without evaluating an earlier tag, conversion or substitution again. Failed
  fuel, quota or storage work leaves no newly reachable cache entry or partial Arrays.
- **TEMPLATE-METER-1** — Debit the registry's schedule deterministically before each
  designated operation. Hit work is independent of site count and segment length. Miss
  work scales with segment count and UTF-16 length, and untagged final assembly copies
  each part once without repeatedly building a longer prefix.
- **TEMPLATE-QUAL-1** — Satisfy the pinned strict inventory, original Promise harness
  and native checkpoint cases in the [conformance registry](template-literals-test262.md).

## Vectors

Run source rows as independent strict Scripts. Escape notation in the source column is
JavaScript source spelling, with ⟦CR⟧, ⟦LF⟧, ⟦LS⟧ and ⟦PS⟧ standing for literal source
characters. Read escaped outcome Strings with JavaScript escape notation.
Array indices in the identity row refer to independently returned Values.

| Requirement | Source or operation | Outcome |
| --- | --- | --- |
| TEMPLATE-LEX-1 | `` `a${({x: `b${12 / 3}`}).x /* } */}c` `` | String `ab4c` |
| TEMPLATE-LEX-2 | `` (s => [s[0], s.raw[0], s[1], s.raw[1]])`\x${1}\uD800` `` | Undefined, String `\\x`, String `\uD800`, String `\\uD800` |
| TEMPLATE-LEX-2 | `` if (false) { `ok${1}bad\8`; } `` | Parse SyntaxError |
| TEMPLATE-LEX-3 | `` let t; t?.x`p`; `` | Parse SyntaxError |
| TEMPLATE-EVAL-1 | `` let a = { [Symbol.toPrimitive](h) { return h; } }; `a${a}${-0}b`; `` | String `astring0b` |
| TEMPLATE-EVAL-1 | `` let n = 0; try { `${Symbol()}${++n}`; } catch (e) {} n; `` | Number 0 |
| TEMPLATE-EVAL-2 | `` let o = { get f() { return function(s, x) { return [this === o, s[0], x === o]; }; } }; (o.f)`k${o}`; `` | true, String `k`, true |
| TEMPLATE-EVAL-2 | `` let n = 0; try { (0)`${++n}`; } catch (e) {} n; `` | Number 1 |
| TEMPLATE-SITE-1 | `` let t = s => s; let f = () => t`x`; [f(), f(), t`x`]; `` | Entries 0 and 1 are identical. Entry 2 differs. |
| TEMPLATE-SITE-2 | `` let s = (s => s)`${0}`; [Object.isFrozen(s), Object.isFrozen(s.raw), Object.keys(s).join(), Object.getOwnPropertyDescriptor(s, "raw").enumerable]; `` | true, true, String `0,1`, false |
| TEMPLATE-LEX-2 | `` (s => [s[0], s.raw[0]])`a⟦CR⟧⟦LF⟧b\⟦CR⟧c⟦LS⟧⟦PS⟧` `` | Strings `a\nbc\u2028\u2029` and `a\nb\\\nc\u2028\u2029` |
| TEMPLATE-LEX-3 | `` (0)`p${0}`; `` | Parse succeeds, execution throws TypeError |
| TEMPLATE-EVAL-2 | `` function tag(s) { return function (x) { this.result = s[0] + x; }; } (new tag`hi`(3)).result; `` | String `hi3` |

## Decisions

- [Profile and identity](../decisions/template-literal-profile.md) fixes the edition,
  AOT site identity, compatibility and persistence choices for TEMPLATE-SITE-1,
  TEMPLATE-AOT-1, TEMPLATE-DURABLE-1 and TEMPLATE-METER-1.

## Open questions

None.
