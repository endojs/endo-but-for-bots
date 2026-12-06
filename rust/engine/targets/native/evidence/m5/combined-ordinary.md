# Ordinary shared-realm control for pending finally

The [runtime test](../../../../ironhorse-runtime/tests/native_aot_combined_ordinary.rs)
runs the exact [combined root Scripts](../../fixtures/native-aot-trial/combined-inputs.json)
in two fresh shared Machines, one for fulfillment and one for rejection.
The seed creates both children through the guest `Compartment` constructor.
The first child's `evaluate` uses the inherited production compiler through the
ordinary strict Eval bridge.
The test compiles each root input as a strict Script and drains the ordinary FIFO job queue
as part of each crank.
A trusted setup adapts the fixture's Uint8Array `emit` to a call-only host recorder.

The test matches every ordered record against
[combined-expected.json](../../fixtures/native-aot-trial/combined-expected.json)
through the final observation.
The result reaction produces no effect during the seed, prefix or first settlement turn.
It produces one effect after the finally pause resumes, after the surrounding job markers.
The final guest read observes the shared cell at 2, the isolated cell at 0, the child home at 7,
the parent home at 90, equal result aliases and the prefix at 41.

| Ordinary input | Ordered byte records | Raw meter | Dispatches |
| --- | --- | ---: | ---: |
| Seed | `[1, 1, 0, 7, 90, 1]` | 132,848,880 | 513 |
| Prefix | `[41]` | 5,151,944 | 58 |
| Fulfill | `[1] [11] [13] [2] [14]` | 7,014,096,720 | 106,850 |
| Reject | `[1] [12] [13] [2] [14]` | 34,118,968 | 343 |
| Finish fulfillment | `[3] [15] [4] [21]` | 26,262,736 | 261 |
| Finish rejection | `[3] [15] [4] [22]` | 26,033,360 | 258 |
| Observe | `[2, 0, 7, 90, 1, 1]` | 10,919,424 | 131 |

The meter observations include ordinary guest evaluation and the recorder adapter.
The AOT delivery has its own authority, emit and metering path.

The exact final home probe emits `[7, 0]` on the ordinary path.
Both children inherit compiler authority, and a follow-up guest evaluation confirms that the
second child reads its own home marker 8.
The AOT vector expects `[7, 1]` because its pregrant authorizes only the first child.
This ordinary control runs uninterrupted in process.
Checkpoint admission, cold restore and native fuel receipts require the corresponding
native delivery witnesses.

Run the control from `rust/engine`.

```sh
cargo test --offline --locked -p ironhorse-runtime --test native_aot_combined_ordinary -- --nocapture
```
