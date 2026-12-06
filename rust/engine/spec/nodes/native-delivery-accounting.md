---
id: native-delivery-accounting
kind: behaviour
target: rust
prefix: IH-ACC
depends: [native-uint8array-harden]
---

# Account for a complete native delivery

## Contract

A trusted consumer admits a strict, preverified entry with a finite whole-computron budget
and separate finite limits on work, memory and staged output.
One delivery runs that entry and drains its runnable jobs.
The native experiment uses the U1 execution schedule with consensus Math and a distinct
delivery profile for the charges below.
The U1 dependency fixes the [native hardening behavior](native-uint8array-harden.md).
This names a test configuration only.
It reserves no production version or format number.

## Requirements

- **IH-ACC-PROFILE-1** — Before accepting an input or restoring a checkpoint, identify the
  execution and delivery schedules by name and definition digest, Math provider, strict
  environment, code and entry identities, allowed endowments, artifact and state formats.
  Bind the exact entry bytes, symbol and binding layout, authority and resume compatibility
  to those identities.
  Include any policy that changes guest outcomes, including rounding and logical quotas.
  Specify each quota's resource, unit, scope, maximum, check points and release rule.
  A successful earlier delivery cannot refill a quota owned by the group.
  Record the input budget and effective limits for replay.
  Permit a fresh budget on an explicit retry of a failed input.
  A warm cache, storage backend or private checkpoint cadence cannot select different prices.
  Refuse missing, corrupt or incompatible identities before running guest code or changing
  durable state.
  A shared weight digest cannot establish compatibility when charging points differ.
  The experiment takes trusted internal artifacts only.
  It admits neither runtime compilation nor arbitrary caller-supplied bytecode.
- **IH-ACC-RECEIPT-1** — Start each delivery at a logical zero.
  Sum its checked net raw 16.16 charges for logical entry setup, guest operations, native calls,
  synchronous reentry and all jobs, including any ending with a guest exception.
  Count each charge once under the selected schedule.
  Exclude prior deliveries, build and verification, physical loading, publication and private
  recovery work.
  Compare the accumulated raw debit divided by 65,536 and rounded down with the input budget.
  Equality fits.
  Never add rounded receipts or subtract independently rounded lifetime totals.
  A charge that includes a provisional reservation and its scheduled credit settles once.
  Only settled, nondecreasing logical work may trigger fuel exhaustion.
  Keep bounded work checks inside long operations and before expensive reservations.
  Every indefinitely repeatable guest path must accumulate positive settled work.
  Bound or charge cost estimation itself, including any guest-scalable validation.
  Pin the interruption points and the maximum unchecked work in the profile.
  Report the first failing settled check and include its full debit even if it overshoots.
  Always check before accepting a quiescent result, including a short straight-line tail
  and a guest throw.
  A host timer or a callback based on a rounded lifetime total cannot set this verdict.
  On excess report fuel exhaustion, attempted raw and whole work, and zero remaining budget.
  On success report the same work fields and the budget less the whole debit.
  On a logical quota failure report the resource, its limit and the settled receipt.
  Distinguish physical host faults from logical quota failures.
  For simultaneous logical failures at the same check, report fuel first and otherwise
  apply the profile's fixed quota order.
  For this trial the raw counter is an unsigned 64-bit integer.
  Accept whole fuel budgets from zero through `2^48 - 1`, the range after dropping the
  16 fractional bits.
  Reject unrepresentable limits before admission.
  An arithmetic overflow during guest charging fails as fuel exhaustion with an explicit
  overflow indication, never as a wrapped or saturated successful receipt.
  In that case report the last representable settled total separately, leave the
  unrepresentable total absent and report zero remaining fuel.
- **IH-ACC-COPY-1** — In addition to the base schedule's invocation and validation work,
  precharge a valid outbound view of length `n` for one logical byte copy and one logical
  payload allocation.
  The incremental raw debit is `16384 * n + 16 + 8 * ceil(n / 8)`.
  Retain U1's ordinary host-call dispatch and guest exception costs.
  Include the fixed arity, brand and bounds checks in dispatch with no additional debit.
  Use checked integer operations.
  Count only the current view, including a zero-length record.
  Check the accumulated fuel and applicable record and byte limits before copying or appending.
  An invalid argument incurs no payload debit.
  A failed reservation cannot leave a partial record.
  Host serialization, deduplication and retransmission incur no further guest charge.

## Vectors

- Start the lifetime index at 65,535, charge the script 32,768 and its job 32,768 raw units.
  The receipt is 65,536 raw and one whole computron.
  A budget of one succeeds and zero fails.
  Charge 65,535 raw from the same start in another run and observe zero whole computrons.
  Repeat with the last charge immediately before a guest throw and before an empty drain.
- Give a zero-credit input 65,535 raw units of settled work.
  Reserve another 32,768 and reverse that entire reservation within one pricing operation.
  The temporary value must not cause a fuel refusal.
  Repeat with one raw unit left charged and require refusal at the settled check.
  Use actual throw and async credit paths as controls in the supported VM profile.
- Isolate the extra copy debit at lengths 0, 1, 8 and 9.
  Expect 16, 16,408, 131,096 and 147,488 raw units, respectively.
  Compare the same nine bytes at offset zero and inside a much larger backing buffer.
  Check a zero-byte record at the record-count cap and a one-byte overrun of the byte cap.
  Exceed the fuel and byte limits together and require fuel exhaustion before allocation.
  Admit the maximum whole budget and reject the next integer before execution.
  Simulate a sum beyond the representable raw counter without allocating a huge buffer.
- Change one identity at a time, including a schedule with identical weights and different
  charging points, a mismatched binding layout and an unavailable entry.
  Require refusal with no guest step or durable change.
  The [delivery vectors](../registries/native-delivery-vectors.md) exercise the full path.

## Decisions

- [Native delivery meter](../decisions/native-delivery-meter.md)

## Open questions

The [review ledger](../registries/native-delivery-review.md) tracks schedule evidence,
independent receipt derivation and admission work that remains before release.
