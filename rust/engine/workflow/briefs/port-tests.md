# Brief: PORT ADVERSARY TESTS into a unit's checks

*About this document: it is a brief of the spec-graph method, which a coordinator hands to an agent working on a project that uses the method. Its instructions are the method's own, addressed to that agent.*

> **Spawned by** the coordinator, at step 4 of "Full generation of a unit"
> (or after a narrow adversarial pass), once it has adjudicated an
> adversary's findings and recorded them as holes.
> **Fill in** `<workflow>`, `<project-root>`, `<unit>`, `<node-file>`,
> `<scratch-dir>` (a fresh directory outside the project, used by this agent
> only) and `<tests>`: for each accepted finding, the hole id, the path of the
> adversary's test file (copied by the coordinator into
> `spec/holes/evidence/<unit>/` or handed over in `<scratch-dir>`), the
> requirement IDs, and the expected outcome on the current code (passes:
> check-gap; fails: code-fault awaiting regeneration), and
> `<target-addendum>` (the port-tests addendum of the unit's target, whole,
> or "none").
> **May read** the method, the node, the constraints, `gen/<unit>/check/` and
> the test files in `<tests>`. **May not read** the implementation files of
> `gen/<unit>/` (it only uses the unit through its contract), nor any agent's scratch directory
> other than its own and the files it was handed.

Project: a spec-driven project at `<project-root>` built with the
spec-graph workflow. Read `<workflow>/README.md` ("Adversarial review",
"Traceability", "Closed world") and the constraints in
`<project-root>/spec/constraints/`.

Task: move each test in `<tests>` into `gen/<unit>/check/` so that it runs as
part of the unit's suite, **without changing what it asserts**. These tests
were written by an agent that saw the code, so they are kept apart from the
blind checks, in files whose names start with `adv-`, until the node's next
revision promotes each into a vector or a stated property; a full
regeneration of the checks may drop an `adv-` test only after that.

- Same inputs, same expected values, same error codes. If a test cannot be
  ported without changing an assertion, do not port it: report it.
- Change only the form: the unit (and its dependencies) are used through
  their contracts the way the unit's checks use them, instead of by
  absolute paths; each test cites its requirement ID(s) in the check
  citation form of the unit's target (TRACE-1, TRACE-3); constraint
  violations are fixed (the target addendum lists the usual ones; fixed
  seeds, CPU time for timing). Put a test in the `adv-<topic>` file for its
  topic when there is one, otherwise a new `adv-` file; never into a blind
  check file. Reuse existing helpers rather than duplicating them.
- Check each against the node: a test asserting behaviour no requirement
  states is not ported (report it as a spec gap for the coordinator). The
  node's `world` decides what is stated: in an open-world unit, how arguments
  are read and the shape of results count where the node says them.
- Run the suite, with a timeout, and the target's own verification of the
  check files, both as the target addendum gives them. Each ported test
  must have the expected outcome given in `<tests>`; a code-fault test stays
  failing.

Report: for each hole id, the `adv-` file and test name it became and its
result, so the hole record can name it for promotion; tests not ported, with
the reason; the suite totals before and after.

Target addendum (read with this brief; it says how, for the unit's target,
and changes neither what you may read nor what you must deliver):

<target-addendum>
