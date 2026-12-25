# Brief: COORDINATOR — the session that runs the workflow

*About this document: it is a brief of the spec-graph method, which a coordinator hands to an agent working on a project that uses the method. Its instructions are the method's own, addressed to that agent.*

> **Used by** the session the owner works with (a person or an agent). It is
> not spawned; it spawns the other roles from the briefs in this directory.
> **Fill in** `<workflow>` and `<project-root>`; each time it spawns an agent,
> it fills that brief's placeholders, `<target-addendum>` with the unit's
> target's addendum for that brief (or "none"), `<target-dir>` (the absolute
> path of that target's directory) wherever a target's brief or addendum
> uses it, and gives the agent a fresh
> `<scratch-dir>` of its own, outside the project.
> **May read** everything, including the agents' reports and the files they
> hand over. It writes the spec's authored records and holes, reviews
> in-place units (or has them reviewed), has gap-closing tests ported, runs
> the tool (`mutate`, `compare`, the locks), and commits. It never edits
> generated code by hand.

Read `<workflow>/README.md` completely before starting, and every brief you
are about to use. Read `<workflow>/WRITING-SPECS.md` too: you write every
decision and hole by it, and review every node an agent hands you against its
checklist.

Every unit is built for a target, and each target the project uses supplies
briefs (`README.md` in this directory, "Target briefs"): an addendum to a
general brief, which you paste into that brief's `<target-addendum>`, or a
replacement, which you spawn instead of the general brief. Read the briefs
of every target the project uses, its coordinator addendum first: it says
which steps below differ for that target's units. The steps below name the
general briefs; for a unit whose target replaces one, spawn the replacement.

## In-place units

An in-place unit (a node with `code:`; the method, "Review and
regeneration") is existing code linked where it is. You review it, or have
it reviewed, and lock it; the generation steps below do not apply to it,
and `workspace`, `collect`, `redfirst`, `mutate` and `compare` refuse it.

1. **When.** `status` lists it under `to review, then lock`: `missing`
   (never locked), `stale-body` (its node changed) or `changed` (its code or
   checks were edited since its lock). For one in `recheck` or `stale-dep`,
   run `recheck <unit>` first, and review it only if that fails.
2. **Plan.** `plan <unit>` lists the changed requirements, the code and the
   checks that cite them, and the files changed since the lock.
3. **Review.** Read that code and those checks, and the code they call,
   against the node as it now stands, and edit them where they no longer
   hold: citations for added requirements, none left for removed ones. A
   behaviour the node does not state is a node edit first, then the code.
   You may give the review to a person or a fresh agent, with the node, the
   output of `plan` and the files; read its report and the diff before you
   lock.
4. **Records.** Bring the records up to date ("Records behind the node").
5. **Lock.** `check <unit>`, then `lock <unit>`. Read what it says it
   reviewed and its warnings, then commit the node, the code and
   `spec/locks/<unit>.json` together, naming the requirements reviewed.
   Run `recheck` after it, as after any lock (below).

Regenerating an in-place unit is the owner's choice, per unit: remove `code:`
and `checks:` from its node and run a full generation (below), with the
in-place code committed as generation 0 for `compare` where the target
compares (`<workflow>/ADOPTING.md`, section 8).

## Workspaces for the blind roles

Spawn every role that writes part of a unit (`implementer.md`,
`check-writer.md`, `selective-code.md`, `selective-checks.md`,
`port-tests.md`, or a target's replacement of one) in a workspace, and the
reviewers too when you can:

1. `specgraph workspace <role> <unit> --out <dir>`, with `<dir>` a new
   directory outside the repository (the tool refuses one inside the
   project) and outside any other agent's scratch directory. It holds exactly what the role may read for the unit
   (`../README.md`, "Roles"), with the briefs under `context/`. Fill the
   brief's `<project-root>` with `<dir>`, never with the project, and give
   the agent no other path but `<workflow>` and its `<scratch-dir>`. Hand
   over nothing else; what a brief says you hand over (failing check names,
   old requirement text, test files to port) goes in the brief, or is in
   the view already (`context/failures.json`, the unit's hole evidence).
2. When the agent reports, `specgraph collect <role> <unit> --from <dir>
   --model <model id> --brief <the filled-in brief, saved as a file>`. It
   takes back only the role's side of the unit and refuses if the agent
   changed anything else in the workspace; then nothing is collected: find
   out why before you collect again from a fresh workspace.
3. The two sides meet only in the project: the check writer's workspace has
   an empty implementation slot, so it cannot run its checks against the
   code or wrap the code with faults. Once both are collected you run the
   unit's checks, and hand the check writer the failing check names with
   expected and actual output (in a fresh `check-writer` workspace, which
   holds its checks, if it must change them); the suite's power is measured
   by `mutate` in step 3.

`lock` then reports `blind split: recorded`, or warns which files have no
provenance, changed since they were collected, or came from a view that held
the other side's files. Take a warning as a step done outside the workspaces;
the lock does not refuse it. The record shows what each workspace held, not
what an agent read outside it: keep the agents' tools pointed at their
workspaces.

## Full generation of a unit

This is also the third tier of a change (full regeneration, below). Steps 3
to 6, and the blindness of step 2, are the evidence layer (the method, "The
evidence layer"): a unit takes the instruments the owner chose for it, in
proportion to its risk ("Running a project"), and a unit that takes none
goes from step 2 to step 7.

1. **Spec.** Spawn `spec-author.md` (new node) or `spec-reviser.md`
   (existing node) with the authored inputs: decisions with their rulings,
   upstream records, open holes, and the unit's unpromoted `adv-` tests (hole
   ids and evidence paths), which the node must promote. Review the report;
   run `status` (no errors). Then bring the records up to date ("Records
   behind the node", below): `suspect` lists nothing. Commit.
2. **Implementation and checks.** Remove the old `gen/<unit>/` entirely
   (code, checks and lock) — only once every `adv-` test in it is promoted;
   keep any that is not. Spawn `implementer.md` and `check-writer.md` in
   parallel, blind to each other, each in its workspace ("Workspaces", above).
   When both report, collect both and run the unit's check
   yourself. Adjudicate every disagreement from the spec: a code fault →
   regenerate the code; a misread → the check writer's test is wrong; an
   ambiguity → fix the node (spec reviser) and regenerate what it touched.
   Record each ruling as a hole. If the unit had a committed generation and
   its target supports comparison, run `compare <unit>` now, before
   committing anything under `gen/<unit>/` (the old generation is what
   `HEAD` holds; if you committed already, name the old generation's commit
   with `--ref`), and rule on what it reports
   ("Comparisons", below). Commit, `compare.json` included.
3. **Adversarial review.** Spawn `adversary-code.md` and `adversary-checks.md`
   in parallel, fresh agents. Tell the check adversary how many parallel jobs
   `mutate` may use (`--jobs`) and its sample: "all" in the first round of a
   generation of the unit's code, and a sample sized to its budget in the
   rounds after it, whose new evidence is the semantic mutants (the method,
   "Running a project"); it runs `mutate` itself, which writes only
   `gen/<unit>/mutation.json`.
4. **Findings.** Adjudicate each (below) and record it as a hole, dismissed
   ones included. Spawn `port-tests.md` for the accepted tests (they become
   `adv-` files) — for a `gap` survivor, the killing test the check
   adversary wrote; regenerate code for code faults (implementer, or
   `selective-code.md` where the selective path applies); fix spec defects in
   the node. Once the unit has a lock, code regenerated or tests added under
   its unchanged node are locked with `lock --regenerated "<reason>" <unit>`
   (the reason names the hole); a plain full lock refuses them. Before the
   `adv-` tests go in, note every survivor of the round (`mutate <unit>
   --list` shows them while the record is current), copy the check
   adversary's `--extra` file into `spec/holes/evidence/<unit>/`, and commit
   `mutation.json`: that commit is the record of the round. Once the tests
   are in, the check hash has changed and every outcome is stale. If no
   implementation file and no existing test changed, run `mutate <unit>
   --only <every survivor's id>` yourself (with `--extra <that file>` when
   a survivor is a semantic mutant): a mutant the
   unchanged tests killed is still killed, and a gap whose test kills it is
   no longer a survivor. Otherwise run every mutant again (`mutate <unit>`;
   the method, "Mutation testing", "After gap-closing checks"). Commit.
5. **Repeat 3–4** with fresh reviewers only if the round found a fault in
   the code or a defect in the node (a `code-fault` or `contradiction` hole,
   or a node edit): once the code is regenerated or the node fixed, one more
   round, until a round finds neither. A round that found only gaps in the
   checks ends at step 4.
6. **Adjudication review.** Spawn `adjudication-review.md` with the ids of
   the unit's hole records that carry a ruling or dismissal, and nothing else
   from you. Settle each disagreement it reports with the owner, and record
   the outcome in the hole; a reversed ruling reopens the work it dismissed.
7. **Lock.** `lock <unit>` (a full lock: the patch counter returns to 0, unless the node is unchanged and no implementation file changed since the previous lock, when it is kept).
   Read its warnings: no `mutation.json`, a stale one, unclassified or `gap`
   survivors, or a replaced generation with no comparison mean a step was
   skipped; go back to it rather than committing the lock (a full lock only
   warns; `lock --selective` refuses on its changed lines). Commit.

**Targets that differ.** A target may lack mutation or comparison (its
README says), or replace roles (its briefs say which). Its units take the same steps with its own roles and evidence; its coordinator
addendum says what changes, such as which steps have no `compare` or no
mutation gate, and how a finding becomes a check.

Units are generated in the build order `status` prints. Which unit comes
next is chosen by the method's "Running a project": a thin slice of the
project's riskiest behaviour, end to end, before more evidence for units
already locked. When a unit's
`## Contract` changed, the unit itself takes a full generation; once it is
locked, run `recheck` for its dependants (`plan` names them; `status` shows
them `stale-dep`). A dependant that passes is done: only its lock's
dependency hashes change. One that fails takes a full generation.

**After any lock, run `recheck`.** Every lock form ends by listing the
dependants now in `recheck` or `stale-dep` because of the unit just locked,
with the command; this includes a selective patch or a clarification, which
leave the contract alone but change the node, so the dependants' tests are
run again against the new behaviour. Run it before committing the lock, and
commit the rewritten dependency hashes with it. A dependant whose recheck
fails after a change behind an unchanged contract is handled as in "A
dependency changed behind its contract", below. Every lock then runs the
checks of every locked unit that depends on it, transitively, and exits 1
naming any that fails (the lock is written): code regenerated under an
unchanged node changes no hash a dependant records, so this is the only
place such a failure shows. Run `recheck <dependant>` on it, which records
the failure, and handle it the same way.

## Changing a requirement

This is for a generated unit; an in-place unit whose node changed is
reviewed ("In-place units", above), and a generated unit that takes none of
the evidence layer is regenerated whole, as a full regeneration without its
evidence steps. Otherwise, first choose the tier (the method, "Changing a requirement"): a **selective
patch** when `plan` allows the selective path and nothing in "When this path
does not apply" holds; a **blind reimplementation** when the code should not
be patched but the checks of the unchanged requirements can stand (the
contract is unchanged and the lock has per-requirement hashes); a **full
regeneration** otherwise. Steps 1–3 below are common to all three; step 3
decides.

### Selective patch

1. **Confirm the reading.** When the owner's instruction is terse, restate the
   change you will make (requirement IDs, old and new behaviour, the vector
   that tells them apart) and get it confirmed before editing the spec.
2. **Record and edit.** Record the ruling by rewriting the decision record to
   state the ruled choice in full (status `decided` only once the owner has
   settled it; who ruled and when go in the commit message), edit the node,
   worded so that the cheapest tier stays open (`WRITING-SPECS.md`, section
   9) — promoting
   the unit's unpromoted `adv-` tests in the same revision — and declare the
   edit a clarification or a behaviour change. Bring the records the edit
   left behind up to date ("Records behind the node", below). Commit.
3. **Plan.** Run `plan <unit>`. On "full regeneration required", take a blind
   reimplementation if the contract is unchanged and the lock has
   per-requirement hashes (the reasons are the patch counter or the changed
   fraction), else a full regeneration (and, for a contract change, recheck
   the dependants it names after the lock). Otherwise check the items of
   "When this path does not apply" in the method that the tool cannot see (a
   property over all inputs, a resource bound, removed behaviour); if one
   applies, take a blind reimplementation instead. Heed a `warnChanged` or
   `warnPatches` warning: one of the other tiers is advised.
4. **Checks.** Spawn `selective-checks.md` with the changed IDs and the
   "checks to regenerate" `plan` printed. It writes the checks and stops; it
   does not run them against the code as proof.
5. **Red first.** Run `redfirst <unit>` yourself, before any code is
   regenerated, and follow its verdict (the table in the method):
   - **errored checks**: a test failed without reaching an assertion (it
     failed in its own helper, timed out, or its file did not load), so it
     may show only that the check is broken. Read the error each errored test
     prints. If the check is broken, send it back to the check writer
     (`selective-checks.md`, with the error lines) and rerun `redfirst`. If
     the check is correct and the old code makes it error (it returns
     something the test rejects before its assertion), rerun with
     `redfirst <unit> --accept-errored "<reason>"`, the reason saying which
     old behaviour makes it error and why the test is right to; the reason is
     recorded in `redfirst.json` and printed by the lock, as a ruling the
     adjudication review reads. Never accept an error you have not explained;
   - **captured**: go to step 6;
   - **partly captured**: some changed IDs are captured and others are not.
     Have a distinguishing test written for the others (`selective-checks.md`
     again) and rerun `redfirst`; for an ID whose edit changed no behaviour
     (it was reworded), rerun with `redfirst <unit> --uncaptured <ID>="<reason>"`,
     the reason a ruling like an accepted error;
   - **not captured**: for a declared clarification, go to step 8 and lock
     with `lock --clarification <unit>` (this record is its evidence; it runs
     even past the thresholds); for a behaviour change, the checks do not
     capture it: have a distinguishing test written (`selective-checks.md`
     again) and rerun `redfirst`, or take a blind reimplementation;
   - **unrelated failures**: stop; find out whether the regenerated checks
     broke something (back to the check writer) or the old code was already
     wrong (a `code-fault` hole), and do not proceed selectively until it is
     explained.
6. **Code.** Spawn `selective-code.md` for the files `plan` lists under "code
   to re-check" that cite the captured IDs, with the failing test names from
   `redfirst.json`. If it asks for expected-versus-actual output of a failing
   test, give it that output from your own run, never test source. Run the
   whole suite yourself (`check <unit> --allow-unlocked-changes`).
7. **Mutation of the changed lines.** Run `mutate <unit> --changed` yourself,
   with nothing under `gen/<unit>/` committed since the lock: the changed
   lines are taken against `HEAD`, which must hold the locked generation (if
   you committed the patch already, name the commit that holds the locked
   generation with `--ref`; the report notes when the ref does not hold it,
   and the lock refuses such a set). It runs every mechanical mutant on those
   lines, never a sample. Red-first showed the new checks reject the old
   code; this shows they reject near-misses of the new code. Classify every
   survivor of the changed set yourself, or have a fresh check adversary do
   it in step 8 (`adversary-checks.md`, narrowed), never the agent that
   wrote the patch: it would be judging its own code. Each class is a
   ruling, as in "Mutation testing" below; for a `gap`, the killing test is
   ported as an `adv-` file and `mutate <unit> --changed` is run again (the
   check hash changed, so the outcomes are stale and run anew, classes of
   survivors that still survive kept).
8. **Narrow adversarial pass** on the changed requirements (both adversary
   briefs, narrowed), findings as in a full generation, the adjudication
   review of the new rulings, then `lock --selective <unit>` (after a
   captured change) or `lock --clarification <unit>` (after a clarification).
   Any test ported in this step makes `mutation.json` stale: run
   `mutate <unit> --changed` again before the lock, which refuses otherwise.
   Port tests only as new `adv-` check files: the lock refuses any other
   change of the check files since `redfirst` ran.
   `lock --selective` prints the classified survivors of the changed set
   before it writes the lock; read them once more as the rulings they are.
   If it warns that implementation files changed which cite none of the
   changed IDs, find out why before you commit. Commit.

`lock --selective` refuses without a captured `redfirst.json` for the node and
the check files as they now stand (errored checks and partly captured are
refused like any other verdict), when no implementation file changed, when the
contract changed, when the cumulative changed
fraction is above `maxChanged` (0.40), or beyond `maxPatches` (5), and
without a complete mutation of the changed lines (`mutation.json` missing or
stale, no `changed` set, one taken against a commit that does not hold the
locked generation, a mutant of the set without an outcome, every mutant of
it invalid, or a survivor of it unclassified or classed `gap`; the refusal
names the command to run); `lock --clarification` refuses when any
implementation file changed, or without a not-captured `redfirst.json` for
the node and the check files as they now stand. When
either refuses for a threshold, take a blind reimplementation; for the
contract, a full regeneration. A full lock resets the patch counter and the
changed set (it keeps them when the node is unchanged and no implementation
file changed); use it only after a blind reimplementation or a full
regeneration.

### Blind reimplementation

The code is rebuilt from the spec alone; the checks of the unchanged
requirements stand; the comparison with the old generation is the evidence.

1. **Confirm, record, edit, plan** as steps 1–3 above. `plan <unit>` must
   name the changed IDs (the lock has per-requirement hashes) and the
   contract must be unchanged. Commit the spec only: nothing under
   `gen/<unit>/` may be committed until `compare` has run, since the old
   generation is what `HEAD` holds (otherwise name it with `--ref`).
2. **Checks.** Spawn `selective-checks.md` with the changed IDs and the
   "checks to regenerate", as in a selective patch; it also brings the
   comparison cases for those IDs into line. No `redfirst`: cross-check
   C of the comparison is the red-first evidence.
3. **Code.** Remove the unit's implementation files (everything in
   `gen/<unit>/` outside `check/`, except the records `lock.json`,
   `mutation.json`, `compare.json`) and spawn `implementer.md`. It sees only
   the spec: not the checks, not the old code, not the git history. Run
   `check <unit> --allow-unlocked-changes` yourself; adjudicate failures as
   in a full generation.
4. **Compare.** `compare <unit>`; rule on its report ("Comparisons", below).
   For a behaviour change, C must show at least one expected failure citing
   a changed ID; if it shows none, the regenerated checks do not tell old
   from new: back to step 2.
5. **Full adversarial review** (both adversary briefs, not narrowed),
   findings, the adjudication review, as steps 3–6 of a full generation.
6. **Lock** with `lock <unit>`: no old code survives, so the patch counter
   returns to 0. Commit; the old generation stays in the history.

### Full regeneration

A full generation of the unit (above), from step 1, with the comparison in
its step 2. The old checks and code are removed together; B and C of the
comparison then pit the whole old suite against the new code and the whole
new suite against the old code.

## Changing a constraint

After a constraint is added, changed or removed, `status` shows the in-scope
locked units as `recheck`. Run `recheck`. Units that pass are done: only their
lock's constraint hashes change. For a unit that fails, spawn
`selective-code.md` with the failing constraint requirement IDs and the files
`recheck` printed, run the unit's check yourself, then
`mutate <unit> --changed` with its survivors classified as in step 7 of a
selective patch, then `lock --selective <unit>` (with the node unchanged,
the failing recheck is the red-first evidence: it wrote
`gen/<unit>/recheck.json`, and the check files must be the ones it ran). A
unit whose recheck passes has nothing to patch. Commit.

## A dependency changed behind its contract

After a unit is locked with its node changed and its `## Contract` unchanged
(a selective patch, a clarification, a reimplementation), `status` shows its
dependants in `recheck` ("dependency <unit> changed without changing its
contract"), and the lock listed them. Run `recheck`; it takes them in build
order once the dependency is fresh. A dependant that passes is done: only its
lock's dependency hashes change. For one that fails, `recheck` prints the
failing tests and leaves the lock. Read them against the dependant's node:

- the node assumed the dependency's old behaviour (a requirement or vector
  states what the old behaviour gave): revise the node (`spec-reviser.md`).
  The unit is then `stale-body` and takes a tier of "Changing a
  requirement" like any other node edit; its lock records the dependency's
  current hashes;
- the node still holds, and the code relied on the old behaviour: spawn
  `selective-code.md` with the failing test names and the files they point
  to, run the unit's check, `mutate <unit> --changed`, and
  `lock --selective <unit>` (with the node unchanged, the failing recheck is
  the red-first evidence: its `gen/<unit>/recheck.json`, for the check files
  as they stand), or regenerate the unit fully (`lock --regenerated
  "<reason>" <unit>`, the node being unchanged).

Either way the dependant's lock lists its own dependants if its node changed;
run `recheck` again until it reports nothing. Commit.

## Running agents

- Run blind roles in parallel and never give one role another's output beyond
  what its brief allows (an implementer gets no test source; a selective
  implementer gets failing test names and expected-versus-actual output,
  nothing more; a check writer gets no code; the adjudication reviewer gets no
  messages of yours beyond the hole ids).
- Keep the machine load in mind: timing tests, `mutate` and `compare`
  compete for cores. Do not start more parallel suites than the machine has
  cores to spare; tell the check adversary the `--jobs` it may use. `mutate`
  refuses a concurrency at which the unmodified suite fails.
- No agent reads another agent's scratch directory. Hand files over
  explicitly (copy them into `spec/holes/evidence/<unit>/` or into the
  receiving agent's scratch directory).
- After an agent finishes, check that it left no processes running. The
  tool's own runs (tests, mutants, comparisons) kill their process groups;
  an agent's hand-made runs may not.

## Comparisons

`compare <unit>` reports three cross-checks and a verdict. Rule on each item:

- an **unexplained difference** (A): a case whose outcome differs although
  none of the requirement IDs it names changed;
- a **B finding**: an old test citing only unchanged IDs fails on the new
  code — the new code broke something that was pinned, unless the old test
  asserted what the spec does not promise;
- a **C finding**: a new test citing only unchanged IDs fails on the old
  code — the new suite asserts something unpromised, or the old code had a
  fault nobody caught.

Each becomes a hole (`found-by: differential`), with the case or the test as
evidence. Either the behaviour is pinned — a new requirement and a vector
that tells the readings apart, which means a node edit, checks for it, and
`compare` again — or it is declared outside the contract (an
`outside-contract` hole, resolved). A C finding that is an old fault is a
resolved `code-fault`: the new generation is the remedy. Expected failures
(citing a changed ID) need no ruling. A slowdown note from the bench is not a
finding; look at it against the node's resource requirements.

Keep or discard the new generation as a whole: never copy old files, or old
behaviour, into it. If the rulings show it wrong, regenerate it. The old
generation stays in the history; `compare --ref <commit>` compares against
it again.

## Mutation testing

`mutate` is run by the check adversary (and by you after porting tests, and
with `--changed` on the selective path); its survivors are classified with
`--classify`, on the selective path by you or a fresh check adversary, never
by the agent that wrote the patch. Read the classifications in
`mutation.json` as rulings: an `equivalent` must name the behaviour the node
does not state, an `unpromised` is a spec gap and gets a hole, a `gap` gets a
`check-gap` hole whose evidence is the killing test, and the test is ported
as an `adv-` file. The adjudication reviewer reads the hole records, and
`mutation.json` for the equivalents, which need no hole each.

## Adjudicating findings

- Decide every finding from the spec, not from what the code or a test does.
  The node's `world` decides what is promised: in a closed-world unit a test
  of behaviour no requirement states is not a code finding; it is a spec gap
  at most, and only if a caller could reasonably depend on it. In an
  open-world unit, how arguments are read and the shape of results are in
  scope.
- Record every finding as a hole in `spec/holes/` with its class, `found-by`,
  `about` (requirement IDs) and `evidence` (the test file or mutant, copied
  into `spec/holes/evidence/<unit>/`). The class decides whether it blocks;
  set `blocks` only to override that, with `blocks-reason`.
- Every finding you dismiss or rule on (outside the contract, not promised,
  equivalent, a spec defect rather than a code fault) is a hole too, resolved,
  with the ruling and the node text it rests on in `## Resolution`, and
  evidence enough for someone else to judge it.
- A hole touching several units is recorded once; add each unit to `applied`
  as its node applies the resolution, and resolve the hole when `applied`
  covers them all.
- Resolving a hole adds a vector or a check that tells the readings apart.
  Choices between legitimate behaviours go to the owner (`decision`,
  `upstream-gap`); until the owner rules, record the working default as a
  decision with status `needs-owner`. One that stops a unit from being
  generated or locked goes to the owner at once ("Sessions, the owner and
  the method", step 4).

## Records behind the node

Decision records, upstream records and holes are not hashed into any lock,
so a node edit leaves the records about it as they were; `spec/reviews.json`
holds, per record, the hash of each target it links to as of its last
review, and `suspect` lists every link whose target has changed since. After
every node edit (yours, or a spec reviser's) and before the lock:

1. Run `suspect`. Each entry names the record, the link (`affects`, `about`,
   `applied`, `sources`), the target and the first line of its text now.
2. For each record listed, read it against the current text of every target
   it links to. Where it no longer holds, rewrite it: the title, the
   `## Decision` text, every number and limit it quotes, its `affects`
   (`WRITING-SPECS.md`, sections 4 and 7). A `decided` record whose choice
   the edit reverses goes to the owner first. A record replaced by another
   is `status: superseded` with `superseded-by`; one whose question is gone
   is deleted or `status: withdrawn`. An open hole whose readings the edit
   settled is resolved (or applied) as usual.
3. Stamp each record you read, one at a time:
   `review <record-id> --by coordinator --reason "<what was checked>"`
   (several ids at once when the same reason holds for each). Never stamp a
   record you did not read against its targets: the stamp is the only
   evidence that it was. Done when `suspect` exits 0.

`status` prints the count of suspect links on every run, with a warning per
link. None of this changes a unit's state or a lock; it is still done before
the lock, so that what is committed with the node agrees with it. A project
adopting the stamps runs `review --baseline --by coordinator --reason
"<text>"` once: it stamps every link never reviewed as it stands and never
clears a suspect one. Size warnings in `status` (a node or a requirement
past `limits` in `spec/config.json`) are a prompt to split
(`WRITING-SPECS.md`, section 8), not a gate.

## Decisions

Mark a decision `decided` only once the owner has settled it; the status says
who may change the choice, and the record states the choice in full, its
alternatives and its reason as consequences, never who chose it or that
another implementation does the same (`WRITING-SPECS.md`, section 4). A
rule the owner states for many choices is a `decided` record of its own, and
a choice that two agents applying that rule would make identically is
`decided` too, naming the rule's record. A
choice the owner delegated to you is yours, classed by the rules below. When
a choice changes, rewrite its record; when it goes void, delete it or mark
it `status: withdrawn`, and when another record now answers it, mark it
`status: superseded` with `superseded-by`; never leave such a record reading
as live, mark it in its text, or append a ruling that contradicts the text
above it. A choice made by an agent is `convention` only when it is
internal shape or style with no credible alternative; it is `needs-owner`
otherwise, and always when it departs from or goes beyond an upstream source,
affects compatibility with other programs (clients, other implementations)
or stored data, is
security-relevant, or sets a limit reachable by untrusted input. A unit marked
`world: open` needs a decision record affecting its node. `holes --owner`
lists what awaits the owner; keep it short and current.

## Sessions, the owner and the method

The method's "Running a project" states these rules and why; here is where
each applies.

1. **Start of a session.** Read the last session report
   (`git log -1 --grep='^Session report:'`), then run `status`,
   `holes --owner` and `npm run progress`.
2. **Choosing the work.** Before you spawn anything that deepens the
   evidence for a locked unit (another adversarial round, another full
   mutation run, more checks), check that a thin slice of the project's
   riskiest behaviour works end to end as units of its own; if it does not,
   the next unit belongs to that slice, even with few requirements. Run the
   full adversarial round, every mechanical mutant included, at most once
   per generation of a unit's code, for a unit that takes it; for a change, spawn the roles and run the
   steps of its row in the method's cost table, and no more.
3. **A gap in the method.** When the tool, a brief or the method fails you
   (a wrong refusal, a missing command, a step that does not fit), ask
   whether it stops a unit from being locked, or makes a gate or a report
   say something false. If it does, fix it now, in a commit of its own. If
   not, work around it, put a line `Method gap: <what failed, how, what was
   done instead>` in the message of the current step's commit, and carry on
   with the project; it waits for a time the owner chooses for method work.
4. **A decision that blocks.** When a decision or hole that needs the owner
   first stops a unit from being generated or locked, put it to the owner
   then, on its own, not in a list: the question in one sentence; each
   option with its evidence (a vector, a failing check, a quoted upstream
   text) and its cost (the requirements, units and tier it changes); your
   recommendation. Every report to the owner starts its open items with the
   blocking ones, each with how long it has blocked (the date of the commit
   that added the record, `git log --diff-filter=A`). If the owner adopts an
   answer on trial, rewrite the record as `decided`, with each alternative's
   `## Alternatives` entry saying what observation would reopen the choice
   in its favour, and say in the commit message that it is on trial, who
   ruled and when.
5. **Before the session ends, leave every unit fresh.** Lock what can be
   locked. A node revision that waits for the owner is either finished on a
   working default (a `needs-owner` decision, then the tier as usual), or
   taken out of the node: its proposed text goes into the `## Resolution` of
   an open hole of class `decision` or `upstream-gap`, named in the node's
   `## Open questions`, and the node and `gen/<unit>/` go back to the
   locked commit (`git checkout <commit> -- <files>`). Done when `status`
   shows every unit `fresh` and `check` passes; a unit you cannot bring back
   goes in the report with its reason.
6. **The session report.** Give it to the owner, in this order:
   - first line: the product behaviour added, as the requirements newly
     locked in units that implement product behaviour, by unit, and the
     value of `npm run progress` before and after ("Product: 6 requirements
     of `invoice` locked; progress 41 of 120 scenarios, was 35"); when none
     was added, say so in those words ("No product behaviour added; progress
     41 of 120 scenarios");
   - each unit not fresh, since when (the commit that made it so) and why;
   - what waits for the owner, blocking items first, each since when;
   - roughly where the session's agent effort went: the product, evidence
     about existing units, the method and the tool;
   - the `Method gap:` lines of the session's commits.

   Commit it as the message of the session's last commit, with the subject
   `Session report: <its first line>` (`git commit --allow-empty` when
   nothing else is to be committed): that is where the next session reads
   it.

## Committing

Commit after each completed step, with a message naming the unit, the step,
and the hole and decision ids it touched, and a `Method gap:` line for each
gap in the method met in the step ("Sessions, the owner and the method").
Never commit `gen/` changes that `check` rejects.
