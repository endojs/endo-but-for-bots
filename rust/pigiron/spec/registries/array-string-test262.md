---
id: array-string-test262
kind: registry
target: rust
depends: [array-prototype-to-string, test262]
affects: [ARRSTR-QUAL-1]
---

# Native Test262 results for Array and Uint8Array string conversion

The `array-string-development` shard selects 47 strict Script variants from upstream
revision `380d42b73e4b386bdd4364655ca130b03c3ba735`.
There are 11 Array toString originals, four TypedArray toString originals including the
standalone alias test, and 32 TypedArray join originals.
The [case ledger](array-string-test262.tsv) pairs the source hash, variant, features
and includes with each actual native adapter reply.

| Profile and harness | Passed | Failed in body | Harness error | Unimplemented |
| --- | ---: | ---: | ---: | ---: |
| 55 original | 0 | 0 | 47 | 0 |
| 56 original | 0 | 0 | 47 | 0 |
| 55 own-method diagnostic | 2 | 6 | 38 | 1 |
| 56 own-method diagnostic | 6 | 2 | 38 | 1 |

All 47 original-harness cases stop in `sta.js`.
It assigns to `Test262Error.prototype.toString` over the frozen inherited method.
The diagnostic changes how the harness defines this property and preserves each original
test body.
Four Sputnik Array cases advance from failure to completion in profile 56.
The two remaining body failures first assign an indexed property to the frozen Array
prototype or delete the frozen Object prototype method, respectively.
Diagnostic harness errors occur in `testTypedArray.js` (28), `propertyHelper.js` (7)
and `resizableArrayBufferUtils.js` (3), each with a runtime ReferenceError.
One resize-dependent case remains unimplemented.

The full native run attempted 38,163 strict variants.
It recorded 3,130 passes, 23 failures, 1,107 unimplemented cases and 33,903
harness errors.
The 23 failures report SyntaxError where the original expected a different outcome.
All 103,719 inventory records match the full original-harness profile 55 run,
including exclusions and adapter replies.
The release exclusion ledger still requires review.

The [native guest tests](../../tests/array_prototype_to_string.rs) separately exercise
shared callable identity, a custom join and the intrinsic fallback under lockdown,
live separator effects and bounded byte reads.
The [checkpoint tests](../../tests/array_string_checkpoint.rs) compare the same methods
and the resulting syscall batches after a cold reopen and a typed transfer.

```sh
node rust/pigiron/conformance/test262.mjs --corpus "$TEST262" --target native \
  --engine "$PIGIRON_NATIVE" --script-profile 56 --shard array-string-development
```
