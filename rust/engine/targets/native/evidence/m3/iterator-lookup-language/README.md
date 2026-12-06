# Native TypedArray object-argument Test262 comparison

The ignored VM test reads all 59 cases under
`test/built-ins/TypedArrayConstructors/{ctors,ctors-bigint}/object-arg`
from Test262 commit `be13516fb6441b950ba8a3df97eb34062c186972`.
It reads the roster, subject files, and harness files from Git objects at that revision.
The working tree of the local Test262 repository can be at any revision.

From `rust/engine`, using Rust 1.91.1 and a local Test262 repository with the pinned objects:

```sh
IRONHORSE_TEST262_CORPUS=/path/to/test262 \
  cargo +1.91.1 test --offline --locked -p ironhorse-vm --features consensus,native-view-harden \
  --test typed_array_object_test262 -- --ignored --nocapture
```

Each schedule runs the unmodified subject as a strict script in a fresh interpreter.
Before the measured delivery, the interpreter installs the Test262 host and runs the
pinned `sta.js`, `assert.js`, and case includes in their declared order, then runs
native `lockdown()`.
The subject uses the native D1 or D2 delivery entry point with the same fuel limit.
The test requires both schedules to agree on completion, outputs, and dispatch count.
It also checks that D2's raw work is at least D1's.
Each case must reach guest completion. A previously passing case must continue to pass.
A known guest throw may improve to a pass on both schedules.

Both schedules returned normally in 46 cases, including 21 numeric and 25 BigInt cases.
Both reported a guest throw in the other 13 cases.
The run had zero compile, setup, relink, admission, or host-halting limitations and zero
differences in completion, outputs, or dispatch count.
D2 increased the receipt in 32 cases.
A guest throw here is an abrupt completion of the positive Test262 script under native
lockdown.
The unmodified-subject run reports the completion kind and receipt.
The [per-case results](observed.tsv) give all names and both raw receipts.

## Why the 13 subjects throw

A separate diagnostic run marks the operation reached in each failing script, records
the caught error and rethrows it. Both schedules reproduced the original completion.
The diagnostic also reads the relevant descriptor or the host method's type.

| Subjects | First failing operation on D1 and D2 | What the test reached |
| ---: | --- | --- |
| 10 | Assigning `sample.valueOf` raises TypeError. The inherited method on `Object.prototype` is read-only. | The setup fails before the subject tests coercion. In separate controls that first define writable own methods on the sample, all ten scripts finish and their original conversion assertions pass. |
| 1 | Assigning `ArrayIteratorPrototype.next` raises TypeError. Its descriptor is read-only after lockdown. | The subject stops before constructing its TypedArray. |
| 2 | Calling `$262.createRealm()` raises TypeError. The host member is `undefined`. | Neither subject reaches its cross-realm prototype assertion. |

The [VM test host](../../../../../ironhorse-vm/src/interp/boot.rs) provides
`detachArrayBuffer`. The two cross-realm assertions still need a host with real realms.
These controls leave the unmodified-subject count at 46 of 59.
The command above runs both the original subjects and the diagnostic controls.

## Full TypedArray constructor subtree with the XS oracle

At `bbc04928f` the native release runner checked all 738 files under
`built-ins/TypedArrayConstructors` with SES disabled and the pinned XS oracle.
It classified 710 as covered and 28 as unsupported.
The latter comprised 26 `shared-positive-test-failure` and two `shared-test262-failure`
records. All 738 complete case records matched the
[previous whole-tree run](../../README.md#native-whole-tree-test262-ratchet).
All 81 batches finished. The [case report and provenance](constructors-report.json.gz)
give the individual categories, reasons and source pins.
The strict, locked D1/D2 counts above come from a separate native delivery run.

```sh
rust/engine/ironhorse-262/scripts/full-run.sh --no-fetch --test262-dir /path/to/test262 \
  --subtree built-ins/TypedArrayConstructors --jobs 4 --oracle on --output /tmp/typed-constructors
```
