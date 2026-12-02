---
id: generator-test262
kind: registry
target: rust
depends: [script-generators, test262, test262-interpretation]
affects: [TEST262-SELECT-1, TEST262-RUN-1, BROWSER-PARITY-1]
---

# Synchronous generator qualification

Use the Test262 corpus at the pinned revision in sources.json.
Inventory strict variants under these roots, preserving existing mode, negative-phase
and metadata rules. This registry is the review perimeter, and exact selected IDs
and dispositions belong in the executable conformance profile upon implementation.

- `test/language/statements/generators/` and `test/language/expressions/generators/`
- `test/language/expressions/yield/`
- `test/language/expressions/object/method-definition/` for the generator-method files,
  including `gen-*`, `generator-*` and generated `gen-meth-*` cases
- `test/built-ins/GeneratorFunction/` and `test/built-ins/GeneratorPrototype/`
- Newly unblocked strict cases elsewhere that use ordinary synchronous generators
  while exercising an already admitted consumer or language feature

The `synchronous-generators-development` shard selects 695 strict cases from the
six generator-specific groups above. In the pinned inventory these groups contain
752 excluded variants and two variants awaiting applicability review.
The sorted selected IDs with a final LF have SHA-256
`23e9f0820489b8a4e5549e6bbe7b151534eb0d68f63a100d0318e4c281b2b936`.
The frozen native profile 27 baseline reports 694 unimplemented and one harness
error in this shard. All 695 records match the full native profile 27 run.
The full run on this selector selected 38,163 variants, with 380 passes,
19,691 harness errors and 18,092 unimplemented cases.
All 103,719 inventory records match the previous native profile 27 qualification
using the earlier selector.
The matched full report SHA-256 is
`b71b0972e95a68fb6261b7e1254dcf776a3661fd8171829a4bbd8f449f00c7ce`.

The two cases awaiting applicability review both require executing a direct eval.
In `test/language/statements/generators/cptn-decl.js#strict`, eval exposes the
completion values of Scripts containing generator declarations.
In `test/language/expressions/generators/named-strict-error-reassign-fn-name-in-body-in-eval.js#strict`,
eval attempts to assign to the generator expression's own name binding.
Rejection at the disabled eval entry point cannot establish the expected rejection
of that assignment.

Representative strict candidates from the pinned corpus include these paths.

| Test262 path relative to test/ | Observation |
| --- | --- |
| language/statements/generators/dflt-params-abrupt.js | Formal initialization failure is synchronous |
| language/statements/generators/yield-star-after-newline.js | Parse error for a newline between yield and star |
| language/expressions/generators/param-dflt-yield.js | Parameter early error |
| language/expressions/object/method-definition/generator-super-prop-body.js | Method home and receiver |
| language/expressions/object/method-definition/generator-name-prop-symbol.js | Computed symbol method name |
| language/expressions/yield/star-iterable.js | Delegation through ordinary iterable protocol |
| language/expressions/yield/star-return-is-null.js | Absent return behavior |
| built-ins/GeneratorPrototype/next/from-state-executing.js | Synchronous self-reentry rejection |
| built-ins/GeneratorPrototype/return/from-state-suspended-start.js | Early return permanently completes |
| built-ins/GeneratorPrototype/return/try-finally-within-finally.js | Return suspended in an active finally |
| built-ins/GeneratorPrototype/throw/try-catch-within-try.js | Throw injected at the saved site |
| language/expressions/object/method-definition/generator-prototype-prop.js | Per-method prototype graph |

Distinguish a supported syntax negative from a positive case using class or async
generator syntax, Annex B, a later intrinsic, unsupported harness APIs, dynamic
compilation or independent unsupported grammar. Parse negatives must fail at parse
or verification in the prescribed phase, before running the source.
A case requiring successful dynamic constructor use or mutable shared intrinsics
has the documented lockdown disposition. Review cases that inspect shared
GeneratorFunction and GeneratorPrototype descriptor flags or extensibility against
the v13 frozen shape. Per-generator and per-function extensibility assertions remain
applicable. Do not treat a result difference on an ordinary admitted case as a
lockdown disposition. Keep the original corpus sources and exact strict IDs.

Run a generator-focused shard in the native runner, the matching browser subset,
and a full strict predecessor comparison. Record the pinned tree digest, runner
and selector digests, profile/manifest tuple, result counts, exact IDs affected
and reasons for remaining dependency dispositions. Test262 does not exercise the
checkpoint frame format, fuel truncation, failed publication or logical transfer.
Run the separate registry's persistence and failure vectors for those obligations.

## Frozen native profile 28

The native candidate selects Script profile 28, artifact wire 1, Script goal 1,
mask `0x0fffffff`, checkpoint format 28, schedule `pigiron-script-work-28`
and manifest `locked-realm-bootstrap-v13`.
The final replay froze the sources after the consumer transfer view fix in
`/private/tmp/pigiron-generator-native-final.uul2mLyA`.
The initial candidate evidence remains in `/private/tmp/pigiron-generator-native.tnb0bxey`.
Recompiling the native Test262 executable reproduced the initial executable digest.
The final replay used a 5,000 ms timeout per case and recorded zero timeouts.
A second replay in `rebuilt/` differed in one row when
`test/language/expressions/right-shift/S11.7.2_A4_T4.js#strict` timed out.
An isolated replay at the same timeout reproduced the primary run's harness error.
The counts below use the complete primary reports.
The unmodified upstream shard passed 94 parse negatives, reached the inherited
frozen `toString` assignment in upstream `sta.js` in 589 cases and stopped at
unsupported source syntax in 12 cases.
The selected cases and their upstream sources are preserved.
All 695 shard records match the corresponding full-run records.

| Input or report | SHA-256 |
| --- | --- |
| Pinned Test262 tree | `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0` |
| Runner file | `726d76a73986602c98fa8841a808801c823239d1dc0c7a92347544e431b9e2ed` |
| Selector file | `afa329aa9f6614159f5e260bf850b982554294b0e462a707457102503c013f97` |
| Effective selector | `da93cc99710a47cd472d0cbcc5e0f47385dd1857a87d6b4e6d5df05b026f6f86` |
| Final frozen source archive (`source-portable.tar.gz`) | `6755dcb2a0ca895c2b9cc456b7e87aaf83fe1891bcd606628fece74e36c09927` |
| Final frozen source digest manifest | `f61da8d7b8a14f88d46d2d476f8ace7578117a98c6bf9a4b1fa624301dcf6af1` |
| Manifest v13 implementation | `d06c2b41b1252fc8ecbfc1f885dde948b712091de6ff9306a75133d7f2e55a31` |
| Native candidate | `1d382bdebed81042145bc437f960da30a506304cca40eaa820918105cf792e14` |
| Native profile 28 shard | `715733b03a3a9cc177b3a15961e9090694a0df350b4b1f9cb27af93aaa514e01` |
| Native full profile 27 on the candidate binary | `667cb708c1e8cf849d6214024832f78daf1572e2d90d9a289c9dd6cdd987e5ba` |
| Native full profile 28 on the candidate binary | `0321202cf392158c2c0feac46431f597dabb87377bb0481a641295b6adc34946` |
| Exact full-run transitions | `733dcac0325db935dd6bf803e07cc11eefc4dc123af09332aa4ffeee04e1da0b` |

The candidate run on profile 27 matches all 103,719 inventory records from the
frozen predecessor, including the 38,163 selected cases.
The full native runs have the following outcomes.

| Profile | Passed | Harness error | Unimplemented |
| --- | ---: | ---: | ---: |
| 27 | 380 | 19,691 | 18,092 |
| 28 | 558 | 20,974 | 16,631 |

Exactly 178 unimplemented cases now pass parse-negative checks, including 94 from
the shard and 84 elsewhere.
Another 1,283 unimplemented cases now reach the upstream `sta.js` TypeError,
including 588 from the shard and 695 elsewhere.
The remainder of the inventory matches record for record.
`transitions.json` contains the exact case IDs and both records for each transition.
The exclusion ledger remains under review.

Replay the matched full runs, generator shard and diagnostics from the frozen
native inputs.

```sh
run=/private/tmp/pigiron-generator-native-final.uul2mLyA
replay=$(mktemp -d)
bash "$run/official-suite.sh" \
  "$run/source/rust/pigiron/conformance/test262.mjs" \
  "$run/test262-380d42b73e4b386bdd4364655ca130b03c3ba735" \
  "$run/native" /private/tmp/pigiron-generator27-matched-full.json "$replay"
```

### Reduced harness diagnostics

The separate diagnostic used the same strict test bodies and changed two harness
operations.
It defined the fresh `Test262Error.prototype.toString` property explicitly,
with the assignment's normal own-property flags.
In `propertyHelper.js`, it obtained Function.prototype through the prototype
of an ordinary function, avoiding the missing global `Function` binding.
The diagnostic results do not enter the Test262 counts.

The reduced diagnostic passed the same 94 parse negatives and 548 body checks,
including both assertions that ordinary generator functions reject construction.
The remaining 53 cases have the following dispositions.
`diagnostic-dispositions.json` contains the exact IDs by disposition.

| Disposition | Count |
| --- | ---: |
| Successful dynamic function construction or harness compilation required | 12 |
| Mutable descriptors or extensible shared generator intrinsics expected | 18 |
| Shared Array.prototype mutation required | 8 |
| Assignment through inherited frozen Object.prototype.toString required | 2 |
| Shared Boolean.prototype mutation required | 1 |
| Unsupported class expressions | 8 |
| Unsupported class static blocks | 2 |
| Unsupported regular expression literal | 1 |
| Unsupported template substitution | 1 |

The reduced diagnostic report SHA-256 is
`dd0ecfccbc0d90a01dbe60c0c9619739c5f11eec485c67197f21b4094652a720`.
The disposition file SHA-256 is
`a581d6d6bb509eafc8241366748ec813e07a8d523cc6db17162c57c893a46869`.
Direct native controls also checked the generator `super` receiver in a method
body and a formal default, and the frozen generator descriptors and links.
