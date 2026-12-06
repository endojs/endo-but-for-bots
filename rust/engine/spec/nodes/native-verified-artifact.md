---
id: native-verified-artifact
kind: behaviour
target: rust
prefix: IH-AOT
depends: [native-delivery-accounting, native-delivery]
---

# Admit verified portable code

## Contract

The trial compiles strict Script ahead of time with the existing IronHorse compiler.
Admitted operations retain their ECMAScript and selected Hardened JavaScript semantics.
Literal, closure and suspension witnesses qualify the boundary in stages.
Record gaps against broad strict JavaScript and its standard library.
Legacy entry points retain their source compilation behavior.

## Requirements

- **IH-AOT-IDENTITY-1** — Define canonical portable bytes with an explicit version, profile,
  goal, feature set, executable body, exact symbol encoding, and binding and resume metadata.
  Bind the artifact identity to all canonical bytes and the executable entry to that identity.
  Identical compiler inputs and pinned semantic options yield identical bytes in independent
  native builds. Encode code units and numeric values without host-dependent normalization.
  Exclude live values, process pointers, runtime-interned name IDs and linked caches from the
  portable bytes. Refuse unknown or corrupt compatibility tuples distinctly before execution.
- **IH-AOT-VERIFY-1** — Validate the envelope, canonical tables, admitted instructions and
  operands, entry ranges, successors, exception and resume edges and abstract frame shape.
  Validate every callable body, including bodies whose invocation is unreachable.
  Verify linkage, capture indices and layouts, stack effects and joins, handler scope and
  operand depths, and the valid state at each supported suspend point.
  Bound byte, table, frame and verifier work before allocating or following records.
  Report limit failure separately from malformed or incompatible code.
  The runtime and relinker consume only verified code on this path.
  Fail closed at admission without guest execution or linking writes to the live machine.
- **IH-AOT-AUTHORITY-1** — A trusted source mapping binds exact UTF-16 source, goal, strictness,
  execution context and semantic compiler options to the verified artifact and entry.
  A separate, trusted grant authorizes that binding in the target compartment.
  Source digests in artifact headers and grants to other compartments convey no authority.
  An authorized mapping dispatches verified code with the required environment semantics.
  Matching performs no parsing or compilation. Unknown source, wrong contexts and missing grants
  fail before the requested code or its linkage can execute.
  Preserve ordinary argument evaluation and specified coercion around a guest call separately.
  Close runtime compilation routes through guest evaluators and dynamic constructors, including
  constructor aliases. Paths outside the selected context policy receive the documented refusal.
- **IH-AOT-RESTORE-1** — Restore the exact admitted artifact, entry, binding layout and context
  authority for each callable and continuation that the checkpoint references.
  Reproduce symbol linkage with the existing VM machinery.
  Refuse missing, substituted or incompatible code and metadata before admitting the affected
  executable state. A failed restore exposes no executable machine and writes no durable state.
  Historical stores remain available through the declared legacy path.
  An unavailable or incompatible tuple requires explicit refusal or a separately approved
  offline conversion with verification before publication.

## Vectors

The [portable closure trial](../registries/native-aot-closure-trial.md) checks
ordinary inline entries and shared mutable cells in a compiler-free loader,
then checks those callable references through a separately rooted checkpoint.

[A1 and A2](../registries/native-code-restart-vectors.md) cover canonical bytes, verifier limits
and compartment grants. R1 and F1 carry the verified identities through restore.

## Decisions

- [Native artifact boundary](../decisions/native-artifact-boundary.md)

## Open questions

The artifact decision tracks the admitted language contexts, wire and checkpoint identities,
verification ceilings and retained reader policy.
The [artifact witness](../holes/native-verified-artifact-witness.md) tracks missing observations.
