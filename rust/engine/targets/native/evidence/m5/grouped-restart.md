# Replay an unpublished prefix and recover the local SQLite commit

The [grouped trial](../../fixtures/native-aot-combined-restart/grouped.py) uses the nine
verified Scripts from the [async restart trial](combined-restart.md).
Only the seed has committed when the prefix succeeds and the settlement delivery begins.
The prefix sets a guest property and stages one output byte, 41.
Both settlement branches enter the resumed async function and increment its shared counter.

With one whole unit less than the successful receipt, both branches exhaust their fuel.
An independent SQLite reader opened the store while the writer waited after the refusal.
It found every table, the schema, the frontier and the pending output identical to the seed.
The reopened interpreter also found the seed's original guest state.
The host replayed the prefix with its original limits, capped at its original dispatch
count. A separate run with a cap one dispatch lower refused.
The replay matched the original completion, raw and gross work, dispatches and output.

| Settlement | Retry budget | Raw charge | Committed records in the two-input group |
| --- | ---: | ---: | --- |
| Fulfill | 106,831 | 7,001,301,560 | 41, 1, 11, 13, 2, 14 |
| Reject | 325 | 21,323,808 | 41, 1, 12, 13, 2, 14 |

Both exact retries had zero fuel left. One publication advanced the frontier from 1 to 3.
Each memory and SQLite history matched the uninterrupted grouped run, including the
remaining guest inputs. The SQLite comparison also verified the ordered output batches
and compared all non-metadata tables after the last reopen.
The per-delivery allocator and section summaries for the two grouped inputs describe
the shared publication at frontier 3.

## Fuel exhaustion during the resumed loop

The first [worksheet](../../fixtures/native-aot-interior-meter/README.md) predicted
dispatch 19,640 at a budget of 19,723. The observed dispatch was 19,638.
It counted two flag operands of computed property definitions as separate instructions.
A trace of the funded execution confirmed that the VM consumes each flag with its opcode.
The worksheet keeps the original prediction and the corrected reconstruction.

For a second budget of 45,735, revision `2da3e984d` froze an exact prediction before
the first run. The predicted check was the backward branch at child byte offset 518 on
iteration 1,751. Memory and SQLite both refused on dispatch 45,653, with 2,997,042,584
raw units at the preceding check and 2,997,632,408 attempted, exactly as predicted.
The 589,824 raw units between the two checks account for nine bytecode dispatches.
Both histories subsequently replayed the prefix and completed the exact-funded retry.
Run the checked worksheets and the full grouped comparison with
`python3 -B rust/engine/targets/native/fixtures/native-aot-combined-restart/run.py`.

## Exit immediately before or after SQLite COMMIT

The [crash runner](../../fixtures/native-aot-combined-restart/crash.py) uses SQLite's
existing publication hooks. A separate writer process exits directly from the hook.
Before COMMIT, after all SQL writes, the reopened database matched the original seed
across all tables. Replaying both inputs reproduced the complete group.
After COMMIT, before any reply, a fresh process found frontier 3 and both inputs' outputs
in a single new batch. It verified the pending return or throw and ran the finish input.
All four histories preserved the seed batch and matched the final guest state of their
uninterrupted controls. The test uses the local published tuple and consumer-driven reopen.

Run the crash comparison from the repository root.

```sh
python3 -B rust/engine/targets/native/fixtures/native-aot-combined-restart/crash.py
```

These observations cover the native standalone SQLite layout and the grouped fixture.
The integrated M4 layout, physical maintenance schedules and the independent full fuel
schedule remain open in the [M5 qualification plan](../../../spec/registries/native-code-restart-harness.md).
