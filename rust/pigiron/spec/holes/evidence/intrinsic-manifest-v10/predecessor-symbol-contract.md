# Inherited contract for well-known symbol spellings

The manifest adds no symbol identity at versions 3 through 10.
The base requirement makes the lookup domain finite and its spellings exact.
The public inventory checks the inherited v9 results against its locked implementation.

## intrinsic-manifest

Node SHA-256 `99e6e9469ea569eeb4568711a059cf6131a048a51cd4507bd12176cfbe28b497`.

> - **INTRINSIC-SYMBOL-1** — Exactly the ECMA-262 2025 Table 1 symbols appear,
>   in this order: `asyncIterator`, `hasInstance`, `isConcatSpreadable`,
>   `iterator`, `match`, `matchAll`, `replace`, `search`, `species`,
>   `split`, `toPrimitive`, `toStringTag`, `unscopables`.
>   These are exact case-sensitive names. Guest descriptions prepend `Symbol.`.
>   Each corresponding own string data property on `Symbol` holds that canonical
>   symbol. The VM supplies the registry and fresh symbols in disjoint identity
>   domains and retains registered and fresh identity across checkpoint reopening.

## intrinsic-manifest-v3

Node SHA-256 `53e69705b6bab4b71b067a6e4a1f5e6ab291b1557f726cabd629fd18a3ac4521`.

> - **INTRINSIC-V3-GLOBALS-1** — Preserve the exact ordered v2 global recipes, flags,
>   protected names and symbol enumeration.
>   Map and Iterator global recipes reference the same respective canonical objects as the
>   corresponding constructor descriptors.
>   Lookup protects each initial global plus eval and Function, using exact UTF-16 comparison.

> - **INTRINSIC-V3-GLOBALS-1** — Compare the ordered global recipes, identity bridge,
>   well-known symbols and protection against v2, including case-mismatched lookups and
>   a query containing an unpaired surrogate.

## intrinsic-manifest-v4

Node SHA-256 `3a096e5151d8f4343adbe4fcf7119acc245724d5766ee8d1e103692db0580dc0`.

> - **INTRINSIC-V4-GLOBALS-1** — Reuse v3's ordered global recipes, protected names
>   and well-known symbol identities.
>   Iterator instance creation and the String prototype link make all additions
>   reachable. No global or constructor named StringIterator is installed.

## intrinsic-manifest-v5

Node SHA-256 `04467fb51d2ba6a28b3c6457ad1d98976c8013f8dbf682b8626efb27b82ee505`.

> - **INTRINSIC-V5-GLOBALS-1** Reuse the exact v4 initial global recipes, protected
>   names and well-known symbol identities and order. Both added methods are reached
>   by descriptors on the existing canonical Promise prototype.

> - **INTRINSIC-V5-GLOBALS-1** Compare all global recipes, protected names and symbol
>   rows with v4. **INTRINSIC-V5-HOST-1** Inspect the imports of the linked Wasm
>   metadata check and execute it using the browser host.

## intrinsic-manifest-v6

Node SHA-256 `8535b0c5df6f30eb6db863393ebb7163af523ae766352f3983b45038d54be994`.

> - **INTRINSIC-V6-GLOBALS-1** Reuse v5 initial global recipes, protected names and
>   well-known symbol identities and order. For every Rust string `s`, `symbol(s)`
>   returns exactly the same `Option<SymbolId>` as v5, including unknown and
>   noncanonical spellings. Expose the two added methods through the
>   existing Object constructor and its canonical method edges.

> - **INTRINSIC-V6-GLOBALS-1** Compare all global recipes, protected name tests and
>   ordered symbol identities with v5. Compare both successful and absent
>   `symbol(s)` results for canonical names, source notation, embedded NUL,
>   leading or trailing whitespace, and Unicode variants. The existing Object global refers to the
>   same canonical v6 Object as introspection does.

## intrinsic-manifest-v7

Node SHA-256 `b6fcf456506b70cb8a068e140dda64c90347beca2c4a1c2050d7c284c7e915ce`.

> - **INTRINSIC-V7-GLOBALS-1** Preserve all v6 global recipes and protected names
>   apart from the exact additions above. The Math global resolves to the same object
>   as canonical Math lookup. Every well-known SymbolId and its lookup and enumeration
>   order agree exactly with v6.

> - **INTRINSIC-V7-GLOBALS-1** Query global order and values and compare with v6
>   after removing Math. Protection adds Math alone. Strings `math` and `Math\0`
>   are not protected by the new rule. Compare all Symbol tokens, names and order.

## intrinsic-manifest-v8

Node SHA-256 `3cd1937866233bd33d69e8b686289e0893208ba829e890286364be2bdf0d76dd`.

> - **INTRINSIC-V8-GLOBALS-1** Reuse v7 initial global recipes, protected names and
>   well-known symbol identities and order. The Array global refers to the same
>   canonical v8 Array as identity lookup. Math and its methods retain the same
>   canonical v7-to-v8 bridge.

> - **INTRINSIC-V8-GLOBALS-1** Compare all global names, recipes, flags, protected
>   names and symbol lookup/order with v7 after lifting. Inspect the canonical
>   Array global and Math.max reached from the Math global.

## intrinsic-manifest-v9

Node SHA-256 `918ea378fb4fd9a866ac06cca2dba8dbf8d2e48d3087a04e95db8b2c0d1c6fa3`.

> - **INTRINSIC-V9-GLOBALS-1** Lift v8 global recipes, flags, protected names,
>   symbol IDs and symbol order unchanged. The Math global and intrinsic lookup
>   resolve to the same Math, whose pow edge resolves to the canonical Math.pow.

> - **INTRINSIC-V9-GLOBALS-1** Compare all global names, lifted recipes, flags,
>   protected names and symbol lookup/order with v8. Reach the canonical Math.pow
>   by looking up `pow` from the Math global.


## Global flags and graph hash

The base requirement INTRINSIC-GLOBALS-1 specifies that all ordered initial binding recipes
have all three flags false. The successive manifest requirements above preserve those recipes.
Version 7 adds Math with all flags false, as specified in the v7 contract.
The successor generations preserve that entry. The compiled v9 inventory supplies the flag
values for all 26 entries individually.

The raw v9 Markdown digest above covers the entire file. SpecGraph's node hash excludes the
Open questions section and trims trailing whitespace from the remaining normative text.
The v9 file ends with Open questions; the SHA-256 of its preceding text after trimming
is the nodeHash in the reviewed graph lock.
