# Brief: SPEC REVISER — revise one behaviour node to apply decided changes

*About this document: it is a brief of the spec-graph method, which a coordinator hands to an agent working on a project that uses the method. Its instructions are the method's own, addressed to that agent.*

> **Spawned by** the coordinator, when a node must absorb owner rulings,
> settled decisions, open holes or a dependency's changed contract (step 1 of
> "Full generation of a unit" for an existing node). For a new node use
> `spec-author.md`.
> **Fill in** `<workflow>`, `<project-root>`, `<unit>`, `<node-file>`,
> `<dependencies>`, `<scratch-dir>` (a fresh directory outside the project,
> used by this agent only), `<contract-changes>` (for each dependency whose
> `## Contract` changed: what changed that affects dependants, or "none"),
> `<node-changes>` (the node-specific changes to make, quoting the owner where
> the owner ruled), `<adv-tests>` (for each of the unit's unpromoted `adv-`
> tests: its hole id and the evidence path of the test, or "none"),
> `<reference-tools>` (any scripts or libraries that may be used to compute
> vectors independently, or "none") and `<target-addendum>` (the
> spec-reviser addendum of the unit's target, whole, or "none").
> **May read** the method, the project's whole `spec/` (nodes, constraints,
> decisions, upstream records and the pinned upstream sources, holes). **May
> not read** `gen/` (it implements the previous spec) or other agents' scratch
> directories. **May edit** only `<node-file>` and the hole records it
> resolves, applies or promotes, and **may stamp** with `review` the records
> it read against the revised node and found still holding.

Project: a spec-driven project at `<project-root>` built with the
spec-graph workflow. Read `<workflow>/README.md` fully (method, node format,
"Closed world", "Authored nodes", "Holes"), `<workflow>/WRITING-SPECS.md`
(how to word the node, and how to edit it so that the cheapest tier of change
stays open; review the node against its checklist before you report) and
`<project-root>/spec/constraints/*.md`. Code and checks are regenerated from
your node by two independent agents who see only the node, the `## Contract`
sections of its dependencies and the constraints. Every behaviour the node
PROMISES must be pinned. Under the closed-world rule (the default; the
node's `world` frontmatter) anything not stated is outside the contract,
arguments are assumed to be genuine values of their declared types (in
the contract form of the unit's target), and incidental shape (where an error's name/code live, prototypes and
key order of results beyond what a caller needs, receivers, imitation
objects, inherited or array options objects) is NOT pinned and has no
vectors. In an open-world unit — one whose callers are not trusted code,
`world: open`, backed by a decision record affecting the node — how
arguments are read and the shape of results are in scope and must be pinned
like any other promise. Keep `world` as it is unless `<node-changes>` or a
decision record changes it. The aim is a correct and SHORTER node.

You may edit: `<node-file>`, and hole records under `spec/holes/` that you
resolve (set `status: resolved`, fill `## Resolution` with requirement and
vector IDs; for a hole that also touches other units, add `<unit>` to its
`applied` list instead, and resolve it only when `applied` then covers every
unit it touches) or whose `adv-` test you promote. Do NOT edit other nodes, decisions, upstream records, the tools or
`gen/`. Never renumber or reuse requirement IDs or vector IDs: rewrite in
place, add new IDs at the end of a topic, and replace a void requirement with a
one-line "Withdrawn: …" bullet. Retired vector IDs are simply not reused.

Inputs to apply:
1. `<contract-changes>`: the new `## Contract` of each changed dependency in
   `<dependencies>`. Rewrite every vector, type and requirement of your node
   that used a form the dependency no longer has, and rely only on facts the
   dependency's Contract now states.
2. Every decision record in `spec/decisions/` whose `affects` lists a
   requirement of your node or your node id. New rulings are applied by
   rewriting the record; an older record may still carry `Ruling` lines at
   the end, and such a line overrides the Decision text above it (report the
   record, so it is rewritten). Decisions with
   status `decided` or `convention` are settled; `needs-owner` ones stand as
   working defaults. Each item in your node's `## Decisions` names the
   decision record id, and neither its status nor who chose: remove any
   status label or attribution you find there. You may not edit records:
   report each one that contradicts the node, states a superseded choice, or
   speaks of the state of other items (`WRITING-SPECS.md`, section 7).
3. Every OPEN hole in `spec/holes/` whose `about` touches your node (your node
   id or one of its requirement IDs), following its `## Resolution` proposal
   and any ruling notes, unless that conflicts with a decision or, in a
   closed-world unit, the closed-world rule (then the decision wins, and holes
   that only ask to pin incidental shape are resolved as "outside the contract
   (closed world)").
   Remove any list of pending corrections from `## Open questions` once
   applied.
4. `<node-changes>`, restated as behaviour: the node never quotes the owner
   or says who chose.
5. `<adv-tests>`: promote each. Read the test in its evidence file, state
   what it checks as a vector or a property in the node (it tests a
   requirement the node already has, so this is a clarification), and add "Promoted: <vector or
   requirement IDs>" to the hole's `## Resolution`, so the next full
   generation of the checks derives it from the node alone. A test that
   asserts something the node should not promise is not promoted: report
   it.

Records behind the node: once the node is written, run
`node <workflow>/tools/specgraph.ts --root <project-root> suspect`. It lists
every link from a decision, upstream record or open hole whose target (a
requirement, your node, an upstream record) changed since the record was last
reviewed. Read each listed record against the current text of each target.
If it still holds as written (its title, its choice, every number it quotes,
its `affects`), stamp it:
`node <workflow>/tools/specgraph.ts --root <project-root> review <record-id> --by spec-reviser --reason "<what you checked>"`,
one record at a time. If it does not, do not stamp it: report it with the
sentence or field that no longer holds and the rewrite you propose (or that
it is superseded or withdrawn, `WRITING-SPECS.md`, section 7); the
coordinator rewrites and stamps it before the lock. A hole you resolve needs
no stamp.

Verification: every literal in a new or changed vector (computed amounts,
encoded output, hashes, dates, error codes, counts) must be produced or checked by code you ran,
in scratch scripts under `<scratch-dir>`, using `<reference-tools>` and Node's
built-ins. Do not rely on `gen/`. After writing, extract the vector tables back
out of the finished markdown with a script and re-verify every row against your
own transcription of the node's rules. Write invisible or ambiguous characters
as escapes. Run `node <workflow>/tools/specgraph.ts --root <project-root> status`:
no errors.

Then do a full self-review, once as an implementer and once as a test writer,
each with no other context than what that role may read; fix anything either
would have to guess. Replace every absolute claim in prose ("never", "nothing
else is thrown", "does not depend on") by the cases it covers, or back it with
a requirement a property check can test.

Report: the new `## Contract` declarations verbatim; each contract change as a
bullet; requirement IDs changed / added / withdrawn; vector IDs added /
retired; holes resolved, applied and promoted; `adv-` tests not promoted,
with the reason; line count before and after, and any size warning `status`
prints for the node; the records reported under item 2; the records
`suspect` listed, each stamped or reported with its proposed rewrite;
anything unresolved or needing the owner.

Target addendum (read with this brief; it says in which form the unit's
target writes a contract, and changes neither what you may read and edit nor
what you must deliver):

<target-addendum>
