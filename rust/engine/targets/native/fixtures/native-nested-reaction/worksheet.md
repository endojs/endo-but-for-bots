# M3 strict delivery with a reaction that enqueues another reaction

This vector uses [U1 accounting with consensus Math](../../../../spec/nodes/native-delivery-accounting.md) and the M3
delivery boundary (IH-ACC-PROFILE-1, IH-ACC-RECEIPT-1).
The arithmetic uses compiler-only disassembly and debit constants from
`363939f05b389bd807431d33dd2ecdfa7307c20e`.
The inputs, disassembly, calculator, and predictions were hashed before comparing
with VM receipts.

Use one M3 catalog with both setup sources, the measured input and the separately funded
probe. `Program::compile` selects strict Script goal for each entry.
For each arm create a fresh store, deliver its setup at ordinal 1, and publish.
The setup gives the own global data property `p` an already fulfilled intrinsic Promise.
Deliver the same input artifact at ordinal 2 in both arms with other limits nonbinding.
Only ordinal 2 counts toward the prices below.

The script attaches an outer handler to `p`, putting its reaction on the queue, then throws 7.
The outer handler attaches an inner handler to the same fulfilled Promise while the queue is
draining.
The second reaction is therefore queued inside the first job.
Each handler returns integer 1.
The delivery completes with Throw and no effects after both jobs drain.

## Script debit

- Dispatch 14 instructions at PCs 0, 2, 5, 8, 9, 12, 13, 16, 68, 69, 70, 72, 73, and 75.
  CODE skips the 50-byte outer function body.
  RETURN at 76 is unreachable.
- BEGIN_STRICT adds PROGRAM_INVOCATION_COMPUTRONS (three whole code units) and
  PROGRAM_ENV_SETUP_METERING (17,688 raw).
  Each dispatch tick costs 65,536 raw.
- FUNCTION adds 67,816 raw and CODE adds 72 raw (16 plus 50 bytes rounded up to 56).
  The outer function has no locals of its own.
  The local scan skips the embedded inner body, which is charged when its own CODE runs.
  FUNCTION_ENVIRONMENT has zero separate weight.
- EVAL_REFERENCE has no dynamic environment chain.
  The reads of `p` and `then` use ordinary global and inherited data properties.
- RUN_1 at PC 70 uses the intrinsic then and capability frames at 278,536 and 261,888 raw.
  The constructor lookup uses intrinsic data and the built-in species accessor returns its
  receiver with zero residual on this lookup.
  Charge 256 raw per slot for 8 capability callback and home slots, 6 Promise slots,
  13 resolving-pair slots, 6 reaction slots, and 6 one-argument job slots (9,984 raw total).
  Because `p` is fulfilled, the reaction goes directly to the FIFO.
- Throwing integer 7 credits the speculative dispatch tick of 65,536 raw and adds
  32,768 raw for the uncaught escape.

The script subtotal at the drain entrance is 1,717,328 raw (26 whole, fraction 13,392).

## First reaction

- The reaction job frame with a present handler adds 393,752 raw.
  The outer callback's BEGIN_STRICT omits program overhead.
- Dispatch 15 instructions at PCs 18, 20, 23, 26, 27, 30, 31, 34, 59, 60, 61, 63, 64, 66,
  and 67.
  CODE skips the 23-byte inner body.
- Defining the inner function adds 67,816 raw for FUNCTION, 40 raw for the aligned code
  chunk, and 280 raw for the one NEW_LOCAL.
- The global `p` lookup still has an empty dynamic environment chain, since the
  noncapturing outer function has a closure environment with a null prototype.
  RUN_1 at PC 61 repeats the intrinsic then path, with the same frame and allocation
  costs as the script's call, and queues the inner reaction.
- The outer callback returns integer 1.
  Intrinsic settlement with a fresh resolving guard adds PROMISE_RESOLVE_FN_METERING
  (32,488 raw) and runs the settlement fuel check.
  The derived Promise has no registered reactions.

The first-job subtotal is 2,027,824 raw.
The drain checks again before removing the inner job from the FIFO, recording the same
cumulative 3,745,152 raw (57 whole, fraction 9,600).

## Second reaction

- The second job also adds 393,752 raw for its reaction frame.
  Its callback's BEGIN_STRICT omits program overhead.
- The false path dispatches PCs 36, 38, 40, 43, 45, 47, 48, 50, 55, 57, and 58.
  The true path also dispatches INTEGER at 52 and POP at 54.
  These two extra ticks account for the full difference of 131,072 raw.
  The one local's cost has already been paid at inner-function definition.
- The callback returns integer 1.
  Intrinsic settlement adds 32,488 raw and runs the settlement fuel check.
  The branch is forward-only and the callback returns directly to the job, so it reaches no
  intermediate fuel check.
  Both derived Promises settle without rejection, thenable lookup, or further jobs.

| Fulfillment | Job 2 raw | Total raw | Whole (exact budget) | Fraction | One-short budget |
| --- | ---: | ---: | ---: | ---: | ---: |
| false | 1,147,136 | 4,892,288 | 74 | 42,624 | 73 |
| true | 1,278,208 | 5,023,360 | 76 | 42,624 | 75 |

At the exact budget, expect a receipt with the row's total and zero remaining whole fuel.
At one short, expect the first failure at the second job's settlement check.
The last settled value is 3,745,152 raw, recorded immediately before dequeuing job 2.
The attempted raw and whole values are the row's delivery totals.
One short leaves ordinal 1 published.
Retry the same ordinal with the exact budget and reopen the published ordinal 1 seed to
exercise the same predictions across the snapshot boundary.

## Reproducing the arithmetic

`input.disasm` shows byte offsets and opcodes.
`disasm.rs` calls only the strict Script compiler and disassembler.
Relinking happens before delivery metering and leaves the instruction shape intact.
Run `python3 oracle.py` to reproduce `expected.json` and
`shasum -a 256 -c SHA256SUMS` to verify the recorded inputs and predictions.

The debit constants and alignment formula are in `ironhorse-meter/src/lib.rs`.
Function body allocation and local scanning are implemented by `exec_code` in
`ironhorse-vm/src/interp/dispatch.rs` and `count_new_locals` in
`ironhorse-vm/src/interp.rs`.
The Promise path is in `ironhorse-vm/src/interp/natives/promise.rs`, including
`promise_then_with`, `drain_promise_jobs`, and `finish_promise_settlement`.
`ironhorse-vm/src/interp/delivery.rs` supplies the post-Throw job drain and the
whole-fuel comparison at each settled checkpoint.
