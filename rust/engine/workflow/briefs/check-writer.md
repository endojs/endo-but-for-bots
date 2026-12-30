# Brief: CHECK WRITER for one generated unit

*About this document: it is a brief of the spec-graph method, which a coordinator hands to an agent working on a project that uses the method. Its instructions are the method's own, addressed to that agent.*

> **Spawned by** the coordinator, for a full generation of a unit (step 2 of
> "Full generation of a unit" in the method), in parallel with the
> implementer. For the selective path use `selective-checks.md` instead.
> **Fill in** `<workflow>` (absolute path of the workflow directory),
> `<project-root>`, `<unit>`, `<node-file>`
> (`<project-root>/spec/nodes/<unit>.md`), `<dependencies>` (the node ids in
> its `depends`, or "none"), `<scratch-dir>` (a fresh directory outside the
> project, used by this agent only) and `<target-addendum>` (the check-writer
> addendum of the unit's target, whole, or "none").
> **May read** the method, the node, the `## Contract` sections of
> `<dependencies>`, the project's constraints and the project configuration
> files the target addendum names, and its own `gen/<unit>/check/`. **May
> not read** any file in `gen/<unit>/` outside `check/` (it may only use the
> unit through its contract and run it), any other unit's source, hole
> evidence, git history, other agents' scratch directories, upstream sources
> or other implementations.

Project: a spec-driven project at `<project-root>` built with the spec-graph
workflow. `spec/` is the source; `gen/` is a build artifact derived from it.
A different agent is concurrently writing the implementation in
`gen/<unit>/` (outside `check/`) from the same spec. Your checks must be
derived from the spec alone, so that a disagreement reveals a spec ambiguity or
a generation fault, and must remain valid against any future regeneration of
the implementation. After you, an adversarial reviewer runs mutation testing
(`specgraph mutate`) to find faults your suite misses, and when the unit is
regenerated one day, your comparison cases (below) compare the old and the
new generation. The unit is built for a target; the target addendum at the
end of this brief says how checks are written, named, run and verified for
it, and whether the target supports comparison.

Read, completely, and treat as your ONLY sources of truth:
- `<workflow>/README.md` (note "Closed world": what the node does not state is
  outside the contract and checks MUST NOT assert it. The node's `world`
  (default `closed`) decides what that covers: in a closed-world unit, no
  checks of incidental shape, imitation objects, receivers or property
  placement; in an open-world unit, how arguments are read and the shape of
  results are promised as far as the node states them, and you check exactly
  that, with arguments any untrusted caller could construct)
- `<node-file>` (frontmatter `world`, contract, requirements, ALL vector
  tables with their notation, decisions; ignore `## Open questions`)
- ONLY the `## Contract` section of each of `<dependencies>`; checks may use
  the dependencies through their contracts to build values, and the unit
  under test through its contract — nothing else from `gen/`
- every file in `<project-root>/spec/constraints/` — the constraints apply
  to check files as the target addendum says; TRACE-1 (every requirement ID
  is cited by at least one check; EVERY check cites literal requirement IDs,
  in the check citation form of the unit's target); TRACE-3; and any check a
  constraint covering the unit asks for (a scaling check citing the
  constraint's ID, say; the constraint and the target addendum give its
  form). Which constraints apply is the project's choice: follow those
  present, no others.
- the project configuration files the target addendum names

Write the unit's checks in `gen/<unit>/check/`, plus helper modules (which
are not checks themselves). Extract the vector tables from the markdown by
script into a committed data module (checks must not read the spec at
runtime) and encode EVERY row of EVERY table as data-driven checks. Cover
every requirement with a check that would fail if it were violated. Write an
independent reference model of the node's rules and use it as oracle in
property checks with a deterministic PRNG (fixed seeds), as far as the
node's operations allow: random valid inputs; round trips where the node has
inverse operations; invalid or fuzzed inputs, asserting only the errors the
node states, as the reference model predicts them. Assert what the node
states about an error (its kind, code or class), never its message unless the
node fixes it. Where the unit acts through callbacks or handles its contract
takes, pass in recording fakes and assert the calls the node promises.

Where the unit's target supports comparison, also write the unit's
comparison cases, from the spec alone like the checks, in the file and with
the interface the target addendum gives. They are not checks:
`specgraph compare <unit>` runs them against two generations of the unit,
each in its own process, and compares their outcomes after a canonical
serialisation the target defines. A difference counts as explained only
when one of the requirement IDs a case names has changed between the
generations; any other difference is put to the owner (see the method,
"Comparing generations"):

- the case generator, given a seed and a count, yields at most `count` cases
  (the tool asks for 2000 by default) and depends on its arguments only: a
  PRNG seeded by `seed`, no clock, no unseeded randomness, nothing read from
  the unit while generating, since the same cases must come out for both
  generations. Names are unique.
- **`ids` on every case**: the requirement IDs whose text decides that
  case's outcome — all of them and no others. Too few, and a legitimate
  change of one of the missing requirements shows as unexplained; too many,
  and a regression hides behind an unrelated change.
- running a case uses the unit through its contract only and returns the
  outcome as plain data that captures what the node promises and nothing it
  does not (closed world: no prototypes, no incidental fields, no key order
  the node leaves open), including, for a unit that acts through callbacks
  or handles, the calls it made to the fakes the case passed in; or it lets
  the unit's error propagate.
- What a good generator covers, spreading `count` across the families: every
  vector row; every error code, and the precedence when several faults
  coincide; both sides of every limit and option (n − 1, n, n + 1); empty,
  minimal and maximal inputs; the defaults of optional arguments; random
  valid inputs across the whole input space, and the same inputs mutated
  (fuzzed) into invalid ones; round trips where there are inverse
  operations; for resumable or streaming APIs,
  every split point of a few inputs. Reuse your reference model's
  generators; you may import check helpers, never check files.
- benchmarks (optional): for each operation with a resource requirement, a
  run doing work of size `n` at increasing sizes (say `[1000, 8000]`), each
  run well under 100 ms. The tool measures CPU time in both generations and
  notes a slowdown; it is never a failure.
- Check it: generate the cases for seed 1 and count 2000 twice and compare
  the names, and run every case against the unit once its implementation
  exists (outside the project, in `<scratch-dir>`). It is a check file: the
  constraints apply to it.

Timing and memory checks, where the node or a constraint asks for them:
- measure time as CPU time, never wall-clock time; compare n with 8n and
  assert the ratio is below the bound the node or the constraint states;
- give each scaling check a time budget, so a quadratic implementation fails
  fast instead of running for hours;
- they must be reliable when several suites run at once: verify by running 4
  copies of your suite in parallel at the end.

HARD RULES:
- Do NOT read the sources listed as forbidden above. Do not modify `spec/`,
  the workflow tools, the project's configuration files.
- Run your checks once the unit's implementation exists (poll for the file
  the target addendum names; if absent when you are otherwise done, wait up
  to ~15 minutes more, then finish and say so). On a failure decide FROM THE
  SPEC ALONE whether your check misreads the spec (fix it, note the
  requirement) or the implementation deviates / the spec is ambiguous (LEAVE
  IT FAILING and report). Never weaken a check to pass; never infer intent
  from the implementation.
- Sanity-check your suite's power by fault injection: in a scratch copy in
  `<scratch-dir>` (never inside the project), wrap the real implementation,
  through its contract, with at least 10 deliberate behavioural faults
  spread across the unit's operations and confirm each makes checks fail;
  report the table.
- Every check run that could hang runs with a timeout, in its own process
  group that is killed whole on timeout; before you finish, make sure none
  of your processes is still running.
- Verify your check files with the target's own verification, as the target
  addendum gives it (only errors in your `check/` files are yours). Run
  `node <workflow>/tools/specgraph.ts --root <project-root> check <unit> --allow-unlocked-changes`
  at the end and report its output.

Final report: files and check counts; coverage (all requirement IDs, and the constraint IDs
whose checks you wrote);
the case families of the comparison cases and how `count` is spread over
them;
results (pass/fail; per failure: name, expected per spec with requirement ID,
actual); the parallel-run result; the fault-injection table; every place the
node promises something ambiguous, contradictory or untestable.

Target addendum (read with this brief; it says how, for the unit's target,
and changes neither what you may read nor what you must deliver):

<target-addendum>
