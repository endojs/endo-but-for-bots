---
id: regexp-unicode-properties-16
kind: registry
target: rust
depends: [ecma262-regexp-pattern, ecma262-regexp-compile, regexp-unicode-16]
affects: [REEXT-SOURCE-1, REEXT-PROPS-1, REPROP-DATA-1, REPROP-ALIAS-1]
---

# Unicode 16 code-point properties for RegExp u mode

The pinned [ECMAScript 2025 pattern rules][pattern] and
[Unicode property operations and tables][operations] determine the names and aliases.
The [Unicode 16.0.0 UCD archive][ucd] determines the code-point memberships and
enumerated value aliases.
This registry covers code-point properties in `u` mode.
UnicodeSetsMode and the table of binary properties of strings require separate provenance.
Match construction and case-folding consume these raw memberships under their own contracts.

## Raw inputs and verification

Verify SHA-256 on the archive and each named member's unmodified bytes.
Use exact case-sensitive archive member names.
The archive hash matches the [canonicalization registry](regexp-unicode-16.md).

| Input | SHA-256 |
| --- | --- |
| UCD.zip | `c86dd81f2b14a43b0cc064aa5f89aa7241386801e35c59c7984e579832634eb2` |
| PropertyAliases.txt | `33a9f2266ad6b8e8de05c0ea3dfac411ac62cf8839ff1c94057471e4c5f6a2b3` |
| PropertyValueAliases.txt | `440fd3e5460b9bfe31da67b6f923992e1989d31fe2ed91e091c4b8f8e2620bf9` |
| PropList.txt | `53d614508e2a0b2305a8aa21cd60d993de9326cdf65993660dfcce4503548583` |
| DerivedCoreProperties.txt | `39d35161f2954497f69e08bdb9e701493f476a3d30222de20028feda36c1dabd` |
| DerivedNormalizationProps.txt | `4d4c03892dea9146d674b686e495df2d55a28d071ac474041d73518f887abddc` |
| extracted/DerivedBinaryProperties.txt | `1ed4d4791c0e34fcad4dfcb5dd4c4122e16428241b75452f05d780ffa661f89d` |
| emoji/emoji-data.txt | `f1365a5173eee18e1f98b240cdc492e84a25f1ce7e0c9d1094eb29c41a22696a` |
| extracted/DerivedGeneralCategory.txt | `7676ab755a41ef82108460238569e60ad65c191ddafe61b36c6765ec1353f293` |
| UnicodeData.txt | `ff58e5823bd095166564a006e47d111130813dcf8bf234ef79fa51a870edb48f` |
| Scripts.txt | `9e88f0a677df47311106340be8ede2ecdacd9c1c931831218d2be6d5508e0039` |
| ScriptExtensions.txt | `049117ce26b9769fe2749b06eef51a50a89faef4a97764dd2d81daa715980700` |

Verify the two raw HTML imports against the [source revision](../sources.json)
`84b38ad852ff426795fa29cebc06949027336c64`.
The raw rows resolve to the same spelling and canonical name pairs as Tables 69 and 70
of the published edition.
Use those tables for the exact ECMAScript input alphabet independently of UCD alias breadth.

| Root input at the ECMAScript revision | SHA-256 |
| --- | --- |
| [table-nonbinary-unicode-properties.html][nonbinary] | `65557792e43d2f439f8f80674f25e37dff23c14eac0db4e35d231132237c940c` |
| [table-binary-unicode-properties.html][binary] | `a839144ad1c169dbb94d103f94652214d1d680559dacd429f69e570124ce66fb` |

With the original UCD archive and the two original HTML files in the current directory,
print the raw fingerprints and compare each with its entry above.
For a trusted local ECMAScript source clone, use `git show REVISION:FILE` to acquire each
HTML input without changing its bytes.

```sh
shasum -a 256 UCD.zip
for member in PropertyAliases.txt PropertyValueAliases.txt PropList.txt \
    DerivedCoreProperties.txt DerivedNormalizationProps.txt \
    extracted/DerivedBinaryProperties.txt emoji/emoji-data.txt \
    extracted/DerivedGeneralCategory.txt UnicodeData.txt Scripts.txt ScriptExtensions.txt
do
    unzip -p UCD.zip "$member" | shasum -a 256
done
shasum -a 256 table-nonbinary-unicode-properties.html table-binary-unicode-properties.html
```

## Exact spellings

- For a lone spelling use the General_Category value names and aliases from the `gc`
  rows of `PropertyValueAliases.txt` and the binary code-point names and aliases from
  the first column of the binary HTML table.
  Associate each binary spelling with the corresponding second-column canonical name,
  expanding rowspans.
  UCD `PropertyAliases.txt` is an audit input and supplies no extra admitted spellings.
  In particular, ECMAScript admits `White_Space` and `space`, and rejects `WSpace`.
- For a name-value pair, table 69 admits exactly `General_Category` / `gc`,
  `Script` / `sc`, and `Script_Extensions` / `scx`.
  Use the `gc` value rows for General_Category and the `sc` value rows for both script
  properties, consistent with the [UCD property definitions][ucd-guide].
  Use all value fields on those rows, including the first short value, the long value
  and every additional alias.
  Identical spellings on the same row contribute one mapping.
  The 172 Script rows contain 346 value fields and 338 distinct spellings.
  The short and long forms are identical on eight rows, `Ahom`, `Cham`, `Kawi`,
  `Lisu`, `Modi`, `Newa`, `Thai` and `Toto`.
  Reject any alias collision across different values in one family.
  Preserve the distinction between recognized values with empty memberships and
  unrecognized spellings.
- Compare exact ASCII code units, independent of locale.
  Apply no case folding, whitespace trimming, punctuation substitution or loose matching
  to guest spellings.
  File-format whitespace around parsed fields is a delimiter, separate from guest input.
  A lone `Latin` or `Script`, a binary pair such as `Alphabetic=Yes`, a string property
  such as `RGI_Emoji`, and case variants such as `script=Latin` are invalid.

## Code-point membership

Use integer code points from U+0000 through U+10FFFF inclusive, including lone surrogate
values, unassigned values and noncharacters.
Read UTF-8 text only after byte verification.
Separate data records from comments, recognize the stated `@missing` defaults, parse
semicolon-delimited fields, and expand hexadecimal singletons or inclusive ranges.
Normalize each membership to numerically sorted, disjoint, maximally coalesced inclusive
ranges.
Retain admitted keys with empty memberships.
Regeneration uses no host ICU, platform RegExp, case conversion, or locale.
Distribute Unicode's permission and copyright notice with emitted data or its documentation
using the existing [Unicode License V3](../../src/syntax/UNICODE-LICENSE.txt).

### Binary properties

Use the named affirmative rows of the following sources, keyed by the exact canonical
ECMAScript property name.
Membership defaults to false outside those rows.
Ignore other properties present in these source files.

| Membership source | Canonical ECMAScript properties |
| --- | --- |
| PropList.txt (24) | `ASCII_Hex_Digit`, `Bidi_Control`, `Dash`, `Deprecated`, `Diacritic`, `Extender`, `Hex_Digit`, `IDS_Binary_Operator`, `IDS_Trinary_Operator`, `Ideographic`, `Join_Control`, `Logical_Order_Exception`, `Noncharacter_Code_Point`, `Pattern_Syntax`, `Pattern_White_Space`, `Quotation_Mark`, `Radical`, `Regional_Indicator`, `Sentence_Terminal`, `Soft_Dotted`, `Terminal_Punctuation`, `Unified_Ideograph`, `Variation_Selector`, `White_Space` |
| DerivedCoreProperties.txt (18) | `Alphabetic`, `Case_Ignorable`, `Cased`, `Changes_When_Casefolded`, `Changes_When_Casemapped`, `Changes_When_Lowercased`, `Changes_When_Titlecased`, `Changes_When_Uppercased`, `Default_Ignorable_Code_Point`, `Grapheme_Base`, `Grapheme_Extend`, `ID_Continue`, `ID_Start`, `Lowercase`, `Math`, `Uppercase`, `XID_Continue`, `XID_Start` |
| DerivedNormalizationProps.txt (1) | `Changes_When_NFKC_Casefolded` |
| extracted/DerivedBinaryProperties.txt (1) | `Bidi_Mirrored` |
| emoji/emoji-data.txt (6) | `Emoji`, `Emoji_Component`, `Emoji_Modifier`, `Emoji_Modifier_Base`, `Emoji_Presentation`, `Extended_Pictographic` |
| Derived from the domain and General_Category (3) | `ASCII` is U+0000–U+007F. `Any` is the whole domain. `Assigned` is the complement of `Cn` in that domain. |

### General_Category

Read all 30 atomic categories from `extracted/DerivedGeneralCategory.txt`.
Use its explicit `Cn` ranges.
Independently reconstruct the same partition from zero-based field 2 of `UnicodeData.txt`,
expanding paired First and Last records as inclusive ranges and defaulting omitted points
to `Cn`.
Compare the resulting partition over the whole domain.
Derive the single-letter aggregates `C`, `L`, `M`, `N`, `P`, `S` and `Z` as unions
of the two-letter categories with the corresponding first letter.
`LC` is exactly the union of `Ll`, `Lt` and `Lu`.

### Script and Script_Extensions

Read `Scripts.txt` ranges by Script value and resolve their value names through the
`sc` alias rows.
Absent entries have Script `Unknown` (`Zzzz`).
Treat `ScriptExtensions.txt` as explicit replacement sets, with each whitespace-separated
short Script value contributing membership at that range.
Where there is no entry, the Script_Extensions default is the singleton containing the
point's Script.
Do not retain the default in an explicitly replaced set unless it is listed there.
The recognized value `Hrkt` / `Katakana_Or_Hiragana` has empty membership in each family.
[Unicode Script and Script_Extensions defaults][script-guide].

## Independent normalized fingerprints

For each family, order the exact admitted ASCII spellings by byte order.
Emit `spelling<TAB>canonical-key<LF>` for each unique spelling.
Use canonical long names as keys for the two ECMAScript name tables.
Use the first value field (short value) of the UCD `gc` or `sc` row as the key for
enumerated values.

For the range stream for each family, iterate over all its canonical keys in ASCII
byte order and emit `key<TAB>count<LF>` with the number of merged ranges in decimal
without leading zeros.
For each range in ascending order emit the inclusive lower and upper bounds as exactly
six uppercase hexadecimal digits separated by TAB and followed by LF.
Emit a zero-count record for an admitted empty set.
Hash each alias stream and range stream separately with SHA-256.
The independent corpus read reproduced the following fingerprints from the raw inputs.

| Family or table | Keys | Exact spellings | Alias stream SHA-256 | Ranges | Range stream SHA-256 |
| --- | ---: | ---: | --- | ---: | --- |
| Binary code-point properties | 53 | 98 | `95dee8f00be5b1f9bda1434ac5a0eb8b3954692aff89c1d8f919b360ef9e08fc` | 12428 | `c8053b4c51e7c49fdc50fa5837b47cb7e8016075635e18dfff6d5252ce553e2d` |
| Nonbinary property names | 3 | 6 | `fd104d50878fb6e403af9971d952b7ba31c9974bbbea747681b2448282dad5c5` | | |
| General_Category values | 38 | 80 | `10c31647a24072441ea4b6a23460761bcfea72c1699900b51c8f19135a74bd2a` | 6564 | `08a6a70c1c374905657e6c7d909059bd475ca8b0f6131043a5a8c5b77b115ed1` |
| Script values | 172 | 338 | `93899de081c793b577482eb97b82cb7fb09596c47d0350d5bc3ab51e7948c807` | 1708 | `e369ce2b832156d673f13120f48febe945c91b191f2701f607b8fbc9aee00089` |
| Script_Extensions values | 172 | 338 | `93899de081c793b577482eb97b82cb7fb09596c47d0350d5bc3ab51e7948c807` | 2067 | `ef94ab4e55f8da4d110ba203193090a6ac8de0673a3e82b3572243f913b82a45` |

For independent generator comparison, validate every enumerated atomic partition and every
normalized interval boundary, including singleton ranges and transitions to defaults.
Check raw membership witnesses such as U+30FC (Script Common, Script_Extensions Hiragana
and Katakana), U+0041 (default Script_Extensions Latin), U+0378 (unassigned, Script Unknown),
U+D800 (surrogate, Assigned, Script Unknown), U+FDD0 (noncharacter, unassigned),
U+E000 (private use, Assigned), and U+105C0 (Unicode 16 Todhri).
The Unicode domain has 1,114,112 points, of which 294,579 are Assigned and 819,533 are `Cn`.

[pattern]: https://262.ecma-international.org/16.0/index.html#sec-patterns
[operations]: https://262.ecma-international.org/16.0/index.html#sec-runtime-semantics-unicodematchproperty-p
[nonbinary]: https://github.com/tc39/ecma262/blob/84b38ad852ff426795fa29cebc06949027336c64/table-nonbinary-unicode-properties.html
[binary]: https://github.com/tc39/ecma262/blob/84b38ad852ff426795fa29cebc06949027336c64/table-binary-unicode-properties.html
[ucd]: https://www.unicode.org/Public/zipped/16.0.0/UCD.zip
[ucd-guide]: https://www.unicode.org/reports/tr44/tr44-34.html#Property_And_Value_Aliases
[script-guide]: https://www.unicode.org/reports/tr24/tr24-38.html
