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
The delivery API exposes the completion kind without the thrown value, so this comparison
records the abrupt completion without assigning an error identity or cause.
The [per-case results](observed.tsv) give all names and both raw receipts.
