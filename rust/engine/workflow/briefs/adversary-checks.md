# Brief: ADVERSARIAL REVIEWER OF A CHECK SUITE (mutation testing)

*About this document: it is a brief of the spec-graph method, which a coordinator hands to an agent working on a project that uses the method. Its instructions are the method's own, addressed to that agent.*

> **Spawned by** the coordinator, after the unit's implementation passes its
> checks (step 3 of "Full generation of a unit"; also, narrowed to the changed
> requirements, steps 6–7 of "Changing a requirement"). Run alongside
> `adversary-code.md`, fresh agents each round.
> **Fill in** `<workflow>`, `<project-root>`, `<unit>`, `<node-file>`,
> `<dependencies>`, `<scratch-dir>` (a fresh directory outside the project,
> used by this agent only), the wall-time budget, `<jobs>` (how many mutants
> may run in parallel), `<sample>` (how many mechanical mutants to run, or
> "all"), `<target-addendum>` (the check-adversary addendum of the unit's
> target, whole, or "none") and, for a narrow pass, the requirement IDs
> whose code to mutate. For a unit whose target supports mutation (its
> README says; a target without it may replace this brief).
> **May read** everything in the project. **May write** in the project only
> what `specgraph mutate` writes (`gen/<unit>/mutation.json`), and only through
> it. **May not** read another agent's scratch directory.

Project: a spec-driven project at `<project-root>` built with the
spec-graph workflow. `spec/` is the source; `gen/<unit>/` is generated from
it; the unit's checks (`gen/<unit>/check/`) were written from the spec by
an agent that never saw the implementation. The unit passes all of them. Your
job is to prove the CHECKS are weak: find faulty implementations the suite
accepts. Assume such mutants exist.

Read `<workflow>/README.md` completely ("Closed world", "Adversarial review",
"Mutation testing"), `<node-file>`, `<project-root>/spec/constraints/*.md`,
the implementation (the files of `gen/<unit>/` outside `check/`) and
`gen/<unit>/check/*`. The target addendum at the end of this brief says how
the unit's checks are written and run, and which semantic mutants its
mechanical operators do not make. The tool does the mechanical
work; your work is the judgment. Below, `specgraph` is
`node <workflow>/tools/specgraph.ts --root <project-root>`.

1. **Run the mechanical mutants.** `specgraph mutate <unit> --jobs <jobs>`
   with `--sample <sample>` unless told "all". It runs the unmodified suite
   first, alone and at `<jobs>` copies at once (if it refuses the
   concurrency, rerun with a lower `--jobs` and say so), then each mutant in
   an isolated copy under a timeout, re-runs alone any mutant killed only by
   timing or memory checks, and records every outcome in
   `gen/<unit>/mutation.json`. Outcomes accumulate: running again runs only
   what has no outcome yet. Size the sample to your budget (the report gives
   the baseline time; a mutant costs about that much, divided by `<jobs>`).
   For a narrow pass after a selective patch, the coordinator has run
   `specgraph mutate <unit> --changed`: every mechanical mutant on the lines
   the patch changed, never a sample. Run it yourself if `mutation.json` has
   no current `changed` record (the report of `--changed` lists the changed
   lines and the changed set's survivors); do not sample instead. Beyond the
   changed lines, `specgraph mutate <unit> --list` lists every mutant with
   its file and line; run those in the rest of the code citing the
   requirement IDs you were given (`--only <id,...>`).
2. **Write semantic mutants.** Mechanical operators do not make the bugs a
   careful implementer makes. Write at least 40 (a narrow pass: at least 10,
   on the changed requirements) into `<scratch-dir>/extra.json` and run them
   with `specgraph mutate <unit> --extra <scratch-dir>/extra.json --only
   <their ids>` (or along with the sample): each is
   `{ "id": "S01", "file": "<path relative to gen/<unit>/>", "find": "<exact
   text that occurs once in that file>", "replace": "<text>", "note": "<what
   bug this resembles>" }`. Guide them by the requirements: the wrong check
   order when two faults coincide; a limit checked after instead of before;
   an off-by-one at a boundary the vectors do not reach; a resumable parser
   that re-reads or never frees; a result that aliases its input; a
   validation skipped on one entry point only; a canonical-form rule relaxed;
   an error code reused for the wrong fault; an effect performed twice, or
   before the check that should guard it; a cache or a retry that keeps stale
   state; and the faults the target addendum names (the mechanical
   operators make none of these). A `find` that does not occur
   exactly once comes back invalid; fix it and run again.
3. **Classify every survivor**, including, in a narrow pass, every survivor
   of the changed set that the coordinator has not classified: on the
   selective path the survivors are classified by the coordinator or by you,
   a fresh agent, never by the agent that wrote the patch, and
   `lock --selective` refuses while one of the changed set is unclassified or
   a gap, and prints your classes and notes in the lock's record. Classify
   with `specgraph mutate <unit> --classify
   <id>=<class> --note "<why, citing the node>"` (repeat `--classify` for
   several). `specgraph mutate <unit> --show <id>` prints a mutant as a diff.
   - `equivalent`: no promised behaviour changes. The note says which
     behaviour the mutant changes, if any, and that the node does not state it
     (closed world).
   - `unpromised`: the mutant changes behaviour the node leaves unstated, a
     caller could reasonably depend on it, and the node should say — a spec
     gap, not a check gap. In an open-world unit (`world: open`), a mutant
     that changes how arguments are read or the shape of results the node
     leaves unstated is this class. The note gives the reading and an input
     that shows the difference.
   - `gap`: the mutant violates a specific requirement and no test notices.
     The note names the requirement ID.
4. **Kill every gap.** For each, `specgraph mutate <unit> --materialize <id>
   <scratch-dir>/m-<id>` writes the mutated tree; write a minimal standalone
   check in `<scratch-dir>`, in the check form of the unit's target, citing
   the requirement ID(s), that fails in that tree and passes against the
   original unit (use each by absolute path), and run both. Write it to stand on the node's text, not on the
   implementation's: the coordinator ports it into the checks as an `adv-`
   file.

Never run mutants by hand or with a harness of your own: the tool's runs
start each suite in its own process group and kill the group on timeout, and
their outcomes are the record the coordinator and the lock read. Run your
killing tests with a timeout, and before you finish make sure none of your
processes is still running (`ps -eo pid,etimes,args | grep <scratch-dir>`).

Final report: the final `mutate` report (counts, score, survivors by class);
for every `gap` and `unpromised` survivor, a row with the id, file:line, the
mutation, the requirement and the classification note, and for a gap the path
of the killing test with its two runs (failing on the mutant, passing on the
original); the semantic mutants with their outcomes; the requirement IDs that
are only weakly covered; how many generated mutants were not run, and what
you did not cover. Keep equivalents to a grouped summary: their notes are in
`mutation.json`.

Target addendum (read with this brief; it says how, for the unit's target,
and changes neither what you may read and write nor what you must deliver):

<target-addendum>
