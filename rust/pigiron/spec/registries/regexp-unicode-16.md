---
id: regexp-unicode-16
kind: registry
target: rust
depends: [ecma262, regexp-matcher]
affects: [REMATCH-CASE-1, REMATCH-SET-1, REMATCH-ASSERT-1]
---

# Unicode 16 RegExp character canonicalization

Use the [ECMAScript 2025 Canonicalize operation][canonicalize], [CharacterSetMatcher][matcher]
and [WordCharacters][word], with the pinned [Unicode 16.0.0 Default Case Algorithms][casing]
and [UAX #44 case properties][properties].
The matcher depends on this registry independently of artifact encoding and intrinsic installation.
It receives matching characters after decoding and owns class structure, UTF-16 offsets and fuel.

## Pinned input and deterministic extraction

Obtain [UCD.zip][ucd] and verify the archive and exact raw member bytes with SHA-256.
Process members by their exact names at archive root.

| Input | SHA-256 |
| --- | --- |
| UCD.zip | `c86dd81f2b14a43b0cc064aa5f89aa7241386801e35c59c7984e579832634eb2` |
| CaseFolding.txt | `6f1f9c588eb4a5c718d9e8f93b782685e5c7fec872cf05e8e6878053599e09bb` |
| UnicodeData.txt | `ff58e5823bd095166564a006e47d111130813dcf8bf234ef79fa51a870edb48f` |
| SpecialCasing.txt | `8d5de354eef79f2395a54c9c7dcebbaf3d30fc962d0f85611ea97aa973a0c451` |

The same archive contains the `DerivedCoreProperties.txt` bytes pinned by the
[identifier registry](strict-parse-slice.md).
Include the [Unicode License V3][license] copyright and permission notice with the tables or
their documentation, using the existing PigIron license at
`src/syntax/UNICODE-LICENSE.txt` through a documented package-relative reference.
Regeneration consumes a local digest-verified input and emits sorted tables byte-for-byte
identically independently of locale, toolchain casing, and extraction directory.
Runtime uses compiled immutable table data and has no archive, locale, or system Unicode dependency.

- Unicode ignore-case uses only status C or S in `CaseFolding.txt`.
  Require exactly one destination code point per kept source, with absence meaning identity.
  Full F and Turkic T rows supply no entries.
- Legacy ignore-case starts with UnicodeData zero-based field 12, Simple_Uppercase_Mapping.
  Apply unconditional SpecialCasing overrides using the upper field, zero-based field 3,
  when the condition field is empty. Apply an override even when it expands or is identity.
  Verify that the sole locale-neutral conditional record, Final_Sigma at U+03A3,
  leaves uppercase unchanged. Other conditional entries in this pinned file are locale tailoring.
  Default to identity where no mapping is given.
  For BMP sources, keep a destination only if the full uppercase sequence encodes as exactly
  one UTF-16 unit and the source is ASCII or the destination is non-ASCII.
  Otherwise the source is its own canonical representative.
- Emit only nonidentity entries. Each retained destination is itself canonical.
  Build reverse groups keyed by that destination, with the destination and every source
  exactly once in each group. Sort keys and group members numerically.

## Pure Rust interface and bounded work

Use a crate-internal safe Rust provider with immutable table data and no allocation.
The matcher calls the provider only when ignore-case applies.
`Mode` selects `Unit` for legacy unflagged decoding or `Unicode` for Unicode decoding.

```rust
trait Canonicalize16 {
    fn canonicalize(&self, mode: Mode, input: u32) -> u32;
    fn variants(&self, mode: Mode, input: u32, out: &mut [u32; 4]) -> usize;
}
```

`variants` writes a prefix of one to four distinct numerically ordered members, including
the original input, and returns that prefix length. The caller only inspects that prefix.
The input is a UTF-16 unit in code-unit matching, or a code point including unpaired surrogate
values in Unicode matching. Decode intact surrogate pairs only in Unicode mode at the matcher.
Surrogate values always compare as themselves, are singleton equivalence groups and are
outside the word set. Out-of-domain u32 inputs are singleton identity values outside the
word set. Sensitive matching uses identity for every character within its active domain.
No input passes through Rust `char` or a lossy UTF-16 conversion.

For a literal use equal canonical representatives.
For an ordinary inclusive range use existence of any member of the subject's equivalence class
inside the raw numeric interval.
For an ordinary outer negated class, determine existence over the whole class set, then invert
once. When an admitted built-in complement is embedded in a class, preserve its own complement
semantics as a separate operand of the union. Character-class set operations under `v`, if
admitted later, require their own folding and complement order.
No case handling scans a numeric range, the input text or the whole pinned table.
A binary search over at most 1,484 sorted entries takes at most 11 midpoint probes with a
shrinking half-open interval. Canonicalization needs at most one such search.
Equivalence needs at most two, one forward and one reverse, plus a bounded copy of up to four
entries. Testing membership in a supplied interval needs at most four member checks in
addition to any equivalence lookup. The matcher accounts for its iteration over class operands
and can fold the leaf's fixed work into its operation’s preflight charge.

The basic word set consists of ASCII letters, decimal digits and U+005F.
Use that set for legacy and sensitive matching.
Unicode ignore-case adds precisely U+017F and U+212A, derived by testing the folded values
against the same basic set. The matcher supplies false for word membership before the first
or after the last input element and computes boundaries from adjacent membership.

## Data acceptance and independent witnesses

Independently parse the exact input members and compare emitted canonicalization for every
legacy unit and every Unicode code-point value, including unassigned code points and all
surrogates. Verify sorted uniqueness, absence of identity rows, exact reverse partition,
canonicalization idempotence and source bounds. Verify the expected sizes below.

| Mode | Nonidentity rows | Nontrivial reverse groups | Maximum members |
| --- | ---: | ---: | ---: |
| Legacy ignore-case | 1166 | 1141 | 4 |
| Unicode ignore-case | 1484 | 1454 | 4 |

The following fingerprints cover every input in ascending order from zero through FFFF
in Unit and 10FFFF in Unicode, inclusive.
For the canonical stream append the representative as a big-endian four-byte integer.
For the variants stream append the count as one byte, then each member of the returned
prefix as a big-endian four-byte integer.
Include singleton groups and surrogate inputs. Unused output slots contribute no bytes.
Compute SHA-256 separately for each stream with no separators, headers or final newline.

| Mode | Stream | SHA-256 |
| --- | --- | --- |
| Unit | canonical | `6d2cddc66cff1b9f0a5bfc969594fb1882d4963343793e22b6c0222fa8f1d651` |
| Unit | variants | `9b223d9c81e303aa7042e0d797a3403f8ad37c44b35c5bfec4dcb8ca0165010f` |
| Unicode | canonical | `dfcf2384ab399b28c35596eecdd81a8bb062abe1cab7a435c461962127532337` |
| Unicode | variants | `ca6b3758e7372c99100fc8a313df0ccbb85bef1de4e3d4284f706d472b1c7436` |

Require these explicit expected canonical values. Hex is used throughout.

| Input | Legacy /i | Unicode /iu | Witness |
| --- | --- | --- | --- |
| 006B | 004B | 006B | ASCII uppercase vs simple fold |
| 212A | 212A | 006B | Kelvin sign contributes to Unicode word set |
| 017F | 017F | 0073 | Legacy ASCII restriction despite simple uppercase 0053 |
| 0131 | 0131 | 0131 | Legacy ASCII restriction on dotless i |
| 0130 | 0130 | 0130 | Full and Turkic-only folding entries |
| 03A3 | 03A3 | 03C3 | Capital sigma |
| 03C2 | 03A3 | 03C3 | Final sigma compares equal to ordinary sigma |
| 00DF | 00DF | 00DF | Full uppercase SS and full fold ss expand |
| 1E9E | 1E9E | 00DF | Capital sharp S uses the S row alongside its F row |
| 1F80 | 1F80 | 1F80 | Full expansion overrides UnicodeData uppercase 1F88 |
| 1F88 | 1F88 | 1F80 | Greek precomposed pair folds together only in Unicode mode |
| 0264 | A7CB | 0264 | Unicode 16 ram's-horn mapping |
| A7CB | A7CB | 0264 | Unicode 16 ram's-horn mapping |
| 10400 | outside domain | 10428 | Supplementary Deseret pair |
| D800 | D800 | D800 | Lone leading surrogate |
| DC00 | DC00 | DC00 | Lone trailing surrogate |

Also verify `[a-z]` and `\\w` accept U+212A and U+017F only with both Unicode and
ignore-case enabled, and `[^a-z]` rejects them there.
A range containing only U+212A accepts ASCII k under Unicode ignore-case even though the
representative lies outside the raw interval.
For Unicode ignore-case, the numerically ordered iota group is
U+0345, U+0399, U+03B9 and U+1FBE.
Verify positive and inverted class witnesses, both input edges for word boundary checks,
and exact UTF-16 span accounting for supplementary and lone-surrogate witnesses.

[canonicalize]: https://262.ecma-international.org/16.0/index.html#sec-runtime-semantics-canonicalize-ch
[matcher]: https://262.ecma-international.org/16.0/index.html#sec-runtime-semantics-charactersetmatcher-abstract-operation
[word]: https://262.ecma-international.org/16.0/index.html#sec-runtime-semantics-wordcharacters-abstract-operation
[casing]: https://www.unicode.org/versions/Unicode16.0.0/core-spec/chapter-3/#G33992
[properties]: https://www.unicode.org/reports/tr44/tr44-34.html#Case_Properties_Table
[ucd]: https://www.unicode.org/Public/zipped/16.0.0/UCD.zip
[license]: https://www.unicode.org/license.txt
