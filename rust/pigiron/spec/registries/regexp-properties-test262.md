---
id: regexp-properties-test262
kind: registry
target: rust
depends: [regexp-test262, script-regexp-unicode-properties, regexp-unicode-properties-16]
affects: [REEXT-PROPS-1, REEXT-SOURCE-1]
---

# Native Test262 results for RegExp Unicode property escapes

The `regexp-unicode-properties-development` shard selects executable originals
tagged `regexp-unicode-property-escapes` without `regexp-v-flag` at Test262 revision
`380d42b73e4b386bdd4364655ca130b03c3ba735`.
The pinned tree SHA-256 is
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The selection has 585 strict Script variants: 142 expected parse-phase
SyntaxErrors and 443 expected normal completions.
The shard has no runtime-negative variants.
Independent native checkpoint checks exercise the constructor runtime-negative path.
[Native constructor witness](../../tests/regexp_properties54_checkpoint.rs)

The [per-case ledger](regexp-properties-test262-cases.tsv) preserves the exact path and
variant, original source byte length and SHA-256, metadata, harness list,
expected phase and type, and observed outcome, adapter reply and optional runner detail.
The official runner prepends the usual strict directive and uses the original harness.
The diagnostic uses the same test source and the runner's existing own-method
option for `sta.js`.
The retained cases from the profile-53 run on the candidate executable equal the
predecessor executable's complete selected case records in both modes.
The retained official and diagnostic case records are also identical to each other.

| Run | Passed | Harness error | Failed | Unimplemented |
| --- | ---: | ---: | ---: | ---: |
| Profile 53 official, predecessor and candidate | 12 | 0 | 0 | 573 |
| Profile 53 own-method diagnostic, predecessor and candidate | 12 | 0 | 0 | 573 |
| Profile 54 official | 142 | 435 | 8 | 0 |
| Profile 54 own-method diagnostic | 144 | 1 | 440 | 0 |

Profile 54 passes all 142 original parse negatives before evaluating a harness.
Among those, 130 were unimplemented on profile 53.
All 443 expected-normal records change from unimplemented.
The following observations account for every one of those records.

- The original `sta.js` harness throws a runtime TypeError in 434 cases on its
  assignment to `Test262Error.prototype.toString`, which the locked inherited
  property prevents.
  These original cases stop during the harness.
- Eight generated positives throw parse-phase SyntaxError before harness execution.
  They name the four Unicode 17 scripts `Beria_Erfe`, `Sidetic`, `Tai_Yo` and
  `Tolong_Siki` in each of the Script and Script_Extensions families.
  The locked Unicode 16 alias tables omit those values.
  These are positive failures in the original report.
- The generated `Grapheme_Base.js` case reports `source limit` in both modes.
  Its original 42,771-byte source has 9,106 numeric and punctuation tokens in
  the contents of the four data arrays, already above the inherited 8,192-token
  Script parser cap.
  The adapter reports the admission failure as a harness error in both modes.
- The own-method diagnostic completes `character-class.js` and
  `special-property-value-Script_Extensions-Unknown.js`.
  The former exercises property and complement members in the same bracket class.
  The latter admits the long and short names and values for Script_Extensions Unknown.
- The other 432 own-method cases evaluate all three harness scripts.
  Their first body statement calls the original `regExpUtils.js` helper `buildString`.
  Its initial expression accesses `String.fromCodePoint.apply`, and a direct
  adapter probe confirmed `String.fromCodePoint` is absent in profile 54.
  The diagnostic replies report runtime TypeError after all three harness scripts.
  These cases stop before their property membership assertions.

The property registry retains Unicode 16, so generated expectations over later
Unicode data cannot establish membership parity for that pinned version.
The official count uses results with the original harness.

## Full native comparison

The complete native run attempted 38,163 strict variants with the original harness.
Profile 54 recorded 3,130 passes, 33,903 harness errors, 1,107 unimplemented
variants and 23 failures.
Comparing every one of the 103,719 case records with the archived profile 53 run
found 580 changed records, all previously classified as unimplemented.
Of those, 137 now pass, 435 reach a harness error, and eight reach a failure.
Seven of the new passes are outside this shard.
They are parse negatives for using Unicode properties of strings in `u` mode.
Every remaining change is represented in the shard ledger.

## Replay

Use the native release executable and the pinned archive described in the
[Test262 runner guide](../../conformance/README.md).
The shard invocations used Node 22.23.4, macOS arm64 and the default 5,000 ms
per-case timeout.
Assign absolute paths to `corpus`, `candidate` and `out` before replay.

~~~sh
for profile in 53 54; do
  node conformance/test262.mjs --target native --corpus "$corpus" \
    --engine "$candidate" --script-profile "$profile" \
    --shard regexp-unicode-properties-development --report "$out/$profile-official.json"
  node conformance/test262.mjs --target native --corpus "$corpus" \
    --engine "$candidate" --script-profile "$profile" \
    --shard regexp-unicode-properties-development --diagnose-own-method \
    --report "$out/$profile-diagnostic.json"
done
~~~

Each run has nonpassing entries and returns status 1.
The complete official reports include the full inventory, with execution
limited to the shard.
The diagnostic reports contain only the selected cases.
Report digests include the adapter path.
The comparison joins selected cases by exact path and variant and checks equality
of the complete profile-53 case objects before comparing dispositions at profile 54.

| Artifact | SHA-256 |
| --- | --- |
| Predecessor native executable | `8ba3686363b9db81373de048bc9b51e81e4b8bfce3550eaab63477a8cac63704` |
| Candidate native executable | `089c3ed1d22b9c192aaeb35c56eac2d819cf01086a6430a477cc21c5166262c3` |
| Selector | `7e1042b965290734d3c2af725b9ab774089f22de6b205aee09df2bffa6b0e3a0` |
| Predecessor profile 53 official report | `b2d24fe0a408617106cc8f518d7088c67049bced99152ec4dba1b5d869911780` |
| Predecessor profile 53 diagnostic report | `4a65623ae59b17bc29562b5f4465545d3578cd15d25ddb656898bf04aa7d5226` |
| Candidate profile 53 official report | `fa4115fa095035b7ca61feea8ac6319330002c140885f9be6c0b633a7eca46d7` |
| Candidate profile 53 diagnostic report | `3989842fff269e262932f102c6a70e84b3388c5bc344853277a74b4b075b2acd` |
| Candidate profile 54 official report | `4b10c9e72bf67490608340cf3d659b1c5dff2743e4bbe0251d324752554c766d` |
| Candidate profile 54 diagnostic report | `c2551ad27b4fc67289dd40827f8349cceb2b7f853846ea6e235391f3bf1e1b46` |
| Per-case ledger | `e4bb426ff5553561f9f277a30aa15d31c705459c163a8e0f90276241ec490c34` |
