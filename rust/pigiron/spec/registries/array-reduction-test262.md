---
id: array-reduction-test262
kind: registry
target: rust
depends: [script-array-reduction]
---

# Native Array reduction Test262 evidence

The `array-reduction-development` shard selects 257 strict Script cases for each method from
Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735`.
The verified corpus tree SHA-256 is
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.
The common selector SHA-256 is `3f1792039a771556fa4d604e8185c0ff7de3eed73cf98720d7029da3edd5f097`.

| Profile and run | Pass | Test failure | Harness error |
| --- | ---: | ---: | ---: |
| 52, original | 0 | 0 | 514 |
| 53, original | 0 | 0 | 514 |
| 52, separate own-method diagnostic | 42 | 458 | 14 |
| 53, separate own-method diagnostic | 410 | 90 | 14 |

The full native profile 53 run with the original harness attempted 38,163 variants.
It reported 2,993 passes, 33,468 harness errors, 1,687 unimplemented variants and
15 failures.
All 103,719 inventory rows, including the exclusions, matched the retained profile
52 results individually.

In the original runs, `assert.js` completes and `sta.js` throws TypeError assigning
`Test262Error.prototype.toString` over an inherited nonwritable property.
This precedes every Test262 body and prescribed include in the shard.
The own-method diagnostic defines the same own descriptor explicitly in `sta.js`.
The pinned test bodies, other includes and strict Script goal are used as supplied.
The 368 additional diagnostic completions are separate from the original results.

## Profile 53 diagnostic failures

Source review of the 90 failed bodies, paired with strict Script probes for each
operation family, identified the following first blocking operations.
The witness paths below are relative to `test/built-ins/Array/prototype/`.

| Blocking operation | reduce | reduceRight | Witness |
| --- | ---: | ---: | --- |
| Write or define on frozen Array.prototype | 27 | 27 | `reduce/15.4.4.21-2-4.js` assigns the existing zero length. `reduce/15.4.4.21-8-b-iii-1-14.js` attempts to add an indexed accessor. |
| Write or define on frozen Object.prototype | 9 | 9 | `reduce/15.4.4.21-2-12.js` attempts to define an inherited length getter. |
| Extend frozen Math, Boolean.prototype, or Number.prototype | 3 | 3 | `reduce/15.4.4.21-1-10.js`, `-1-3.js`, and `-1-5.js` extend those three respective objects. |
| Assign over inherited nonwritable Object.prototype.toString | 1 | 0 | `reduce/15.4.4.21-3-23.js` constructs a guest object and then assigns its `toString`. |
| Extend frozen String.prototype | 0 | 1 | `reduceRight/15.4.4.22-2-18.js` assigns index 3 before calling the method on a boxed string. |
| Reference an unavailable global | 5 | 5 | Each directory has two Date, two JSON, and one Function witness. The Function reference occurs in the callback of `-1-9.js`. |

All 80 lockdown failures report TypeError in the strict Script goal.
All 10 unavailable-global failures report ReferenceError.
The separate callable-receiver probe used the original function object as receiver and
checked its identity in each callback, avoiding the unavailable `Function` global.
The inherited length-coercion probe defined an own throwing `toString` explicitly.
Reduction correctly used the inherited `valueOf` once and visited only the captured range.
These controls completed on profile 53.
The classification identified no reducer algorithm failure among the 90 rows.

The 14 remaining diagnostic harness errors also split evenly between methods.
Six `length.js`, `name.js`, and `prop-desc.js` cases stop during
`propertyHelper.js` when it references the missing `Function` global.
Two `callbackfn-resize-arraybuffer.js` cases stop during `testTypedArray.js` at
`Float64Array`.
Six resizable-buffer cases stop during `resizableArrayBufferUtils.js` at `Int8Array`.
The property descriptor contract and supported fixed-width Uint8Array behavior have
separate [native guest vectors](../../tests/array_reduction53.rs).
Resizable buffers remain outside the admitted receiver surface.
These outcomes leave the release conformance gate open.

## Reproduction

Set `corpus` to the directory containing the pinned Test262 `harness/` and `test/` trees.
Run from the repository root.
The reports are expected to contain harness errors and the runner returns a nonzero status.

```sh
cargo build --locked -p pigiron --features conformance-cli --bin pigiron-test262
runner=rust/pigiron/conformance/test262.mjs
engine="${CARGO_TARGET_DIR:-target}/debug/pigiron-test262"
for profile in 52 53; do
  node "$runner" --corpus "$corpus" --engine "$engine" --script-profile "$profile" \
    --shard array-reduction-development --report "/tmp/pigiron-reduction-$profile-official.json"
  node "$runner" --corpus "$corpus" --engine "$engine" --script-profile "$profile" \
    --shard array-reduction-development --diagnose-own-method \
    --report "/tmp/pigiron-reduction-$profile-diag.json"
done
```
