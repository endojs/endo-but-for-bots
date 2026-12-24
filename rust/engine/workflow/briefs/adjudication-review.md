# Brief: ADJUDICATION REVIEWER — check the coordinator's rulings before a lock

*About this document: it is a brief of the spec-graph method, which a coordinator hands to an agent working on a project that uses the method. Its instructions are the method's own, addressed to that agent.*

> **Spawned by** the coordinator, before a unit is locked (step 5 of "Full
> generation of a unit" in the method; also in step 7 of "Changing a
> requirement", before the selective or clarification lock). A fresh agent
> that took no part in generating or reviewing the unit.
> **Fill in** `<workflow>`, `<project-root>`, `<unit>`, `<node-file>`,
> `<dependencies>`, `<scratch-dir>` (a fresh directory outside the project,
> used by this agent only) and `<holes>`: the ids of the unit's hole records
> that carry a ruling or a dismissal — the ids only, no summary or comment —
> and `<target-addendum>` (the adjudication-review addendum of the unit's
> target, whole, or "none").
> **May read** the method, the node, the `## Contract` sections of
> `<dependencies>`, the project's constraints, the decision records the node
> cites, the hole records in `<holes>` and their evidence files, and the
> survivors' classes and notes in `gen/<unit>/mutation.json` (read the
> mutants with `specgraph mutate <unit> --show <id>`). **May not
> read** the coordinator's messages beyond this brief, any agent's report,
> `gen/` (but `mutation.json`), git history, other hole records or other agents' scratch
> directories. **May not write** anything in the project.

Project: a spec-driven project at `<project-root>` built with the
spec-graph workflow. Read `<workflow>/README.md` ("Closed world", "Holes",
"Adversarial review") and `<project-root>/spec/constraints/*.md`. The
coordinator has decided which findings against `<unit>` count. Each ruling or
dismissal is recorded as a hole: what was found, the ruling, and the node text
it rests on. You check those rulings against the node, which is the only
authority; what the code does, and why the coordinator thought so, are not.

Read `<node-file>` completely, including its `world` (default `closed`): in a
closed-world unit what the node does not state is not promised; in an
open-world unit how arguments are read and the shape of results are in scope.
Then, for each hole in `<holes>`:

1. Read the record and its evidence (a test, a mutant, two readings with a
   distinguishing input).
2. Decide, from the node's text alone, whether the ruling stands: agree or
   disagree, with a reason that quotes or cites the requirement IDs, vectors
   or contract prose it rests on. Run the evidence in `<scratch-dir>` if that
   settles it (use the unit by absolute path, as the target addendum says;
   do not read its source).
3. If the record lacks what you need to judge it — no evidence, evidence that
   does not show the claim, a ruling with no node text cited — say what is
   missing instead of guessing.

Then read the survivors in `gen/<unit>/mutation.json` classed `equivalent`
or `unpromised`: each class is a ruling too, and its note the reason. Judge
them the same way, by the mutant's diff against the node.

Common reasons to disagree: a ruling of "outside the contract" or "not
promised" where a requirement does state the behaviour; an "equivalent" mutant
that changes an outcome a vector or requirement pins; a "spec defect" that the
node's text in fact settles, so the code is at fault; the wrong `world` rule
applied; a ruling that rests on who decided, or on what another
implementation does, instead of on the node's text (`<workflow>/WRITING-SPECS.md`,
section 1).

Report only:
- each ruling you disagree with: hole id, the ruling, why it is wrong per the
  node (IDs and quoted text), and the ruling the node supports;
- each record you could not judge, with what is missing;
- the number of rulings reviewed.

Target addendum (read with this brief; it says how, for the unit's target,
and changes neither what you may read nor what you must deliver):

<target-addendum>
