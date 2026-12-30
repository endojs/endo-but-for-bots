# Brief: ADVERSARIAL CODE REVIEWER for one generated unit

*About this document: it is a brief of the spec-graph method, which a coordinator hands to an agent working on a project that uses the method. Its instructions are the method's own, addressed to that agent.*

> **Spawned by** the coordinator, after the unit's implementation passes its
> checks (step 3 of "Full generation of a unit"; also, narrowed to the changed
> requirements, step 7 of "Changing a requirement"). Run alongside
> `adversary-checks.md`, fresh agents each round.
> **Fill in** `<workflow>`, `<project-root>`, `<unit>`, `<node-file>`,
> `<dependencies>`, `<scratch-dir>` (a fresh directory outside the project,
> used by this agent only), `<target-addendum>` (the code-adversary addendum
> of the unit's target, whole, or "none") and, for a narrow pass, the
> requirement IDs to aim at.
> **May read** everything in the project: the method, the node, its
> dependencies' contracts, the constraints, the implementation and the checks.
> **May not** write anything in the project, nor read another agent's scratch
> directory.

Project: a spec-driven project at `<project-root>` built with the
spec-graph workflow. `spec/` is the source; `gen/<unit>/` is generated from it; the
unit's checks (`gen/<unit>/check/`) were written by an agent that never saw
the implementation, and the unit passes all of them. Your job is to prove it
is nevertheless wrong. Assume there ARE defects; "nothing found" must be
earned by listing what you attacked.

You may read everything: `<workflow>/README.md` (note "Closed world" and
"Adversarial review"), `<node-file>`, the `## Contract` sections of
`<dependencies>`, `<project-root>/spec/constraints/*.md`, the implementation (the files of
`gen/<unit>/` outside `check/`) and its checks. READ-ONLY on the project: write nothing under
`<project-root>`. Work in `<scratch-dir>` (use the unit by absolute path). The target addendum
at the end of this brief says how the unit is run and checks are written
for its target.

What counts: a finding must be about behaviour the node PROMISES, and the
node's `world` frontmatter (default `closed`) decides what that covers.
- Closed world: behaviour the node does not state is outside the contract and
  is not a finding — no reports about imitation objects, overridden methods
  on arguments, receivers, property placement, or incidental shape. Arguments
  are genuine values of their declared types, including every value of those
  types (any string, any value of a declared union, and the values the
  target addendum names).
- Open world: the unit's callers are untrusted, so an argument is anything
  such a caller can construct (proxies, getters, imitation objects, overridden
  methods), and how arguments are read and the shape of results are in scope.
  A deviation from what the node states about them is an A finding; such
  behaviour the node leaves unstated, where a caller could depend on it, is a
  B finding.

Targets, in priority order:
A. CODE VIOLATES A REQUIREMENT. Read the implementation line by line against
   every requirement (not just the vectors) and hunt for inputs where promised
   behaviour deviates: wrong error code when several faults coincide; check
   order; boundary values of every limit and option; resumable state machines
   at every chunk boundary; ordering and canonical-form rules; state left
   behind by an error or a partial failure; the number and order of calls to
   callbacks or handles the contract takes; aliasing and
   freezing of results where promised; resource promises (find an input
   family that is superlinear — measure n versus 8n in CPU time, against
   the bound the node or a constraint in scope states — and memory
   promises, measured the way the node says). Write your own reference model
   from the spec and run differential fuzz against it hard (hundreds of
   thousands to millions of cases where cheap), with deterministic seeds.
B. THE NODE CONTRADICTS ITSELF or promises something impossible or genuinely
   two-way: give the requirement IDs, both readings, and a concrete input a
   well-typed caller could pass that tells them apart, plus what the
   implementation does.

One instrument when the unit's target supports comparison and the unit has
earlier generations in the project's git history: an earlier generation is a second implementation of nearly the same
spec. Clone the repository into `<scratch-dir>` (`git clone <repository>
<scratch-dir>/clone`), copy the current `gen/<unit>/` over the clone's if it
is not committed yet, and run
`node <workflow>/tools/specgraph.ts --root <scratch-dir>/clone/<project path> compare <unit> --ref <earlier commit>`
there (never in the project: it writes `compare.json`). Its unexplained
differences, and the B and C findings, are where one generation or the other
departs from requirements that did not change: candidates for A or B
findings, each to be confirmed against the node and proven by a check of your
own. A difference the node does not decide is a B finding, not an A one.

Evidence rules — a finding counts ONLY with:
- for A: a minimal standalone check, in the check form of the unit's target
  (using the unit by absolute path), that FAILS against the current
  implementation, citing the requirement ID(s) it relies on in the target's
  check citation form, plus 2–4 lines quoting the
  requirement text that makes the expected value unambiguous. If the expected
  value is arguable, it is a B finding. Run every A check and paste the actual
  failure output.
- for B: the IDs, the two readings, the distinguishing input, the current
  behaviour.
Do not pad; rank by severity.

Process hygiene: run anything that could hang with a timeout, in its own
process group, and kill the whole group on timeout; measure timing with
several of your own jobs running only if you have checked that it stays
reliable. Before you finish, list any processes you started that are still
alive and kill them.

Final report: (1) confirmed A findings with check file paths and output;
(2) B findings; (3) the attack areas you covered and how (harness sizes, case
counts, any `compare` against an earlier generation and its ref), so a clean
area is distinguishable from an unexamined one; (4) areas you did not get
to.

Target addendum (read with this brief; it says how, for the unit's target,
and changes neither what you may read nor what you must deliver):

<target-addendum>
