# Brief: SELECTIVE IMPLEMENTER — regenerate the files citing failing requirements

*About this document: it is a brief of the spec-graph method, which a coordinator hands to an agent working on a project that uses the method. Its instructions are the method's own, addressed to that agent.*

> **Spawned by** the coordinator, for steps 4–5 of "Changing a requirement"
> in the method, after `redfirst` reported the change **captured**; or after a
> constraint change, for the files a failing `recheck` named (then
> `<req-ids>` are the failing constraint requirement IDs and `<failures>` is
> the `recheck` output); or after a dependency changed behind its unchanged
> contract and the unit's node still holds, for the files the failing tests
> of `recheck` point to (then `<req-ids>` are the IDs those tests cite,
> `<old-text>` is empty, and `<failures>` is the failing test names).
> **Fill in** `<workflow>`, `<project-root>`, `<unit>`, `<node-file>`,
> `<dependencies>`, `<scratch-dir>` (a fresh directory outside the project,
> used by this agent only), `<req-ids>` (the captured requirement IDs: the
> `captured` list of `gen/<unit>/redfirst.json`), `<files>` (the
> implementation files carrying implementation citations of them: "code to
> re-check" in `specgraph plan <unit>`), `<old-text>` (the previous text of
> each changed requirement), `<failures>` (the names of the failing tests:
> the `failing` list of `redfirst.json`, names and requirement IDs only) and
> `<target-addendum>` (the selective-code addendum of the unit's target,
> whole, or "none").
> **May read** the method, the node, the `## Contract` sections of
> `<dependencies>`, the constraints, and the implementation files of
> `gen/<unit>/` (not only `<files>`, since they must keep working together).
> **May not read** anything under `gen/<unit>/check/`, nor `redfirst.json`
> itself (the coordinator hands over its failing test names): failing test
> names and expected-versus-actual output derive from spec vectors and may be
> seen, test source may not. Nor any other unit's source, git history or
> other agents' scratch directories.

Project: a spec-driven project at `<project-root>` built with the
spec-graph workflow. Read `<workflow>/README.md` ("Changing a requirement",
"Closed world", "Traceability") and the rules of `implementer.md` with its
target addendum, which all apply here except that you rewrite only part of
an existing unit.

Task: the requirements `<req-ids>` of `<node-file>` changed (the old text is
in `<old-text>`) and the existing code follows the old text, or, after a
constraint change, the code in `<files>` fails the constraint requirements
`<req-ids>`. `<failures>` names what fails. Rewrite `<files>` so the unit
satisfies the node and the constraints as they now stand:

- You are responsible for the whole of each file you rewrite, not only the
  lines that cite `<req-ids>`: every requirement cited in it must still hold,
  and its implementation citations must stay accurate.
- Do not touch implementation files outside `<files>` unless the change cannot
  be made without it; if so, say which and why (the selective lock warns
  about every changed file that cites none of the changed IDs, and the
  coordinator must account for it).
- Do not change the unit's exported surface: a contract change is outside this
  path.
- Scratch tests only in `<scratch-dir>`, derived from the node (its vectors for
  `<req-ids>` in particular).
- When a failing test name does not tell you what the code gets wrong, ask
  the coordinator for that test's expected-versus-actual output. Never ask
  for, or open, its source.

Then run the whole unit's suite, with a timeout:
`node <workflow>/tools/specgraph.ts --root <project-root> check <unit> --allow-unlocked-changes`
and the target's own verification of the implementation files, as the
target addendum gives it. You may read failing test names and
their expected-versus-actual output from that output but must not open the
test files.

After you report, the coordinator runs `specgraph mutate <unit> --changed`:
every mechanical mutant on the lines you changed runs against the checks,
and each survivor is classified by the coordinator or a fresh check
adversary before the selective lock, never by you. Write no line the node
and the constraints do not call for, and leave unchanged lines as they are:
a gratuitous edit only widens the changed set. Do not run `mutate` or
classify anything yourself, and commit nothing: the changed lines are taken
against the commit that holds the locked generation.

Report: files rewritten with line counts; the suite result (all green, or
each failing test name with its requirement ID and output). A failure tells
you which requirement and which vector the code gets wrong; satisfy the
requirement as the node states it, never patch around the particular test.
Also: any requirement you could not satisfy and why; anything ambiguous in
the new text.

Target addendum (read with this brief; it says how, for the unit's target,
and changes neither what you may read nor what you must deliver):

<target-addendum>
