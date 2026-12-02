---
id: intrinsic-manifest-interface
kind: decision
status: convention
affects: [intrinsic-manifest]
sources:
  - upstream:hardenedjs
  - upstream:ses-compartment-model
  - upstream:ecma262-realm
  - upstream:ecma262-integrity
---

# Intrinsic manifest and VM boundary

## Decision

Describe the locked graph as immutable Rust data for native property operations and
lockdown. Each graph identity has a canonical name and a profile. The VM supplies scope
and dispatch and can encode a reference without storing the canonical object's graph.
The descriptor table includes the frozen metadata and accessors of native functions.
Use an own-descriptor lookup followed by normal prototype walking and receiver dispatch.
Use graph closure and frozen descriptor flags to certify the canonical graph during harden.
Global recipes that require per-compartment state resolve to separately allocated VM
identities. The same static manifest serves all compartments in an isolate.

Give the initial integration graph its own profile label. This preserves the distinction
between the new installation contract and prior execution profiles and leaves the full
release surface tracked in the [release inventory](../registries/intrinsic-release.md).
A VM can advertise that integration profile after installing the entire specified graph
and supplying all its native dispatch handlers.

## Alternatives

- Build the graph by reflecting on another JavaScript engine. The descriptor surface and
  native identity would depend on that engine and its version.
- Allocate the graph as ordinary durable objects each time an isolate is initialized.
  That would make cold reads and checkpoint state depend on redundant primordial records.
- Store a target compartment in each evaluate method. Shared methods with genuine receiver
  checks preserve the identity of the method across compartments and keep target authority
  in the reference that explicitly grants it.
