# Brief: SELECTIVE CHECK WRITER — regenerate the checks for changed requirements

*About this document: it is a brief of the spec-graph method, which a coordinator hands to an agent working on a project that uses the method. Its instructions are the method's own, addressed to that agent.*

> **Spawned by** the coordinator, for step 2 of "Changing a requirement" in
> the method, after the node edit has been made, declared a clarification or
> a behaviour change, and `plan` said "selective path available". Followed by
> the coordinator's `redfirst` run and, if the change is captured, by
> `selective-code.md`. Also step 2 of a blind reimplementation, followed by
> `implementer.md` and the coordinator's `compare` run, whose cross-check C
> (new checks on the old code) takes the place of `redfirst`.
> **Fill in** `<workflow>`, `<project-root>`, `<unit>`, `<node-file>`,
> `<dependencies>`, `<scratch-dir>` (a fresh directory outside the project,
> used by this agent only), `<req-ids>` (the requirement IDs changed, added or
> removed, as `plan` lists them), `<declared-as>` (`clarification` or
> `behaviour change`), `<old-text>` (the previous text of each changed
> requirement and vector), `<plan>` (the output of
> `specgraph plan <unit>`: the checks to regenerate, and whether vector data
> must be re-extracted) and `<target-addendum>` (the selective-checks
> addendum of the unit's target, whole, or "none").
> **May read** the method, the node, the `## Contract` sections of
> `<dependencies>`, the constraints, and the existing `gen/<unit>/check/`.
> **May not read** any file in `gen/<unit>/` outside `check/` (its checks
> use the unit through its contract only), any other unit's source, git history or other
> agents' scratch directories. It does not run the unit's suite.

Project: a spec-driven project at `<project-root>` built with the
spec-graph workflow. Read `<workflow>/README.md` ("Changing a requirement",
"Closed world", "Traceability") and the rules of `check-writer.md` with its
target addendum, which all apply here except that you change only part of an
existing suite and do not run it.

Task: the requirements `<req-ids>` of `<node-file>` changed (declared as
`<declared-as>`; the old text is in `<old-text>`). Bring the checks into line
with the new text, touching only what cites `<req-ids>`:

1. Rewrite the tests `<plan>` lists under "checks to regenerate", and any rule
   in a reference model, generator or vector data module under `check/` that
   encodes the old text. Write new tests for added IDs; remove or rewrite the
   tests of removed ones. Re-extract vector data by script from the node if
   `<plan>` says vector data must be re-extracted. Leave every other test as
   it is. Every test cites the requirement IDs it checks, in the check
   citation form of the unit's target: the red-first run decides by those
   citations which changed IDs a failing test captures, so a test of a
   changed requirement must cite that requirement. Where the unit's target
   supports comparison, bring the comparison cases (see `check-writer.md`)
   in line too: cases for added IDs, `ids` that name the changed
   requirements wherever they decide an outcome.
   A test must fail by an assertion (what the unit's target counts as an
   assertion failure; the target addendum says), never by its own helpers
   or set-up failing: the red-first run counts only assertion
   failures as capturing a change, and reports a test that fails any other
   way, times out or does not load as **errored** (the check may be broken),
   which stops the selective path until it is fixed or explained. Where code
   that follows the old text makes a correct test fail before its assertion,
   say so in your report, with the reason, so the coordinator can accept it.
2. For a behaviour change, make sure at least one test tells old from new: it
   passes only under the new text. Use the vector the edit came with. Then
   pin the new text, not only the difference: once the code is rewritten,
   every mechanical mutant on its changed lines is run against these checks
   (`mutate <unit> --changed`), and a survivor there blocks the selective
   lock until it is ruled on. Test the boundaries and the error cases the
   changed requirements state, so that a near-miss of the new behaviour
   fails as surely as the old behaviour does.
3. Verify the check files with the target's own verification, as the
   target addendum gives it (only errors in `check/` are yours).

Then stop. Do not run the suite against the implementation, to prove a
failure or for any other reason: the coordinator runs the regenerated checks
against the old code with `specgraph redfirst <unit>`, which records the
evidence. Your test helpers in `<scratch-dir>` may exercise vectors taken
from the node, never the unit.

Report, for the coordinator's `redfirst` run:
- the tests and helpers changed, added or removed, with the requirement IDs
  they cite;
- which tests you expect to fail on code that follows the old text, and why,
  per the new text;
- for a behaviour change where no test can tell old from new: why, and what
  would be needed;
- anything in the new text that is ambiguous or contradicts other
  requirements.

Target addendum (read with this brief; it says how, for the unit's target,
and changes neither what you may read nor what you must deliver):

<target-addendum>
