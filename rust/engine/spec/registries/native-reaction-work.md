---
id: native-reaction-work
kind: registry
target: rust
depends: [native-delivery-accounting, native-delivery]
affects: [IH-ACC-RECEIPT-1, IH-DLV-QUIESCENCE-1, IH-DLV-ROLLBACK-1, IH-DLV-WORK-1]
---

# Price one Promise reaction after a script throws

The [Q1 delivery](native-delivery-vectors.md) drains runnable jobs after a
top-level throw under the same delivery budget.
Isolate one reaction to check the raw fuel charged for that drain in M3.
Settle a Promise with either Boolean value in a previously published delivery.
Run the identical measured script on both seeds.
It attaches a reaction, throws a sentinel and leaves the conditional branch in
the reaction as the only difference in executed guest code.

Before running either arm, freeze the strict source, entry bytecode, predicted
raw debit for each phase, complete delivery totals and their difference.
Derive these from the artifact and the selected native schedule.
Record any dependence on retained Rust charging sites.
Keep the original predictions and any mismatches in the evidence.
If absolute totals disagree, compare phase and opcode observations against the
worksheet and report which terms remain unexplained.

Compare the ordinary resident MemoryStore and SQLite entry points for both
published seeds, including reopen and private reconstruction of the prefix.
Check exact and one-short budgets at the actual quiescent boundary.
Report the basis for each threshold, the accepted or refused input position,
and the ordered staged outputs through retry.
A threshold measured in a funded run supports rollback and replay checks.
Use only the predeclared worksheet for the independent price comparison.

The [price worksheet](../../targets/native/fixtures/native-reaction-work/worksheet.md)
predicts 1,717,576 raw units through the script throw.
It assigns the subsequent reaction 1,147,136 or 1,278,208 raw units depending
on the Boolean branch, a difference of two bytecode dispatches.
