---
id: native-integration-protocol
kind: registry
target: rust
depends: [vat-wake, persistent-map, heap, store, sqlite, turn, meter, aot]
affects: [SPEC-AUTHOR-1, SPEC-TRACE-1, TRACE-1, TRACE-2, TRACE-3, WAKE-HIT-1, WAKE-ACCOUNTING-1]
---

# Accepting integrated engine behavior

The unit workflow still governs generated libraries.
This protocol also applies to the Rust workspace that consumes them.
It supplements the [Rust target](../../targets/rust/README.md) without changing what an
existing library lock certifies.
Retain existing code wherever independent checks establish the behavior.

## Inventory and change impact

1. Assign each engine source path to one or more behavior nodes before integration.
   Include generated libraries, embedding code, CLI entry points and browser adapters.
   Reject missing files, unknown owners, links and unowned additions.
   An ownership entry identifies who must review a change and proves no behavior.
   Tests and verification tooling are evidence inputs with separate inventories.
2. Report every requirement, its owner, the state of any generated unit, relevant
   implementation locations, named checks and outstanding obligations.
   Preserve requirement citations in the outer crate and label unreviewed matches.
   Explicitly map an integrated claim to its paths, executable witnesses, profile,
   backend, features and limited scope. Show these in change impact alongside the
   generated unit's citations. Include transitive dependants for review.
3. Track unverified generated dependencies explicitly, including indirect ones.
   Reject new debt against the reviewed inventory. A provisional run may exercise
   existing debt. No affected qualification may pass with a missing or stale prerequisite.

## Independent inputs and review

Freeze the contract and vectors before implementation or independent checks.
Issue two separate, empty working directories containing only the same approved
specification inputs. Keep existing code, test bodies, history, implementation reports
and each role's output out of the other role's view.
The coordinator must use separate environments with no ambient checkout access to
claim blindness. A copy of inputs on a shared filesystem cannot establish blindness.
Record the input digest, distinct role identities and the hashes of their first submissions
before revealing either result. Label imported tests as historical.
An agent who sees excluded material must hand off the blind role to a fresh agent.

For acceptance, bind the implementation, independent checks, semantic mutations,
their observed failures, adversarial findings and an independent adjudicator's ruling
to the same revision. Require a fresh review with no remaining material gaps.
Keep new adverse cases separate from original blind checks.
An empty mutation set, a compile error, a timeout and an unreviewed survivor cannot
demonstrate that a check detects incorrect behavior.
Run an experiment provisionally if the contract needs refinement.
Record the counterexample, review the changed contract and rerun affected checks.

## Evidence and acceptance

Build the declared Cargo configuration against the locked dependency graph.
Identify the actual target and binary, run each requested test by exact name, and
require its own passing verdict. Explicitly select a historical ignored witness
when needed. No filtered or ignored result counts as a pass.
Bind observations to the graph inputs, ownership, recipe, verification tools,
compiler, features, dependency locks, implementation, checks and resulting binaries.
Changed inputs invalidate the observation. Retain logs and exact commands.

Distinguish specified, mapped, observed, independently checked, adversarially reviewed,
locked and integration-qualified evidence. Show missing evidence at each stage.
An observation can reproduce a partial result. Only a separate acceptance check may
promote a complete claim. Reject any missing proof, unresolved relevant blocker or
stale evidence. Never infer whole-engine acceptance from a single configured slice.

## First vertical slice

Use the [profile 47 native SQLite fixture](../../tests/support/README.md#cold-bound-map-lookup-in-native-profile-47).
Trace the guest program through compilation, installation, delivery, fuel, Map access,
store reads, process restart and durable publication at 1,024 and 1,000,000 entries.
Distinguish logical access counters from the separate SQLite pager probe.
Existing witnesses start as historical evidence. A profile 47 hit cannot certify
every miss, release tuple, backend or wake budget.

## Controls

Remove a witness, add an unowned adapter, change the store, a dependency, feature
or behavior requirement, reuse a role identity and omit an adverse verdict.
Each must invalidate the relevant evidence or prevent acceptance.
Demonstrate that the same requirement change identifies both the execution path
and the checks that need to be rerun.
