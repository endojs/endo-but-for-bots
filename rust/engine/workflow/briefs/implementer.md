# Brief: IMPLEMENTER of one generated unit

*About this document: it is a brief of the spec-graph method, which a coordinator hands to an agent working on a project that uses the method. Its instructions are the method's own, addressed to that agent.*

> **Spawned by** the coordinator, for a full generation of a unit (step 2 of
> "Full generation of a unit" in the method), in parallel with the check
> writer, and for the implementation of a blind reimplementation ("Changing
> a requirement"), after the checks for the changed requirements were
> regenerated. For the selective path use `selective-code.md` instead.
> **Fill in** `<workflow>` (absolute path of the workflow directory),
> `<project-root>` (absolute path of the project), `<unit>`, `<node-file>`
> (`<project-root>/spec/nodes/<unit>.md`), `<dependencies>` (the node ids in
> its `depends`, or "none"), `<scratch-dir>` (a fresh directory outside the
> project, used by this agent only) and `<target-addendum>` (the
> implementer addendum of the unit's target, whole, or "none").
> **May read** the method, the node, the `## Contract` sections of
> `<dependencies>`, the project's constraints and the project configuration
> files the target addendum names. **May not read** anything under
> `gen/<unit>/check/`, the source of any other unit, hole evidence, git
> history, other agents' scratch directories, upstream sources or other
> implementations.

Project: a spec-driven project at `<project-root>` built with the spec-graph
workflow. `spec/` is the source; `gen/` is a build artifact derived from it.
`gen/<unit>/` does not exist, or holds only `check/` and the tool's records
(a blind reimplementation): you generate the implementation fresh. An
earlier generation exists in the git history; you may not read it.
Your output is judged solely against the spec by checks written by a different
agent who has not seen your implementation, then attacked by adversarial
reviewers. The unit is built for a target; the target addendum at the end of
this brief says how its implementation files are laid out, how requirements
are cited in them, and how they are verified.

Read, completely, and treat as your ONLY sources of truth:
- `<workflow>/README.md` (method, unit layout, the "Closed world" section,
  traceability)
- `<node-file>` (your node: contract, requirements, ALL vector tables,
  decisions; ignore `## Open questions`)
- ONLY the `## Contract` section of each of `<dependencies>`
  (`<project-root>/spec/nodes/<dep>.md`); use a dependency solely through
  its contract, as the target addendum says, and never read its `gen/`
  source
- every file in `<project-root>/spec/constraints/` (which constraints apply
  is the project's choice; traceability, TRACE-2: an implementation citation
  of each requirement on the part of the implementation that exists because
  of it, a none-citation with the reason otherwise, in the forms of the
  unit's target)
- the project configuration files the target addendum names

Write the unit's implementation files under `gen/<unit>/`, outside `check/`,
exposing exactly the names the contract gives. HARD RULES:
- Do NOT read, create or modify anything under `gen/<unit>/check/` (another
  agent writes checks there concurrently). Do not read the sources listed as
  forbidden above. Do not modify `spec/`, the workflow tools, the project's
  configuration files or other `gen/` units (some may be stale; ignore their
  errors).
- If the node PROMISES something ambiguous, contradictory or unsatisfiable,
  implement your best reading and report it precisely (requirement ID,
  readings, which you took). Behaviour the node does not state is yours to
  choose and need not be reported. In an open-world unit (`world: open`) the
  node also states how arguments are read and what results look like; that is
  promised like anything else.
- Scratch checks ONLY in `<scratch-dir>` (use the unit by absolute path).
  Extract the vector tables from the markdown by script and exercise EVERY row
  of EVERY table, plus the resource behaviour the node states (time scaling
  measured in CPU time, n versus 8n).
- Verify with the target's own verification of the implementation files,
  as the target addendum gives it (only errors in your unit's files outside
  `check/` are yours), and
  `node <workflow>/tools/specgraph.ts --root <project-root> check <unit> --no-tests --allow-unlocked-changes`
  (the constraint checks only: `--no-tests` runs nothing in `check/`, whose
  checks and their names you must not see; failures that concern only
  `check/` files are not yours; do not modify the tool).
- Any process you start that could hang runs with a timeout; before you
  finish, make sure none of your processes is still running.

Final report: files with line counts; what you ran and results; the spec
ambiguities/defects found; any requirement not fully satisfied and why.

Target addendum (read with this brief; it says how, for the unit's target,
and changes neither what you may read nor what you must deliver):

<target-addendum>
