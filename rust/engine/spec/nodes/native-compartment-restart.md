---
id: native-compartment-restart
kind: behaviour
target: rust
prefix: IH-RSM
depends: [native-verified-artifact, native-publication, native-durable-map]
---

# Resume compartments and pending async work

## Contract

The native consumer admits trusted inputs against a verified checkpoint and artifact profile.
A pending await can span publication. Each later delivery settles work under its own M3 budget.
The integrated witness uses the M4 successor SQLite format and its exact trace oracle.
The M3 memory and SQLite arms supply reference observations.
M6 adds exact logical GC and separate cleanup inputs.

## Requirements

- **IH-RSM-HOME-1** — Restore guest-created compartments and their distinct globals, lexical
  environments and grants. Restore each transferred callable's home environment and permitted
  capabilities. Preserve shared capture cell identity across aliases, and keep separate factory
  instances independent even when they have identical code. A caller opening the same artifact
  in a different compartment cannot change a retained closure's home or grant source authority.
- **IH-RSM-FRAME-1** — Restore a suspended continuation only against the verified artifact,
  entry and resume cursor with its live operands, locals, environments, pending completion and
  handlers, and exact original result Promise. Validate row types, references, layouts and the
  compatible continuation state before admitting it. Preserve pending reaction and resolver
  identities and settlement guards. A dormant await survives quiescent publication and reopen
  without becoming runnable. Active execution and runnable jobs continue to forbid publication.
- **IH-RSM-JOBS-1** — An authorized later delivery can fulfill or reject retained pending work
  through its ordinary resolver. Preserve the await constructor lookup and exception semantics,
  Promise adoption and settlement, catch and finally order, and FIFO reactions including jobs
  queued by the resumed frame. Match ordered durable effects, observable state and input frontier
  to uninterrupted execution. Keep ordinary Promise drains separate from finalizer notification.
- **IH-RSM-PROXY-1** — Preserve callable and constructible brands, revocation, trap order and
  exceptions for live and revoked proxies retained with the continuation state. Preserve an
  outer proxy's established brands when its target proxy is revoked. Rewarming derived checks
  cannot change durable logical identity or compute receipts.
- **IH-RSM-FUEL-1** — Bind all accepted delivery kinds and both backends to one declared
  compatible meter definition. Inventory and independently derive settled raw charges by
  operation and check point, including native callbacks, exceptions, suspension and job work.
  Compare raw debit, rounded receipt, terminal condition and first failing check across
  uninterrupted, replay, restart, warm and cold, and permitted private maintenance schedules.
  Verify exact-budget success and one-short rollback. Apply the M3 rules to staged prefix,
  remaining fuel, overflow, logical quotas and distinguishable operational failures.
  Bound and record physical artifact verification, loading, relinking and store work separately.
  Cache residency and backend latency cannot set guest debits.

## Vectors

[R1, R2 and F1](../registries/native-code-restart-vectors.md) compare uninterrupted,
cold and warm executions and inject isolated failures at the restore and fuel boundaries.

## Decisions

- [Native artifact boundary](../decisions/native-artifact-boundary.md)
- [Native delivery boundary](../decisions/native-delivery-boundary.md)

## Open questions

The [change impact ledger](../registries/native-code-restart-review.md) assigns the review.
The [restart](../holes/native-compartment-restart-witness.md) and
[meter](../holes/native-restart-meter-witness.md) witnesses remain open.
