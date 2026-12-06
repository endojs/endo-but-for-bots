# M3 delivery resuming a previously published await

The prediction uses U1 with consensus Math and the M3 delivery boundary
(IH-ACC-PROFILE-1 and IH-ACC-RECEIPT-1), at
`363939f05b389bd807431d33dd2ecdfa7307c20e`.
The arithmetic was frozen from the schedule, interpreter source, and compiler-only
disassembly before executing the workload or consulting measured receipts.

Register `setup.js`, `input.js`, and `probe.js` as strict Script entries in the same catalog.
Run setup at ordinal 1 and publish it with an empty outbox.
Setup stores an intrinsic pending Promise's resolver and starts an async arrow.
At setup PC 84 the arrow awaits that Promise, with the assignment receiver already on the
operand stack.
The unchanged intrinsic constructor selects native await registration.
The Promise is pending, so the reaction stays registered and no job runs during setup.
The global result remains 0.
Setup and its reservation and credit belong to ordinal 1.

At ordinal 2, `resume(7)` resolves the pending Promise.
The setup artifact owns the resumed body and the input artifact owns the call to the resolver.
The executable guest oracle for the continuation is a later delivery of `probe.js`, which stages
one buffer with byte 7 after a successful resume.
The probe's ordinary typed array construction and copy debit belong to the probe delivery.
It would report byte 0 if the assignment in the saved activation had never run.
The measured delivery itself returns normally and produces zero effects.

## Script debit

- The input dispatch PCs are 0, 2, 3, 6, 9, 10, 12, 14, and 15.
  Charge nine times 65,536.
- The first dispatch is `BEGIN_STRICT`.
  It adds three program invocation computrons and 17,688 raw for program environment setup.
- Resolving the global data binding `resume` takes the ordinary variable path with an empty
  dynamic environment chain.
  Loading the binding and framing the call add no residual beyond dispatch.
- At PC 12 the fresh intrinsic resolving function settles with integer 7.
  It skips thenable lookup, enqueues the single registered `AsyncAwait` reaction, and charges
  six 256-raw queue slots plus 32,488 raw for settlement.
  The queue residual is zero.
  The settlement check and the native return check see 707,072 raw.
- Two trailing dispatches finish the script.
  The drain's first check sees 838,144 raw (12 whole).

## Job debit

- Dequeue chooses the fulfillment side of `AsyncAwait`.
  The job handler frame is 393,752 raw.
  Reinstalling the saved activation charges the async resume residual of 65,536 raw and
  pushes the fulfillment value above the saved receiver.
- Setup PC 85 (`BRANCH_STATUS`) uses the successful forward edge.
  It skips PCs 87 and 88.
  Setup PCs 89, 92 and 93 write the existing writable own global property, pop the assigned
  value, and end the async arrow.
  The four dispatches cost 262,144 raw, with no property allocation or write residual.
- The boundary `END_ARROW` returns undefined without a caller meter check.
  Direct async result settlement has zero extra frame residual.
  The fresh result resolver settles with undefined and queues no further job.
  Its native settled check adds 32,488 raw.

The job subtotal is 753,920 raw, giving an absolute delivery debit of 1,592,064 raw
(24 whole and a fraction of 19,200).
At 24 whole the delivery succeeds with zero remaining.
At 23 whole the drain starts and the resumed instructions run.
The first failing check is the async result Promise settlement inside the resumed job.
The attempted total is 1,592,064 raw and 24 whole, with 838,144 raw last settled and zero remaining.
The adapter must restore the published frontier 1, including the fresh resolver guard, pending
reaction, and suspended activation.
Retry the same ordinal at 24 whole.
Repeat from a reopened copy of the published seed to check the same predictions.

## References

`artifacts.disasm` shows the strict compiler output.
`disasm.rs` uses the compiler and disassembler only.
Catalog relinking preserves instruction offsets and precedes delivery metering.
Weights are in `ironhorse-meter/src/lib.rs`.
From `ironhorse-vm/src/interp`, `dispatch.rs` and `dispatch/environment.rs` implement input
dispatch and global resolution.
`natives/promise.rs` implements the direct resolving call, queue slots, FIFO drain,
`AsyncAwait` reaction dispatch and result settlement.
`suspend.rs` restores the saved activation and dispatches the body on its original segment.
`dispatch/property_write.rs` and `frames.rs` handle the existing-property overwrite and bare
arrow completion.
`delivery.rs` accounts for the complete delivery and records the first failing settled check.
Run `python3 oracle.py` to reproduce `expected.json`.
