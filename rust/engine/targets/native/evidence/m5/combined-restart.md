# Native restart at both awaits in an async finally

The [native runner](../../fixtures/native-aot-combined-restart/run.py) uses all nine strict
Scripts in the [frozen packet](../../fixtures/native-aot-trial/combined-inputs.json).
Two Scripts run in the guest-created child and seven drive deliveries from the root.
Profile 5 admits the two await sites of the same async function.
At the first, the saved frame has a catch handler.
At the second, inside finally, it carries a pending return of 21 or a pending throw of 22.
Both have six local slots and resume with no saved operands.

The control keeps one live interpreter across all six SQLite publications.
The memory trial reconstructs the interpreter after every publication.
The cold trial starts a fresh process for each input and reopens once more after the
last input. It also checks the identities of retained closures, their shared and
independent capture cells, the defining child and the original result Promise.

| First settlement | Settlement records, in order | Settlement raw fuel | Whole fuel | Records when finally resumes |
| --- | --- | ---: | ---: | --- |
| Fulfill | 1, 11, 13, 2, 14 | 7,001,301,560 | 106,831 | 3, 15, 4, 21 |
| Reject | 1, 12, 13, 2, 14 | 21,323,808 | 325 | 3, 15, 4, 22 |

The initial output and every later delivery are checked against the frozen transcript.
The runner compares raw and whole fuel, dispatches, remaining budget, allocator counts
and small-section hashes across the three histories.
It compares seven guest and allocator tables between independently created SQLite stores.
A separate retry exhausts a budget one unit short after the prefix has committed.
Reopening the prefix and replaying the settlement with the exact budget leaves zero fuel.
These costs are cross-run comparisons. The [grouped trial](grouped-restart.md) exercises
retry from an unpublished prefix and process exit on both sides of the SQLite commit.

The [ordinary control](combined-ordinary.md) exercises the inherited compiler and compares
guest behavior. The ordinary snapshot path refuses the live guest Compartment in the seed
on both backends. Restoring these guest-created children uses the experimental native
profile and its checked artifact catalog.
The [remaining qualification cases](../../../spec/registries/native-code-restart-vectors.md)
include selective cold body access and the integrated recovery matrix.

Run the native comparison from the repository root.

```sh
python3 -B rust/engine/targets/native/fixtures/native-aot-combined-restart/run.py
```
