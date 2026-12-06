# Native sort trial handoff

The [legacy diagnostic](../../evidence/m3/sort/README.md) reproduced the same raw
charges across all three lengths while decoded units grew by a factor of 4,096.
At `6c2427c79`, no program constructor selects S1.
There is no separate scratch ledger or delivery checkpoint for a merge comparison,
its operand decodes or the transfer of one slot.

Freeze the [differential witness interface](interface.md) separately from adapter
and VM implementation work.
The independent author sees only the interface.
Give the adapter author the submitted module without adjusting its expected results.
Keep any correction and the initial submission as distinct records.
The [S1 schedule](../../../../spec/registries/native-sort-s1.md) governs this trial.

| Source | Obligations |
| --- | --- |
| Endo delivery adapter and VM delivery runtime | Bind the catalog, ordinary calls and private replay to one schedule. |
| VM array operations and coercion | Preserve existing coercions and merge order, checking fuel before work. |
| VM sort fixture | Observe attempted checkpoints and actual work separately, including scratch lifetime. |
| Endo boundary suite and sort fixture | Exercise guest behavior, identity, publication, rollback, recovery and differential prices. |

Keep legacy results available at their measured revision.
The source fingerprint changes when charging points change.
A store created with the previous executable requires that executable or reconstruction
from consumer input.
No production migration is part of the trial.

The Sol 6.2 author `s1_oracle` received only the pinned interface in a separate
directory. The author reported no engine access and checked Rust syntax independently.
The [submission digest](submission.sha256) covers the unmodified [first draft](oracle.rs).
The expected price is a differential against the original schedule.
Absolute setup and guest conversion prices need independent evidence.
The shared development machine provided no enforced filesystem isolation.
