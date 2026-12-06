# F1 fulfillment meter worksheet

The two inputs are `mapped.child` and `trusted.fulfill` in
[`combined-inputs.json`](../native-aot-trial/combined-inputs.json), encoded as UTF-16LE.
Their SHA-256 digests are respectively
`6c42896075a28f26693701d2754bbcf99ba5ab2e06804ce1e372db495429a388` and
`2421ebbc7b298800e15df00b2c4280608c1b4cea2878e4f04bbfa2980e039bcc`.
`disasm.rs` compiles these exact code units as strict Script and disassembles them without
executing the guest.
Disassembling the offline producer's code and symbol sections yields the same listings.
The produced mapped and driver artifact SHA-256 digests are respectively
`b0615ca8d1cdde5412c33da81afaff36f1e1be28b6c57b0ebf346faeb12fdcfd` and
`2c066c132da3faec8e75393a015641d1f48406774a0ed78c34523385ec1b9c19`.
Relinking replaces symbol operands without moving byte offsets.

The grouped prefix delivery and seed delivery have separate fuel accounts.
F1 starts with the root fulfillment driver, enqueues its first callback, resolves the
pending gate, then enqueues its second callback.
The queue first runs the callback that emits byte 1.
The next job resumes the mapped child, increments the shared cell, emits byte 11 and
enqueues byte 14.
The driver callback for byte 2 and the nested callback for byte 14 remain queued while
the child runs the loop.

## Repeated path

The loop first runs `REFRESH_LOCAL` at PC 479, then tests at PC 481.
The taken backward branch at PC 518 targets `518 + 2 - 39 = 481`.
There are 26 dispatched instructions per successful iteration, including all six
instructions of `shared.read()` at PCs 103, 105, 107, 109, 111 and 112.
The integer comparison tests 4096 at PC 483.
After 4,096 successful iterations, four instructions test the false condition and
branch to PC 520.

For the successful loop path, checks follow phases 11, 17 and 26.
PC 502 checks after entering the same-segment read method frame and before dispatching
its first instruction.
PC 112 checks on `END` after restoring the calling frame.
PC 518 checks on the negative branch before returning to the condition.
Every dispatch costs 65,536 raw.
The integer addition, integer comparison, cell read, plain method call and existing
own-property overwrite add no recurring residual.
The first `witness` assignment creates that own property once.
The independent first oracle verifies that the delivery-relative 4,096-dispatch
periodic check cannot intervene between the preceding settled check and the target.

## Residual schedule

The major non-dispatch amounts in `oracle.py` use the U1 weights in
`ironhorse-meter/src/lib.rs` and the native-child schedule.
Each of the three no-argument `Promise.resolve()` calls takes the static intrinsic path.
It pays the static frame, the capability frame and 27 slots for the capability,
Promise and resolving pair.
Settling undefined pays the resolve frame with an empty reaction list.
The three `.then()` calls pay the then frame, another intrinsic capability with
27 slots, six reaction slots and six one-argument queue slots.
There are three anonymous arrow definitions with 49-byte bodies and a 72-raw aligned
chunk each.
The first user job and the native await job each pay the 393,752-raw reaction frame.
The saved activation resume adds 65,536 raw.
The pending gate adds its resolving-function frame and six queue slots.
The first handler's successful result settles a fresh capability with no reactions.

Each of the two effects before the loop uses a one-element array literal and one
`Uint8Array` from an ordinary intrinsic array source, then emits a one-byte copy.
The copy debit is `16,384 + 16 + 8`.
The array source and native host functions carry no child source-match debit.
There is no mapped evaluate request in F1.

In the first prediction, the compact array-item and property creation charges fit
inside the declared seven-whole allowance.
The refined subtotal includes two first compact array items at `48 + 16,384` raw
each and the first child `witness` own-property creation at `256 + 280` raw.
These follow `array_item_grow_metering` and `array_item_set` in
`ironhorse-vm/src/interp/property/indexed.rs` and `tick_property_create` in
`ironhorse-vm/src/interp/environment.rs`.
The refined subtotal keeps a two-whole upper allowance.
Neither prediction extrapolates an exact full-delivery receipt from the failure.

## Predictions

`expected.json` is the original prediction, frozen before the first native run.
Its bytecode target is PC 502 at a whole budget of 19,723.
The trial disagreed with its exact dispatch ordinal by two.
Keep that original discrepancy visible.

`holdout.json` targets a different check at a whole budget of 45,735.
The prefix dispatch count has a two-dispatch interval because of the first discrepancy.
The holdout independently selects PC 518 on iteration 1,751 using the frozen
instruction path, refined residual interval and 16.16 whole-fuel comparison.
It predicts an exact 589,824-raw gap from PC 112 to PC 518.

Run `python3 oracle.py` and `python3 holdout.py` from this directory to reproduce the
predictions without running the compiler or VM.

## Exact correction before the second run

A disposable dispatch trace of the first budget located the two-count discrepancy.
At fulfill PC 63 and child PC 384, `NEW_PROPERTY_AT` consumes the following two bytes
as part of its instruction.
The frozen generic disassembly displays those bytes at PC 64 and PC 385 as an apparent
`INTEGER 0`.
The interpreter's `exec_new_property_at` reads the flag at `pc + 2` and advances the PC
by three.
Those displayed rows therefore add neither a dispatch nor a raw debit.
The original Script, first callback, resumed child prelude and `inc` body contribute
40, 26, 51 and 10 dispatches respectively, for 127 before the first condition at PC 481.

An independent source review priced the previously unitemized charges at exactly
33,400 raw, giving a steady residual of 5,717,400 raw above dispatch.
The source review found no additional prefix charges for anonymous function names,
runtime `NEW_LOCAL`, empty declarative lookups, or property overwrites.
`NEW_LOCAL` at child PC 471 adds its dispatch during fulfillment.
Its allocation residual was charged when the async function was defined in the seed.

`corrected.py` reproduces `corrected.json`.
The first case in that file reconstructs a run already performed.
The second case freezes an exact prediction before the second budget runs.
It uses the first trial's PC diagnostic to correct the disassembly interpretation and
uses the source-priced residual to compute the raw amounts.
The exact holdout target is PC 518 at delivery dispatch 45,653, with 2,997,632,408 raw
attempted and 2,997,042,584 raw last settled, at a whole budget of 45,735.
The [two backend runs](../../evidence/m5/grouped-restart.md) matched the prediction
committed at `2da3e984d`.
