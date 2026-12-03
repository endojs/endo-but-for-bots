---
id: string-char-code-at-test262
kind: registry
target: rust
depends: [string-char-code-at, script-string-char-code-at, string-slice-code-units-test262, test262]
affects: [STRCCA-QUAL-1]
---

# Native Test262 qualification for charCodeAt

Use the unmodified pinned corpus revision
`380d42b73e4b386bdd4364655ca130b03c3ba735`, corpus tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
Join the [focused table](string-char-code-at-test262.tsv) to the pinned
103,719-record original inventory.
The table SHA-256 is
`e785ffa54ad15c728d3139ca4e5a45849b123825493cdfdafbbe162affec9af3`.
It contains 94 original path and variant records, including 22 source-reference originals.
The source-reference set is the UTF-8 corpus test paths matching the literal identifier
`charCodeAt` outside the direct directory, including property queries, applicability
controls and diagnostic-only mentions. It does not establish executable dependence.
The direct charCodeAt directory has 25 originals and 50 variants in the
frozen native profile 46 report.
Those variants record 25 excluded, 24 harness errors and one unclassified.
The unclassified strict `S15.5.4.5_A1.1.js` calls direct eval, a distinct
runtime source evaluation prerequisite. Retain its original disposition
until applicability is independently reviewed.

Run the 25 direct originals and interdependencies through the profile 47 and
candidate 48 selectors with original files and original prescribed harness.
Preserve the exact path, variant, original source hash, flags, features,
includes, locale and negative phase/type for each record.
Compare the full unsharded inventory across those selectors and recheck
retained 46 and 45 through their own selectors.
Report exact changed IDs with phase, failure, reply and cause. Preserve the
denominator and show all skips, exclusions, unclassified cases and blockers.
The 13 previously observed Annex B RegExp syntax and two Unicode 17 identifier
positive failures are retained as observed. No applicability change is made.

Prioritize reached `pos-coerce-err.js`, `pos-coerce-string.js`,
`pos-rounding.js`, `this-value-not-obj-coercible.js` and the borrowed receiver
cases; classify `name.js`, `S15.5.4.5_A10.js` and
`Object/getOwnPropertyDescriptor/15.2.3.3-4-64.js` against the locked descriptor policy.
Classify construction include requirements independently. Check both supplementary
surrogate reads in `language/source-text/6.1.js` and the callable property queries
in `S11.2.1_A4_T5.js` when the original bodies are reached. Track Annex B
RegExp, JSON, Intl and staging prerequisites at the actual failure site. Directed locked checks supply separate metadata, UTF-16,
coercion order, transfer and exact fuel evidence. Past original String
body diagnostics found eight profile 45 bodies calling the absent method.
The fromCharCode rows in the adjoining inventory are source-confirmed callers.
A RegExp poisoned-standard-library case also names charCodeAt; its own
primordial changes and Symbol.replace behavior need separate qualification.
String.match, replace and other RegExp prerequisites retain their own status.
The presence of a method name in a source file provides discovery evidence.

An original harness error remains a harness error in the official results.
Use independent directed guest checks to isolate compiler and native behavior
when upstream scaffolding prevents reaching it. Count every reached applicable
body divergence attributable to this method as a qualification failure.

The native runner accepts `--shard string-char-code-at-development` for the
44 strict records eligible to execute under the pinned applicability policy.
The full report also retains the 47 sloppy exclusions, two strict exclusions
and one strict unclassified direct-eval record from this table.
