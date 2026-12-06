---
id: native-aot-child-delivery
kind: registry
target: rust
depends: [native-verified-artifact, native-compartment-restart]
affects: [IH-AOT-AUTHORITY-1, IH-AOT-RESTORE-1, IH-RSM-HOME-1, IH-RSM-FUEL-1]
---

# Qualify child compartment delivery before suspended restart

Apply the existing [trial authority and schedule](native-aot-trial-packet.md#non-compiling-authority)
to a synchronous child delivery.
This step follows the [rooted closure restart](native-aot-closure-restart.md) and exercises
the compartment portion of A2 and R1.
The combined Promise, proxy and continuation cases retain their separate witnesses.

## Current refusals and ordinary controls

Run `"use strict"; globalThis.child = new Compartment();` through the ordinary
native delivery catalog with ample fuel.
Record the VM's `delivery:guest-compartment` refusal and the unchanged durable head,
frontier and effects.
The native delivery entry also refuses an already shared machine, and the emit
installation and checkpoint boot profiles are standalone.
Use the ordinary delivery entry and the store selected for that entry in subsequent
comparisons.

The [native SQLite baseline](../../../endo/tests/native_aot_child_delivery.rs) exercises
the public delivery API and the underlying VM entry independently.
The VM returned `Operational(Refused("delivery:guest-compartment"))` and the public
consumer returned `Engine("native delivery failed")`.
The committed predecessor, including its pending effect, survived.
A later delivery on the same machine committed bytes `[90, 1]` at 3,428,104 raw fuel.
A fresh store open read the same successor.

Keep these ordinary controls as reference observations.

- `guest_compartment.rs::a_throw_inside_a_compartment_restores_the_calling_environment`
  shows that a thrown child completion returns to the caller's globals.
- `shared_machine.rs::shared_objects_and_cross_compartment_closures_roundtrip`
  shows that a transferred callable reads its defining global after ordinary restore.
- `persist_gates.rs::a_dead_compartment_instance_does_not_open_the_persist_gate`
  shows the lexical and boot-profile refusals even after the child object has been collected.

## Guest admission and delivery

Select a compatible trusted shared boot and effect endowment for this trial.
Create both children with the named guest constructor from a delivered root Script.
Bind their creation occurrences to the packet's persistent child identities before lookup.
Use the packet's immutable pregrant for child 1 and no grant for child 2.
The same verified Script and source string must reach the same ordinary
`Compartment.prototype.evaluate` operation on both receivers.
Use the normal brand check and argument expression evaluation before the trial's String
and length checks.
Reject a non-String without coercing it.
The catalog hit or miss on `globalThis.home;` costs exactly 272 raw units,
separate from ordinary call, argument and exception charges.
The unauthorized child receives the packet's catchable `EvalError` and exact
`source not admitted` message before requested dispatch or linkage.
Test a single changed source unit and a receiver or argument side effect independently.
Use a separate history pregranting child 2 to show that its own `home` is observed.

The mapped unit is a strict Script.
Use ordinary Script declaration and global binding semantics for that mapping.
The legacy compiler bridge uses Eval declaration instantiation, including its
configurable global declaration behavior.
Preserve that path for legacy callers and qualify the mapped behavior with an independent
ordinary strict Script control whose declaration is distinguishable from an Eval declaration.
A home-property read alone exercises environment selection.
Mapped execution shares the outer delivery's meter and returns to the ordinary caller.
Keep the packet's source-string denials for direct and indirect eval and dynamic constructors.
An offline preparer may compile fixtures.
Measure the accepted mapping in the runtime with no compiler or compiler service.

## Publish and reopen the child

Keep the actual child objects in guest roots across publication.
Carry their association to the restored environments and the ownership that keeps those
environments alive.
Check this association independently from the restored homes of exported callables.
Exercise a global lexical cell that shadows an own property with the same name, and test
its value and writability after reopen.
The lexical lives on the environment and is separate from both the global object's
property chain and the callable's captured local cell.
Select and validate the same root identity, creation occurrences and external catalog
digest at reopen.
Reattach the same trusted grants through that catalog.

In uninterrupted and fresh-process arms, call the retained object through its ordinary
`evaluate` property and call a child-defined closure exported to the parent.
Assert the child's home value, an alias's identity, sibling sharing, the independence of
a second activation and the parent's original home after return.
Test a mismatched child association, missing catalog or grant, and wrong callable home
at their applicable admission boundaries.
Compare ordered effects, exact raw and whole receipts and the durable checkpoint.
Attempt one whole fuel unit short, verify no publication, then fund a retry from the
same predecessor.
Use the existing native meter, rollback and checkpoint machinery for these observations.
A host-created compartment or a direct host call to a restored function is an ordinary
control and cannot satisfy the guest admission and publication checks.

## Identify the trusted catalog on reopen

For the disposable child trial, hash the ASCII domain `IH-AOT-CHILD-CATALOG-1`
and one zero byte with SHA-256, followed by these fields in order.
All counts and UTF-16 units use unsigned little-endian encoding.

1. A 16-bit artifact count, then each artifact in lexicographic UTF-16 source order.
   Each record contains its 32-byte artifact ID, a 32-bit source-unit count and the exact units.
2. A 16-bit grant count, then each grant in (numeric child ID, artifact ID bytes) order.
   Each grant contains its 32-bit child ID and the 32-byte ID of a catalog artifact.

Each exact source and artifact ID occurs once in the catalog.
Each grant occurs once and names a nonzero child and an admitted mapped Script.
An empty catalog grants nothing.
The digest identifies the VM's Script selection on reopen and carries no external object names.
