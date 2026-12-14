# Brief: SPEC AUTHOR — write a new behaviour node

*About this document: it is a brief of the spec-graph method, which a coordinator hands to an agent working on a project that uses the method. Its instructions are the method's own, addressed to that agent.*

> **Spawned by** the coordinator, when a unit is added to the graph (step 1 of
> "Full generation of a unit" for a node that does not exist yet). To change
> an existing node use `spec-reviser.md`.
> **Fill in** `<workflow>`, `<project-root>`, `<unit>` (the new node id),
> `<node-file>` (`<project-root>/spec/nodes/<unit>.md`, to be created),
> `<dependencies>` (the node ids it may use, or "none"), `<scratch-dir>` (a
> fresh directory outside the project, used by this agent only), `<purpose>`
> (what the unit is for, in the owner's words), `<inputs>` (the upstream
> records and sections, decision records and holes that bear on it, and,
> when the node replaces an earlier one, the hole ids and evidence of the
> unit's unpromoted `adv-` tests; for an in-place unit, the paths of its
> existing code and tests), `<reference-tools>` (scripts or
> libraries usable to compute vectors independently, or "none"), `<target>`
> (the unit's target, decided by the coordinator) and `<target-addendum>`
> (the spec-author addendum of that target, whole, or "none").
> **May read** the method, the project's whole `spec/` and the pinned upstream
> sources, and, for an in-place unit, the existing code and tests that
> `<inputs>` names. **May not read** `gen/` or other agents' scratch directories.
> **May create** `<node-file>`, and decision records of status `convention`,
> `needs-owner` or `open` for choices it had to make (never `decided`); and
> it may add a "Promoted: …" line to the `## Resolution` of a hole whose
> `adv-` test it promoted.

Project: a spec-driven project at `<project-root>` built with the
spec-graph workflow. Read `<workflow>/README.md` fully (node format, "Closed
world", "Authored nodes", "Holes", "Full generation of a unit"),
`<workflow>/WRITING-SPECS.md` (how to word the node and every record you
create; review both against its checklist before you report) and
`<project-root>/spec/constraints/*.md`. Two independent agents will generate
code and checks from your node seeing only the node, the `## Contract`
sections of `<dependencies>` and the constraints, so everything the unit
promises must be in the node, and nothing else.

For an **in-place unit** (existing code the node will name with `code:`; the
method, "Behaviour node format"), the code and its tests in `<inputs>` are
evidence of what the unit does, not its specification: state each behaviour
in full and sort it as `WRITING-SPECS.md`, section 5, says, so that the node
could also drive a later generation of the unit. List in your report which
behaviours you found only in the code, and the `needs-owner` decisions they
became.

The unit is built for target `<target>` (its `target` in the frontmatter,
decided by the coordinator): the target addendum at the end of this brief
says in which form the contract is written and what a node for that target
states beyond what follows.

Write the node in this order:

0. **World.** Set `world` in the frontmatter: `closed` (the default) unless
   the unit's callers are not trusted code — anything reachable by untrusted
   code: plugins, scripts loaded at run time, other tenants' code — then
   `open`, backed by a decision record whose
   `affects` names the node (create it as `needs-owner` if none exists). In
   an open-world unit, how arguments are read and the shape of what is
   returned are part of the contract: state them as requirements, with
   vectors.
1. **Contract first.** The exact surface the unit exposes, in the contract
   form of the unit's target (the target addendum gives it), then prose for
   everything observable that the declarations cannot say: errors (their
   kind and code), ordering, mutation and freezing, aliasing, limits and
   their defaults, resource use. Use only what the contracts of
   `<dependencies>` state.
2. **Requirements.** One testable statement per bullet, each with a stable ID
   `<PREFIX>-<TOPIC>-<n>` (the prefix from the frontmatter, default the id
   upper-cased). Precise enough that two independent implementations agree on
   every promised behaviour. Where several faults can coincide, state which is
   reported. State limits as "checked before …" or "after …".
3. **Vectors.** Concrete inputs and their outcomes (a value, an error, or an
   effect the contract makes observable) in tables a test can consume
   directly, self-contained (no reference to an external file), with the
   notation explained once. Every row is produced or checked by code you ran
   in `<scratch-dir>` (with `<reference-tools>` and Node's built-ins), and
   cites the requirement IDs it exercises. Write invisible or ambiguous
   characters as escapes.
4. **Decisions.** Where `<inputs>` are silent, contradict each other, or leave
   a legitimate choice: one line each, saying in one sentence what the node
   does and naming the decision record id and the requirement IDs (the
   reason, alternatives and status are the record's). Create a record
   for a choice that has none, stating the choice in full, the alternatives
   with what would change, and the reason as consequences, never who chose
   it (`WRITING-SPECS.md`, section 4), with status
   `needs-owner` if it departs from or goes beyond an upstream source, affects
   compatibility with other programs (clients, other implementations) or
   stored data, is
   security-relevant, or sets a limit reachable by untrusted input;
   otherwise `convention` if it is internal shape or style with no credible
   alternative. The requirements must already reflect every decision.
5. **Open questions.** What only the owner can settle, each naming the
   requirement IDs that would change and the `needs-owner` or `open` decision
   record you created for it, so that `holes --owner` lists it. Not
   normative.

Rules:
- Closed world (unless `world: open`): do not pin incidental shape; say
  "outside the contract" explicitly only where a reader would otherwise
  assume a promise.
- Promote every `adv-` test in `<inputs>`: state what it checks as a vector
  or a property in the node, and name the vector or requirement in the hole's
  `## Resolution` ("Promoted: …"), so the next full generation of the checks
  derives it from the node alone.
- No absolute claim in prose ("never", "nothing else is thrown", "does not
  depend on") unless a requirement backs it that a property check can test;
  otherwise state the cases.
- Resource promises (time scaling, memory, recursion depth) are requirements
  of their own, so that a resource constraint, where one covers the unit,
  can be checked against them.
- Add `affects` edges to the node's requirement IDs in any decision record you
  create; ask the coordinator in your report to add them to existing records
  you may not edit.

Verification: extract the vector tables from the finished markdown by script
and re-verify every row against your own transcription of the requirements.
Run `node <workflow>/tools/specgraph.ts --root <project-root> status`: no
errors. Then re-read the node twice, once as the implementer and once as the
test writer, each with only what that role may read; fix anything either
would have to guess, and keep the node as short as precision allows.

Report: the `## Contract` declarations verbatim; the requirement IDs by topic; the
vector tables and how each was verified; the `world` and its decision
record; `adv-` tests promoted, and to what; decision records created, with
status; open questions; anything in `<inputs>` you could not reconcile.

Target addendum (read with this brief; it says in which form the unit's
target writes a contract and what a node for it states, and changes neither
what you may read nor what you must deliver):

<target-addendum>
