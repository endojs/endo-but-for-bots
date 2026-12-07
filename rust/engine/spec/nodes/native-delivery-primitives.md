---
id: native-delivery-primitives
kind: behaviour
target: rust
prefix: IH-NATIVE
depends: []
---

# Execute one native IronHorse input

## Contract

A trusted caller supplies one already-linked strict Script to a quiescent standalone
interpreter with the deterministic native Math profile.
Run the Script and drain its runnable Promise jobs within one fuel allowance.
The operation returns guest completion and copied syscall records after reaching quiescence.

## Requirements

- **IH-NATIVE-INPUT-1** — Starting twice from the same compatible admitted VM seed on
  the same release binary and platform, with the same profile, policy, limits and linked
  input, require matching completion, receipt, syscall records and the guest observations
  specified by the native vectors when both runs complete without operational interruption.
  Run synchronous calls within the same input and drain runnable Promise jobs in queue order,
  including jobs enqueued during the drain.
  Quiescence requires no active execution or runnable jobs and allows unresolved promises.
  Charge the Script, its jobs and the byte copy endowment to the same delivery-local allowance.
  Settle fuel at completion as well as at the execution checks.
  Report net raw fuel in 16.16 units and whole fuel rounded down once for the delivery,
  independently of earlier executions.
  A positive whole receipt is sufficient at its exact budget and exhausts fuel at one whole
  unit below it when other limits permit execution.
- **IH-NATIVE-OUTPUT-1** — A boot-installed native endowment with a fixed unsigned 32-bit tag
  accepts one genuine Uint8Array whose current range is in bounds on an attached non-shared
  buffer.
  A valid empty range is allowed.
  An invalid invocation raises a guest TypeError.
  Each accepted invocation privately copies the bytes of the current view in execution order,
  without guest conversions or accessors.
  Later changes to the guest buffer leave the copied bytes intact.
  Return tagged records only with a completed execution, including a guest throw that reaches
  quiescence.
  Release no records when execution aborts for fuel, quota or an operational stop.
  The endowment performs no external I/O and exports no guest references.
- **IH-NATIVE-OUTCOME-1** — Distinguish normal Script return and uncaught Script throw as two
  guest completion statuses.
  A guest throw preserves earlier guest mutations and the runnable jobs still drain.
  Fuel exhaustion, logical quota refusal and operational stops are distinct abort outcomes.
  Operational stops include cancellation, deadline, dispatch ceiling and engine failure.
  Fuel and quota aborts bypass guest catch and finally.
  An admission refusal has its own outcome before guest dispatch.
  Report admission as unchanged only when the entry guarantees that property.

## Vectors

See the [native primitive vectors](../registries/native-primitive-vectors.md).

## Decisions

See the [profile decision](../decisions/native-primitive-boundary.md).

## Open questions

The native target records execution evidence against the named vectors.
