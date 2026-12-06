---
id: native-matcher-interruption
kind: registry
target: rust
depends: [native-delivery-accounting, native-delivery]
affects: [IH-ACC-RECEIPT-1, IH-DLV-WORK-1]
---

# Check the native delivery matcher interruption stride

Use the consensus native delivery profile and a strict entry whose matcher has
several complete checkpoints left at the chosen allowance.
The backtracking fixture in `ironhorse-vm/tests/native_delivery.rs` supplies
this window with an initial allowance of 50,000 whole units.
Use a separate interpreter for each refusal arm.
Repeat the arms after a successful, unrelated delivery on each interpreter.
The warm-up must leave a nonzero lifetime debit and no pending jobs or effects.

## Adjacent checkpoints

Pin the expected stride at 1,024 charged matcher dispatches and the charge per dispatch
at 65,536 raw units.
The check precedes execution of the instruction that completes the stride.
Adjacent checks within the same match therefore differ by 67,108,864 raw units
and 1,024 whole units.
Use these literal expectations in the witness so a change to the runtime
constants cannot change the oracle with it.

Locate one refusal within the match and require a representable attempted raw
debit and its floor in whole units.
Call the attempted raw debit at that checkpoint `A` and its floor `W`.
The preceding settled raw debit must be exactly `A - 67,108,864`.
The setup cost of reaching the match remains an observed common offset.
Use the fresh anchor for expectations in every subsequent arm.

| Allowance | First refusing checkpoint | Attempted raw | Prior settled raw |
| --- | --- | --- | --- |
| `W - 1` | Anchor | `A` | `A - 67,108,864` |
| `W` | Next | `A + 67,108,864` | `A` |
| `W + 1,024 - 1` | Next | `A + 67,108,864` | `A` |
| `W + 1,024` | Second after anchor | `A + 134,217,728` | `A + 67,108,864` |

For each arm check the attempted whole debit by flooring the expected raw debit.
The exact allowance accepts the named checkpoint and advances to the next one.
The one-short allowance refuses at the named checkpoint with its full debit.
Require the same raw and whole observations after warm-up.
Each arm exhausts fuel near the anchor.
It need not run the full match.

## Adverse controls and evidence boundary

The [earlier check](../../targets/native/evidence/m3/matcher-before.txt) still passed
when a disposable build doubled the interval to 2,048.
The neighboring budgets must distinguish equality refusal, a missed checkpoint,
and an error reporting only the prior debit.
The raw assertions preserve any fractional prelude debit.
The warm arm checks isolation from the lifetime meter.
When reviewing the witness, change one of those behaviors at a time in a local
test build and check that the bounded arms detect the change.

The accounting requirement fixes the first failing settled check.
The delivery requirement applies that check to work inside a native call.
This vector establishes a logical matcher dispatch and debit bound for the
observed checkpoints.
Physical work within one matcher dispatch, including capture copying and
backreference comparisons, remains a separate measurement.
Absolute prelude prices, operational cancellation latency, and work outside
the matcher remain open.
