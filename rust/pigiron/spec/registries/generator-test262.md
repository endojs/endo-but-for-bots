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
Compare other language consumers through the full inventory on the same selector.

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
