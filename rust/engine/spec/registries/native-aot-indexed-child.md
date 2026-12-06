---
id: native-aot-indexed-child
kind: registry
target: rust
depends: [native-aot-suspended-admission, native-durable-map, native-compartment-restart]
affects: [IH-AOT-RESTORE-1, IH-RSM-HOME-1, IH-RSM-FRAME-1, IH-RSM-FUEL-1, IH-MAP-PUBLISH-1]
---

# Verified child delivery on the indexed heap

Use the existing collection-capable memory store and M6P1 SQLite layout.
Bind the verified initializer, drivers, child grants, meter, limits and boot identity in
the consumer's profile. The store signature and existing record lease identify the same
authoritative history from attachment through publication.
Use a fresh store for this comparison.

As a setup control, execute the [fixed initializer](../../targets/native/fixtures/native-aot-indexed-child/inputs.json)
in the shared native child machine and require a quiet return and zero outputs.
Bootstrap one native Map with numeric key 1 and value 41 into the indexed layout.
Reopen under a record lease and demonstrate the actual boundary between the ordinary
resident delivery entry and the indexed session before changing either.
Record any earlier bootstrap, attachment or restore refusal at its actual stage.

At revision `39b943476` the resident setup on both backends reads 41.
Memory persists one indexed row and attaches it. The resident authorized entry then
refuses attached backing before dispatch.
SQLite refuses bootstrap before it can persist that row: the current writer emits schema
39 and the indexed envelope checks for schema 38. The database has no committed seed.
For current fresh indexed histories, bind the supported schema and container version
to the publication profile and check them on open. Preserve the schema 38 trial evidence
with its matching reader. Keep read-only open separate from any migration.

The indexed session must accept the same authorized Scripts and catalog as the resident
trial. Validate the existing backing authority, use the store's fault handling for
relink and execution, and retain the M5 child meter and quiescence checks.
An attached point read emits 41. An update followed by publication and a fresh process
point read emits 42. Record the selected row reads and restore costs separately.
With the verified child and root Scripts from the async fixture, compare the guest-created
homes, both suspended frames, exact fuel and ordered outputs with the resident control.

For release, place the retained closure in the selected Map value, include an unrelated
cold object and artifact, and measure actual body accesses at both M4 fixture sizes.
The [integrated trace criteria](native-code-restart-harness.md#m4-integration-and-trace)
also require independent code body loading. The initial Map setup and numeric point give
no evidence about the cost of loading code or about a million-entry lookup.
