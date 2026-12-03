---
id: regexp-property-data
kind: behaviour
target: rust
world: closed
prefix: REPROP
depends: []
sources: [upstream:ecma262-regexp-pattern, upstream:ecma262-regexp-compile]
---

# Unicode 16 code-point property data for RegExp

## Contract

Provide the exact code-point property sets used by ECMAScript 2025 Unicode-mode RegExp.
The [Unicode property registry](../registries/regexp-unicode-properties-16.md) fixes the
ECMA-262 alias tables, Unicode 16.0.0 input bytes, extraction rules and independent fingerprints.

The leaf exposes raw membership over numeric code points.
A frontend supplies the spelling inside the braces after splitting an optional property-name and
value pair.
A matcher owns folding and complement order, and guest integration owns UTF-16 coordinates,
including projection from a starting offset inside an intact surrogate pair.
Admission of properties of strings and `v`-mode class operations belongs to a separate increment.

### Rust package and targets

Generate `pigiron-regexp-property-data` at `gen/regexp-property-data`, version `0.0.0`,
unpublished, with Rust edition 2024 and zero Cargo dependencies.
Build a featureless safe Rust library from `src/lib.rs` with unsafe code forbidden.
Disable automatic binary, example, integration test and benchmark targets, and disable library
unit tests and doctests.
Register the independent Cargo integration test target `checks` at `check/checks.rs`.

### Public declarations

`PropertyId` is opaque and implements `Clone`, `Copy`, `Debug`, `Eq`, `Hash` and `PartialEq`.
`Range` implements `Clone`, `Copy`, `Debug`, `Eq` and `PartialEq`.

```rust
pub struct PropertyId { /* private */ }

pub struct Range {
    pub first: u32,
    pub last: u32,
}

pub fn resolve_lone(spelling: &[u16]) -> Option<PropertyId>;
pub fn resolve_pair(name: &[u16], value: &[u16]) -> Option<PropertyId>;
pub fn ranges(property: PropertyId) -> &'static [Range];
pub fn contains(property: PropertyId, code_point: u32) -> bool;
```

The inclusive endpoints and the membership input use integer code-point values.
The domain is U+0000 through U+10FFFF, including U+D800 through U+DFFF.
A property identity is local to this library revision.
Its hash, representation and address carry no wire meaning.

## Requirements

- **REPROP-DATA-1** — Generate the complete byte-reproducible Unicode 16.0.0 property data
  from the registry's digest-verified inputs.
  Provide one distinct identity for each of 53 binary properties, 38 General_Category values,
  172 Script values and 172 Script_Extensions values.
  Preserve distinct identities even when their memberships coincide or are empty.
  Aggregate category values are the unions specified by the registry.
  Apply `Cn` and `Unknown` defaults to the appropriate uncovered code points.
  For a code point lacking a ScriptExtensions row, use its Script value as a singleton.
  An explicit ScriptExtensions row supplies the complete set of memberships for that code point.
  Synthesize `ASCII`, `Any` and `Assigned` from the registry's definitions.
  Include the Unicode License V3 notice via the documented package-relative reference.
- **REPROP-ALIAS-1** — Resolve full exact UTF-16 spellings to their canonical property identities.
  A lone spelling accepts the 80 distinct General_Category value spellings and the 98 distinct
  ECMAScript binary property spellings.
  An explicit pair accepts `General_Category` or `gc`, `Script` or `sc`,
  and `Script_Extensions` or `scx`.
  The Script and Script_Extensions value dimensions use the same 338 distinct spellings and
  resolve to different identities for each dimension.
  Each alias for a family and value resolves to the same identity as its canonical spelling.
  Names have one or more ASCII letters or underscores.
  Value and lone spellings additionally admit ASCII decimal digits.
  Return None for any other sequence or unlisted spelling, including binary names in pairs,
  script values used alone, properties of strings, unpaired surrogates and embedded NUL.
  Comparisons preserve case, underscores and every input code unit exactly.
- **REPROP-QUERY-1** — For each identity, return the immutable slice of maximal inclusive ranges
  in increasing order by first endpoint.
  The ranges are nonempty intervals within the domain, pairwise disjoint and nonadjacent.
  An empty set has an empty slice.
  Membership is true exactly inside a returned range and false above U+10FFFF.
  Compile aliases and ranges into compact immutable tables with no runtime initialization,
  allocation, I/O, locale query or host Unicode dependency.
  Reject an overlength spelling before reading its elements using the registry's maximum
  accepted spelling length of 28 UTF-16 units.
  Resolve through at most two binary searches, each taking at most ten comparisons over the
  exact spelling tables including the final equality check.
  Each comparison inspects at most 28 UTF-16 units after length handling.
  Expose the range slice in constant work and check membership in at most eleven comparisons
  with ranges, including any final check, without scanning or allocating a set.

## Vectors

Independently inspect every admitted spelling in the pinned ECMA tables and Unicode alias rows.
Compare all alias and canonical range fingerprints from the registry.
Assert that aliases coalesce and the full canonical identity inventory is distinct across and
within families, including the empty Script and Script_Extensions sets for `Hrkt`.
Cross-check General_Category independently using UnicodeData First and Last rows and the
unassigned default, and Bidi_Mirrored using the UnicodeData mirrored field.
For each maximal interval probe both endpoints and both adjacent inputs where in domain,
including isolated singletons and gaps.
Verify the empty and out-of-domain cases separately and compare membership against the
independent property oracle.
Confirm byte-identical offline regeneration from the verified inputs.
Exercise deliberate changes to default ranges, explicit ScriptExtensions replacement, alias
normalization, membership edges and range ordering with the independent and adversarial checks.

| Query | Expected observation |
| --- | --- |
| `Lu`, `Uppercase_Letter`, `gc=Lu` | Same one identity, includes ASCII A and excludes ASCII a. |
| `Uppercase` versus `gc=Lu` | Distinct identities. U+2160 belongs to Uppercase and to category Letter_Number. |
| `sc=Grek`, `Script=Greek`, `scx=Grek` | The first two are equal. The third identity is distinct. |
| `sc=Common`, `scx=Common`, `scx=Hira`, `scx=Kana` at U+30FC | True, false, true, true respectively. |
| `sc=Unknown`, `scx=Zzzz` at U+0378 | Both contain the code point through their respective defaults. |
| `sc=Hrkt` versus `scx=Katakana_Or_Hiragana` | Both resolve and have empty ranges, with distinct identities. |
| `sc=Todr` at U+105C0 | True using the Unicode 16 Todhri assignment. |
| `Cs`, `Any` and `Assigned` at U+D800 and U+DFFF | All three contain both surrogate endpoints. |
| `Cn`, `Assigned` and `Any` at U+10FFFF | True, false, true respectively. |
| `ASCII` at 0x7F and 0x80 | True then false. |
| `Any` at 0x110000 and `u32::MAX` | False for both. |
| `gc=cntrl`, `gc=digit`, `sc=Qaac`, `scx=Qaai`, `space` | Exact aliases resolve to Control, Decimal_Number, Coptic, Inherited and White_Space respectively. |
| `ASCII=Yes`, `sc=latin`, `SC=Latn`, `sc=Old Persian`, `sc=Old-Persian`, `Latn`, `IsGreek`, `Basic_Emoji` | None for each. |
| Empty spelling, `ASCII` plus NUL, `ASCII` plus unpaired surrogate, and a same-length spelling with an ASCII unit's high byte changed | None for each. |

## Decisions

[Lock the code-point property data independently](../decisions/regexp-property-data-v1.md).
The [pattern extensions contract](regexp-pattern-extensions.md) retains frontend and matcher
integration obligations.

## Open questions

None for raw property resolution and membership.
