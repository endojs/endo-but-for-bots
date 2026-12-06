# Choosing a foundation for a persistent JavaScript engine

> These measurements used IronHorse `017ebfbe42`.
> The [implementation roadmap](ROADMAP.md) checks the newer `llm` source at `372e6adc08`
> and requires a fresh baseline before applying the comparison to that revision.

**I would now put the next engineering effort into IronHorse.**
Keep PigIron as the reference for selective storage, grouped rollback and hardening byte views.
Keep both engines paused until deciding where to invest.
This recommendation follows the native experiments on December 6, 2026.
It changes the [earlier assessment](../pigiron/ENGINE-DECISION.md).

The key uncertainty was whether selective persistence would force us to replace IronHorse's
interpreter and collector.
An isolated prototype retained both, handled a million-entry Map, published individual
edits, traced nonresident references at explicit GC and recovered them after restart.
PigIron still has important advantages on ordinary durable operations.
The cost of executing ordinary JavaScript, the work to run existing applications, and
the coupled changes needed for reclamation and metering now look like the larger investment.

## What changed the decision

### A selective Map fits the existing IronHorse interpreter

In the [Map trial](ironhorse-map.md), a fresh process opened SQLite, looked up one of a
million object keys, read the selected value's marker, checkpointed and closed.
The median across five samples per arm fell from **439 ms to 8.04 ms**.
A clean replay gave 432 ms and 8.35 ms.
A replacement or insertion published one indexed entry and its header, with the effect
checked after reopening.
A failed checkpoint left the previous value intact.
The 175 paired cases agreed on the guest result and meter delta.

This is a restricted prototype with separate conversion and higher storage cost.
A point hit decoded a slot page containing 64 keys and 64 values.
That still fails the [zero unrelated bodies requirement](../pigiron/spec/nodes/vat-wake.md).
Attachment still allocated metadata proportional to the arena.
Full ordered iteration took about twice as long as stock even with 64-row batches.
Exact collection visited the million entries and faulted about 80 MB of slots.
The prototype supports a credible direction for engineering.
It provides no release qualification.

### PigIron can reuse space, but optional sweeping changes guest outcomes

In the [reclamation trial](pigiron-reclamation.md), the fixture identified and removed
306 known-dead rows per round.
After eight rounds SQLite held at 107 pages with sweeping and grew to 638 without it.
The live alias, suspended await, weak chain and consumer-invoked finalizer survived.
Process exits before and after publication recovered the expected state.

**The same 2,153,684-credit GC failed without sweeping and succeeded with sweeping.**
With enough budget both histories produced the same guest outputs.
A second GC still had different charges.
The oracle knew which specific allocations could be deleted and examined full inventories.
A general collector still needs to discover those allocations, preserve every required
edge, bound work and ensure that physical maintenance never changes guest fuel.
The existing [accounting decision](../pigiron/spec/decisions/reclamation-gc-accounting.md)
anticipates a successor profile for that work.

### Publication semantics still favor PigIron

The [grouped rollback check](rollback.md) started at 7.
Delivery A staged 41, and B incremented it before a long loop exhausted its allowance.
PigIron could retry B alone and recover 42 and the ordered batch `[41, 42]`.
IronHorse's existing Endo adapter read 7 after the abort.
Resubmitting A and B restored 42.
The consumer can replay a private prefix as a first experiment.
Production needs a bound on retry work and an atomic record of state, consumed input and
ordered outputs.
The check covered PigIron's outbox and scalar IronHorse state.

### Execution and storage pull in opposite directions

The [paired performance trial](sqlite-performance.md) used the two unmodified engines,
native release builds, strict scripts and the same SQLite 3.45.0 with WAL and full sync.
These are median milliseconds from fresh open through publication and close.
Setup and external message delivery are outside the window.

| Workload | PigIron | Stock IronHorse | Pairs |
| --- | ---: | ---: | ---: |
| Increment a persisted counter once | 3.03 | 4.98 | 40 |
| Increment 24 times with 24 commits | 31.31 | 13.60 | 40 |
| Look up one of 131,072 object keys | 5.26 | 55.86 | 24 |
| Replace one of 131,072 values | 6.14 | 77.87 | 24 |
| Replace 24 times in a 32,768-key Map, 24 commits | 39.63 | 241.50 | 30 |
| Same updates, three commits | 13.32 | 42.00 | 30 |
| Harden an existing 1 MiB byte view | 5.84 | 662.45 | 30 |
| Copy 100 MiB into a new view | 1,061.53 | 396.69 | 16 |

The 100 MiB native hardening test passed on PigIron.
IronHorse exhausted its heap on both the plain view and a view with an extra property.
Enumerating a key per element costs more than the tested ceiling permits.
A representation-aware hardening path is a prerequisite for this workload.
It must retain the observable behavior of aliases, ordinary properties and prototypes.

A 4,096-iteration sum exposed the cost of using the storage interface inside the execution
loop.
These are medians of warm dispatch alone, with 30 sessions per engine and 23 warm samples
per session.

| Loop | PigIron SQLite | PigIron memory | IronHorse SQLite | IronHorse memory |
| --- | ---: | ---: | ---: | ---: |
| Per-iteration binding | 157.30 ms | 15.95 ms | 0.505 ms | 0.484 ms |
| Reused binding | 34.90 ms | 4.91 ms | 0.486 ms | 0.464 ms |

The per-iteration binding caused 36,918 adapter reads and 24,590 writes on PigIron.
Even the reused binding incurred 24,626 reads and 8,200 writes.
The memory control removes much of that cost, and a substantial execution gap remains.
For PigIron the next architectural question is how to keep temporary computation local
while preserving captured identities, exceptional exits, suspension, rollback and metering.
A faster SQLite query cannot answer that alone.

### The language advantage survives a matched test

The [conformance trial](conformance.md) ran every one of the 38,181 selected strict
Test262 variants with matching source and harness inputs, using fresh native realms.
With original strict helpers, neither locked engine passed a positive test.
The inherited `toString` assignment in setup blocked most cases.
The diagnostic instead defines an own method on the harness error prototype.
It leaves the guest's inherited assignment rule intact.

| Locked realm with the own-method diagnostic | PigIron | IronHorse |
| --- | ---: | ---: |
| All passing variants | 24,943 (65.3%) | 33,485 (87.7%) |
| Positive cases passed | 21,408 | 29,546 |
| Built-in cases passed | 7,302 | 13,188 |
| Passes unique to this engine | 317 | 8,859 |

Both passed 24,626 cases and neither passed 4,379.
The difference includes intentional realm restrictions, helper failures and resource ceilings.
A separate diagnostic changed how a helper obtains the Function prototype and unlocked
2,605 additional PigIron passes without adding a global constructor.
The main counts retain the first diagnostic.
The [verdict matrix](conformance/verdicts.tsv.gz) preserves individual outcomes.

Both engines ran the generated Endo cache workload.
IronHorse passed the Base64 round trip and, with the real worker setup, ran the Exo counter
and loaded all three application bundles.
These checks cover initialization and selected calls.
They leave full application delivery and recovery untested.
PigIron lacks the view predicate used by the encoder.
Large bundles encountered independent byte, token, wire and syntax limits in controlled
follow-ups.
Some cases that IronHorse passes also depend on capabilities intentionally excluded from
PigIron's initial profile.

## Decision boundary

If choosing one base today, start from IronHorse and hold it to the existing persistent
vat requirements.
Three tests would determine whether to keep that choice.

1. **Can selective access survive a real heap?**
   Extend the indexed path to content keys, deletes, clear, live iterators, weak edges and
   unrelated object families.
   Measure decoded bodies and metadata through publication as the heap grows.
   Preserve the explicit full collector as a correctness reference while testing bounded
   maintenance.
2. **Can the consumer recover without changing what the guest sees?**
   Preserve a successful staged prefix, bind outputs to durable state, and retry after
   lost acknowledgement.
   Carry a guest-created compartment, cross-compartment closure, suspended await and
   pending finalization through the same test.
   Compare exact and one-short budgets against an uninterrupted control.
3. **Can the same release meet the deployment constraints?**
   Confirm safe Rust, verified portable AOT artifacts, the chosen strict locked realm and
   100 MiB hardening on native before validating browser persistence.
   None of these trials qualifies the browser build.

Reconsider PigIron if making IronHorse pass those gates would require replacing its core
execution or storage model, or if PigIron demonstrates much cheaper temporary computation
and replay-invariant reclamation while closing the application gaps.
No experiment establishes an engineering schedule or licenses a change to the spec graph.
The prototype patch, harness diagnostics and measurement drivers are isolated here.
Neither production engine changed.
