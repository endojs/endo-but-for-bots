# Adopting spec-graph driven development

*About this document: it is written for the agents, and the people directing them, who use the spec-graph method. Its instructions are the method's own, addressed to a reader who has chosen to follow it.*

How to add the method to a repository, empty or with existing code. Written
for an agent with a shell in that repository; a person can follow it too.
Follow the sections in order. Where it says **Ask the owner**, stop and ask
the person who owns the repository instead of guessing. This page sequences
the steps; each concept is explained once, in the reference.

The [workflow reference](README.md) describes the method and its commands.
For this repository's existing graph, start with the [specification guide](../spec/README.md).

## 1. What it is

Documentation-driven development, in one loop (the README, "The core loop"):

1. **The spec is a graph of items people edit**: requirements, grouped in
   behaviour nodes, one node per unit of code; constraints; decisions;
   upstream records; holes.
2. **Code cites the requirements it exists for**, and so do its checks,
   where there are any. A lock records what the code was last reviewed or
   generated against.
3. **When a spec item changes, the tool follows the links and flags the code
   that cites it** (`status`, `plan`).
4. **The flag is cleared by review** (read or edit the code against the
   changed spec, then `lock`) **or by regeneration** (agents rewrite the code
   from the spec, then `lock`).

Existing code joins the loop where it is, as an **in-place unit**: its node
names its files, the code gains citations, and a review clears its flags.
New code can instead be a **generated unit**, written by agents from its
node into `gen/<id>/`. An in-place unit can be regenerated later, one unit at
a time (section 8). See the [writing guide](WRITING-SPECS.md) for requirements and decisions.

Everything else is downstream of the loop, and most of it is optional: an
**evidence layer** (blind generation, adversarial review, mutation testing,
comparison of generations, red-first evidence for patches) that a project
adds to a generated unit in proportion to what a fault in it would cost
(section 9; the README, "The evidence layer").

**Cost.** The loop costs a node per unit, citations in its code, and a
review per spec change that touches the unit. The evidence layer costs
agent runs and machine time per unit (figures in section 12).

**Not suited to** behaviour that cannot be stated as testable requirements
(UI layout, prototypes), or behaviour no available target can express
(section 3). Generated units suit a core of the program; in a service, a
command-line tool or a data pipeline the entry point, the framework and the
drivers stay hand-written around them, and they can be in-place units.

## 2. Run the local tool

Run the checked-in source with Node 22.18 or later and git.
The command for the existing specification graph runs from the repository root.

```sh
rust/engine/spec/specgraph doctor
```

The core loads Node's built-in modules and the targets named in the graph's configuration.
To typecheck and test changes to the workflow, install its development dependencies and run its
package scripts.

```sh
npm --prefix rust/engine/workflow install --ignore-scripts --no-package-lock --no-audit --no-fund
npm --prefix rust/engine/workflow run typecheck
npm --prefix rust/engine/workflow test
```

The examples below use `workflow/` relative to their example repository root.
Substitute `rust/engine/workflow/` when running the tool directly from this repository's root.

## 3. Choose a target

A target defines its units' code and checks, citation syntax, constraints and optional
capabilities, including support for in-place units.
The [Rust target](../targets/rust/README.md) is configured for the existing specification graph.
The [text target](examples/text-target/README.md) is a small example for experimenting with
the workflow in a separate graph.

A project may use several targets, with each unit selecting one through its node.
To add a target module, implement the interface in [target-api.ts](tools/target-api.ts), then
declare its path in the graph's `spec/config.json`.
The [target guide](WRITING-TARGETS.md) describes the interface and walks through the example.

## 4. Set up the spec graph

The **spec root** (`--root`) holds `spec/` and `gen/` (README, "Project
layout"). Use the repository root (`.`) in a new repository, and a
subdirectory such as `specgraph` in an existing one, so that what a target
sets up at the spec root (a configuration file that covers everything below
it, for example) leaves existing code alone. In-place code stays where it is,
anywhere in the repository; nodes name it by paths relative to the spec root.

First, for each target chosen in section 3, read its `ADOPTING.md`
(`targets/<name>/ADOPTING.md`), section "Setup", and install what it says
must be there before `init`: the packages a target loads, for one (`init`
loads every target it is given and refuses one that does not load). Then,
from the repository root, name each target with the path of its module, and
the default target (that of every node without `target:` and of every
constraint without `targets:`, the protocol's `traceability` among them):

```sh
ROOT=.        # in an existing repository: ROOT=specgraph
npm init -y   # only if there is no package.json yet
node workflow/tools/specgraph.ts --root $ROOT init --target <name>=targets/<name>/target.ts --default <name>
```

With several targets, repeat `--target` (`--target <a>=targets/<a>/target.ts
--target <b>=targets/<b>/target.ts`) and make the default the target most
nodes use; a node of another target names it with `target:`. The example
target is `--target text=workflow/examples/text-target/target.ts`. Each path
is relative to the directory `init` runs in; `init` writes it into
`spec/config.json` relative to the spec root. `init` prints each thing it
did, a `note:` for each thing left to you (a target's download, a choice
for the owner), and ends with `status`. A new graph should report an empty
`spec/nodes/` and list `traceability` plus each target's constraint library.
Follow the setup notes and run:

```sh
npm run spec -- doctor
```

Done when it ends `doctor: all checks passed`. `doctor` checks what is most
often wrong (the Node version, git and the repository, `spec/config.json`
and each target module's loading, a default target where one is needed,
each target's own requirements, constraint files that name a target the
config does not configure) and prints one line each, `FAIL` with the cause,
`note` for a constraint copy that differs from its library; it exits 1 if a
check fails. Run it again whenever something does not work.

`init` can be run again: it changes nothing that is already as it would
make it, and says so (`init: nothing to do`). Run without `--target` it
redoes the setup of the targets `spec/config.json` names; with a new
`--target` it adds that target. It never overwrites a file that exists and
differs (a constraint you narrowed, a configuration file of your own): it
reports it as `kept` and leaves it. Every command is then
`npm run spec -- <command>` (`npm run spec -- -h` lists them, those of the
configured targets included).

**What `init` does**, for a layout it does not cover (run these by hand, or
fix what it reported as `kept`):

1. Creates `$ROOT/spec/nodes`, `$ROOT/spec/constraints`, `$ROOT/spec/decisions`
   and `$ROOT/gen`.
2. Copies the protocol's constraint, `workflow/constraints/traceability.md`,
   and every file of each target's constraint library
   (`targets/<name>/constraints/*.md`) into `$ROOT/spec/constraints/`.
3. Writes `$ROOT/spec/config.json`, keeping any other key it has: under
   `"targets"`, each target's name and the path of its module relative to
   the spec root, and `"defaultTarget"` (README, "Targets").
4. Adds the `spec` script to the nearest `package.json` above the directory
   it runs in, if it has none:
   `npm pkg set scripts.spec="node workflow/tools/specgraph.ts --root $ROOT"`
   (the paths relative to that `package.json`). Without a `package.json` it
   adds none, and says so.
5. Appends `node_modules/` and `.upstream/` to the repository's
   `.gitignore`, if absent.
6. Runs each target's own setup: files it writes at the spec root, lines it
   adds to `.gitignore`, and notes. Each target's `ADOPTING.md`, "Setup",
   says what that is for it, with the commands that do the same by hand.

```sh
mkdir -p $ROOT/spec/nodes $ROOT/spec/constraints $ROOT/spec/decisions $ROOT/gen
cp workflow/constraints/traceability.md targets/<name>/constraints/*.md $ROOT/spec/constraints/
printf '{ "targets": { "<name>": "%s" }, "defaultTarget": "<name>" }\n' "<module path from the spec root>" > $ROOT/spec/config.json
npm pkg set scripts.spec="node workflow/tools/specgraph.ts --root $ROOT"
printf 'node_modules/\n.upstream/\n' >> .gitignore
```

With `ROOT=.` the module path is `targets/<name>/target.ts`; with
`ROOT=specgraph` it is `../targets/<name>/target.ts`.

**Constraints.** [`traceability`](constraints/traceability.md)
is the protocol's own, and the loop rests on it: every requirement is cited
by the code (or by a citation saying why no code is needed) and, where the
unit has checks, by a check, and no citation names an ID that does not
exist. The other constraints come from each target's library
(`targets/<name>/constraints/`). One whose `scope` is `all` applies to
generated units only; it applies to an in-place unit when its `scope` names
the unit (README, "Behaviour node format"). The target's `ADOPTING.md` says
which constraints the target rests on and which are choices to **ask the
owner** about. Narrowing one (`scope:`) or deleting it is the owner's call;
keep the requirement IDs.

**External documents**, if the project has any (a standard, an API
reference, a design note in a git repository), are pinned in
`$ROOT/spec/sources.json` and fetched with
`npm run spec -- fetch-upstream` (README, "Authored nodes"). Without them
there are no upstream records; decisions alone carry the owner's choices.

## 5. The first unit

There are two paths, and they share every step but one: an **in-place
unit** links existing code where it is (step 5.3), and a **generated unit**
is written from its node into `gen/<id>/` (step 5.4). In an existing
repository, start in place.

The smallest useful start is steps 5.1, 5.2, 5.3, 5.5 and 5.6 for one
in-place unit, with no evidence layer: one node, citations, a lock, and
`status` flagging the code after a spec edit. The illustrations follow one
existing module, `src/pricing.ts`, and its tests through them, with the
`ts` target and the spec root at `specgraph`; the output is the tool's.

**5.1 Choose the unit.** **Ask the owner.** In an existing repository: a
module whose behaviour matters and changes, with a narrow surface, ideally
with tests. In a new one: a unit with no
dependencies and a contract of a few declarations. Either way, prefer one
on the way to the project's riskiest behaviour (the one whose fault would
cost most), so that the units after it complete a thin slice of that
behaviour (README, "Running a project").

**5.2 Write its node** (`spec/nodes/<id>.md`; README, "Behaviour node
format"), by the writing guide and its checklist, or have a spec author
write it (`briefs/spec-author.md`). For new code, the node states what the
owner asked for; record the purpose, stated as behaviour, in a decision
record with status `decided` (README, "Authored nodes"). For existing code,
the code and its tests are evidence, not specification: each requirement
states the behaviour in full, and behaviour the code shows only by accident,
which a caller could still depend on, becomes a `needs-owner` decision
(writing guide, section 5). Show the owner the list
`npm run spec -- holes --owner` prints. Then:

```sh
npm run spec -- status
```

Done when it prints no error and lists the unit as `missing`. The node of
the illustrated module, with the `code:` and `checks:` of step 5.3, and the
unit as `status` shows it:

Illustration (target `ts`):

````
---
id: pricing
kind: behaviour
depends: []
upstream: []
prefix: PRICE
code: [../src/pricing.ts]
checks: [../test/pricing.test.ts]
---
# Pricing

Computes the total of an order, in cents, from its lines and a tax rate.

## Contract
```ts
export interface Line { readonly sku: string; readonly cents: number; readonly qty: number }
export function total(lines: readonly Line[], taxRate: number): number;
```
`total` throws a `RangeError` when `taxRate` is negative.

## Requirements
- **PRICE-TOTAL-1** `total(lines, taxRate)` returns the subtotal, the sum of
  `cents × qty` over `lines`, plus the tax.
- **PRICE-TAX-1** The tax is the subtotal times `taxRate`, rounded to the
  nearest cent, a half cent rounded up.
- **PRICE-RATE-1** A negative `taxRate` throws a `RangeError`.

## Vectors
| lines (cents × qty) | taxRate | total | IDs |
|---|---|---|---|
| 250 × 2 | 0.1 | 550 | PRICE-TOTAL-1, PRICE-TAX-1 |
| (none) | -1 | RangeError | PRICE-RATE-1 |

## Decisions
None.

## Open questions
None.
````

Illustration (target `ts`):

```
  UNIT     STATUS      DETAIL
  pricing  missing     no spec/locks/pricing.json: not reviewed and locked yet
                       note: in place: code ../src/pricing.ts; checks ../test/pricing.test.ts
...
to review, then lock (in-place units; plan <id> lists what changed): pricing
```

**5.3 In place: name the code and cite the requirements.** Add `code:` to
the node, listing the unit's files or directories by paths relative to the
spec root (`..` is allowed, inside the repository, outside `gen/`). Then
add a citation of each requirement on the code that exists because of it,
in the target's form, and a none-citation for a requirement that needs no
code of its own (README, "Traceability"). Existing tests may be linked as
the unit's checks, `checks:`, when they run as the target runs checks. Each
test name then starts with the requirement IDs it checks, in the target's
form, and every requirement must be cited by at least one test, or `check`
fails: write the missing tests, or leave `checks:` out until they exist. A
unit without `checks:` has no checks, and that rule does not apply to it.
The target's `ADOPTING.md` says what it reads in place. `check` lists every citation still missing:

```sh
npm run spec -- check <id>
```

Done when it ends `check: 1 unit(s), 0 failed`.

Before the citations, `check` names each one missing; then the citations
are added, and it passes.

Illustration (target `ts`):

```
check pricing (in place)  FAILED
  FAIL   TRACE-1   traceability   test names
           spec/nodes/pricing.md:22  no test name in the in-place unit's checks (../test/pricing.test.ts) cites PRICE-TOTAL-1
...
  FAIL   TRACE-2   traceability   // req: and // req-none: comments
           spec/nodes/pricing.md:22  no // req: PRICE-TOTAL-1 and no // req-none: PRICE-TOTAL-1 in the in-place unit's code (../src/pricing.ts)
...
  pass   tests     node --test    2/2 passed, 0 failed
  warning: ../test/pricing.test.ts:5: test name does not start with a requirement ID: 'sums lines and adds tax'
```

Illustration (target `ts`):

```ts
// src/pricing.ts
export function total(lines: readonly Line[], taxRate: number): number {
  // req: PRICE-RATE-1
  if (taxRate < 0) throw new RangeError('negative tax rate');
  // req: PRICE-TOTAL-1
  let sum = 0;
  for (const l of lines) sum += l.cents * l.qty;
  // req: PRICE-TAX-1
  return sum + Math.round(sum * taxRate);
}
// test/pricing.test.ts: each test name starts with the IDs it checks
test('PRICE-TOTAL-1, PRICE-TAX-1: sums lines and adds tax', () => { /* ... */ });
test('PRICE-RATE-1: rejects a negative rate', () => { /* ... */ });
```

Illustration (target `ts`):

```
check pricing (in place)  OK
  pass   TRACE-1   traceability   test names
  pass   TRACE-2   traceability   // req: and // req-none: comments
  pass   TRACE-3   traceability   cited IDs exist
  pass   tests     node --test    2/2 passed, 0 failed
check: 1 unit(s), 0 failed
```

**5.4 Generated: generate the unit.** The node has no `code:`. An
implementer and a check writer (`briefs/implementer.md`,
`briefs/check-writer.md`, each with the unit's target's addition,
`targets/<name>/briefs/<role>.md`) write the unit's code and checks from the
node into `gen/<id>/`, each from a brief with its placeholders filled in
(absolute paths) and a scratch directory of its own outside the repository.
Read the coordinator brief (`briefs/coordinator.md`) and the unit's
target's `README.md` and `ADOPTING.md` first. Whether the two are kept blind
to each other, and which other evidence the unit takes, is section 9; if
you cannot start agents, read section 11. Then `npm run spec -- check <id>`.
Done when it ends `check: 1 unit(s), 0 failed`.

**5.5 Lock.**

```sh
npm run spec -- lock <id>
npm run spec -- status
```

Done when `status` shows the unit `fresh`. The lock of an in-place unit is
`spec/locks/<id>.json`, and it prints what its review covered; the lock of
a generated unit is `gen/<id>/lock.json`, and it warns about each kind of
evidence the unit did not take (blind split, mutation testing), which is
expected for a unit that does not take it. Commit.

Illustration (target `ts`):

```
reviewed: first lock: every requirement (3): PRICE-RATE-1, PRICE-TAX-1, PRICE-TOTAL-1
locked pricing in place: spec/locks/pricing.json (2 files, 2 tests passed)
```

**5.6 See the loop work.** Edit a requirement of the node, then run
`status` and `plan`:

```sh
npm run spec -- status
npm run spec -- plan <id>
```

Done when `status` shows the unit `stale-body` with the changed
requirement, and `plan` lists the code and checks that cite it. Review that
code against the new text, edit it, `check`, `lock`: the unit is `fresh`
again (section 6 is this loop in full). An edit of the in-place code alone
shows as `changed` (`code changed since review`) until the next lock.

In the illustration, `PRICE-TAX-1` now reads "rounded down to a whole
cent", with a vector that tells the readings apart:

Illustration (target `ts`):

```
  UNIT     STATUS      DETAIL
  pricing  stale-body  node changed since lock: requirements changed PRICE-TAX-1; sections changed: vectors; needs review or regeneration
                       note: in place: code ../src/pricing.ts; checks ../test/pricing.test.ts
```

Illustration (target `ts`):

```
plan pricing (in place): stale-body, needs review or regeneration
  requirements changed: PRICE-TAX-1
  requirements added:   -
  requirements removed: -
  sections changed:     vectors
  checks citing them (1):
    ../test/pricing.test.ts:5  PRICE-TOTAL-1, PRICE-TAX-1: sums lines and adds tax
  code citing them (1):
    ../src/pricing.ts:9  req: PRICE-TAX-1
  the ## Vectors section changed: review the checks that use the vectors
verdict: review the code citing these requirements, then lock
next: review the code and checks above against the node as it now stands, and edit them where they no longer hold; then: lock pricing. To regenerate the unit instead, remove 'code' and 'checks' from its node and run a full generation into gen/pricing/
```

After the review (the rounding changed in the code, a test added for the new
vector), the lock:

Illustration (target `ts`):

```
reviewed: requirements changed PRICE-TAX-1; sections changed: vectors
reviewed: code changed since the previous lock: ../src/pricing.ts (modified), ../test/pricing.test.ts (modified)
locked pricing in place: spec/locks/pricing.json (2 files, 3 tests passed)
```

## 6. Changing the spec

A change starts as a node edit, after restating the owner's instruction and
getting it confirmed (section 10). Word it so that it changes only the
requirements the change needs, which keeps the code to review small and,
for a generated unit, the cheapest tier open, and rewrite the decision records it settles (writing guide, sections 4
and 9). Then:

```sh
npm run spec -- status
npm run spec -- plan <id>
npm run spec -- suspect
```

`status` shows the unit `stale-body` with the changed requirement IDs, and
`plan` lists the code and checks that cite them. `suspect` lists each
decision, upstream record or open hole whose target changed since the
record was last reviewed (exit 3), with the target's text now: read each
against that text, rewrite it where it no longer holds (or mark it
`superseded` or `withdrawn`: writing guide, section 7), and stamp it with
`npm run spec -- review <record-id> --by coordinator --reason "<what was checked>"`.
Done when `suspect` exits 0; every lock also warns about each such record
linked to the unit. In a project that has records but no
`spec/reviews.json`, run once
`npm run spec -- review --baseline --by coordinator --reason "adopting review stamps"`
first (README, "Authored nodes").

Then clear the flag:

- **An in-place unit**: review the code and checks `plan` lists against the
  node as it now stands, edit them where they no longer hold, then
  `npm run spec -- check <id>` and `npm run spec -- lock <id>` (README,
  "Review and regeneration").
- **A generated unit without the evidence layer**: regenerate it whole
  (section 5.4) and `npm run spec -- lock <id>`.
- **A generated unit with the evidence layer**: the tier `plan`'s verdict
  and the README, "Changing a requirement", allow (section 9).

After every lock, run `npm run spec -- recheck`. Done when the units that
depend on this one are `fresh` again. Every lock also runs the checks of
the locked units that depend on it; when one fails it exits 1 and names it
(the lock is written): handle that unit like one whose recheck failed
(README, "Graph").

## 7. An existing project, unit by unit

From the first unit on, the loop runs on every change to the code it
covers: an edit of an in-place unit's code shows as `changed` until a
review and a lock, and a spec edit flags the code that cites it. Run
`npm run spec -- check` where the project's own tests run (its CI, for
one): it fails on missing citations and failing checks, and notes in-place
code changed since its lock without failing. `npm run spec -- status` lists
the units waiting for a review or a regeneration; it does not fail on them.

- **The next units.** Take the modules on the way to the riskiest behaviour
  first, then those that change most. Each is section 5 again. Nothing
  requires the whole repository to be covered: code no node names stays as
  it is, outside the loop.
- **Dependencies.** A unit that uses another unit names it in `depends` and
  uses it through its `## Contract` (README, "Graph"); a contract change
  flags the dependants. Code no node names can be used by an in-place unit
  freely, but then a change there flags nothing: give it a node when that
  matters.
- **Constraints.** A library constraint whose `scope` is `all` does not
  apply to in-place units; to hold one of them to it (a typing rule, say),
  name it in the constraint's `scope` and fix what `check` reports.
- **Tests that span units.** A file is in the code or checks of one unit at
  most (a graph error otherwise). A test file that checks several units is
  split by unit, or stays outside every unit and runs as the project runs
  it.
- **Reviews in daily work.** A change that touches in-place code is
  reviewed against the node and locked with the change, in the same commit:
  `plan <id>` lists what to read, and the lock records what was reviewed.
  A change of behaviour edits the node first.

## 8. Regenerating existing code

An in-place unit is turned into a generated one when the owner wants it
rebuilt from its spec, for example to give it the evidence layer: the
README, "Review and regeneration", "From in place to generated". This
replaces the code, so its callers must be able to use the generated unit,
and the generated unit may use only what its target allows (for the
reference targets, nothing outside `gen/`): regenerate units that depend on
no in-place code first, or pass what they need through their contracts, as
a parameter or callback the contract declares. The target's `ADOPTING.md`
(section "Regenerating existing code") gives the commands for its layout.

**8.1 Generation 0**, where the unit's target supports comparison
(`compare` reads the old generation only from `gen/<id>/` at a git ref).
Commit the in-place code and its checks as a unit of the target in
`gen/<id>/`, on a side branch, so that the main branch never holds both:

```sh
git switch -c specgraph-gen0-<id>
mkdir -p $ROOT/gen/<id>/check
# copy the in-place code and checks in, laid out as the target's ADOPTING.md shows
git add $ROOT/gen/<id> && git commit -m "<id>: generation 0 (in-place code and checks), for compare only"
git switch -
```

Checks that cannot run as the target's checks are left out of generation 0,
and cross-checks A and C carry the comparison. For a target without
comparison, skip this step and 8.3: the adversarial review carries the
weight.

**8.2 Generate.** Remove `code:` and `checks:` from the node; `status` shows
the unit `missing` (`no gen/<id>/`). Run section 5.4, telling the
implementer and the check writer that the in-place code and its tests are
out of bounds (their briefs forbid them; nothing enforces it).

**8.3 Compare**, before the lock:

```sh
npm run spec -- compare <id> --ref specgraph-gen0-<id>
```

Generation 0 has no lock, so every requirement counts as changed
(`all N count as possibly changed`): every difference in cross-check A is
"explained" and every failure in C "expected", and the verdict says `clean`
regardless. Read the lists, not the verdict. The screen shows ten names and
`gen/<id>/compare.json` fifty, so rerun with `--cases 50` to see every
differing case (case names should carry their input). Cross-check B, the old
checks on the new code, is informative. Rule on every difference as a hole
(`found-by: differential`). Done when each has a hole, or A reports
`0 explained, 0 unexplained` and B and C list no failure.

**8.4 Lock** with `npm run spec -- lock <id>`. It removes
`spec/locks/<id>.json` (`removed spec/locks/<id>.json (the lock of <id>'s
in-place code, which gen/<id>/ replaces)`).

**8.5 Switch callers, then retire the old code.** Make the old module
forward to the unit, so its callers run the generated code (the target's
`ADOPTING.md` shows how); done when the existing test suite passes
unchanged. Then point the callers at the unit directly and delete the old
code, and its tests once each case is a vector or a check. Done when the
existing tests pass and `status` shows the unit `fresh`.

## 9. Adding evidence to a unit

The evidence layer (README, "The evidence layer") is chosen per unit:
**ask the owner** which instruments a unit takes, by what a fault in it
would cost (README, "Running a project", "Evidence in proportion to risk,
behaviour first"). It applies to generated units; an in-place unit gets it
by regeneration (section 8). The coordinator brief (`briefs/coordinator.md`)
runs every step; read it, and the README through "Comparing generations",
completely first.

**A generation with the whole layer** replaces section 5.4. Each step spawns
a fresh agent from a brief; each agent gets the general brief
(`workflow/briefs/<role>.md`) and, where the unit's target has one, the
target's addition to it (`targets/<name>/briefs/<role>.md`). A target that
shapes a role differently replaces the general brief with its own; its
`ADOPTING.md` says which roles, and which steps below change.

| Step | Who (brief) | Then run | Done when |
|---|---|---|---|
| 1. Code and checks, in parallel, blind | `implementer.md`, `check-writer.md`, each in its own workspace: `npm run spec -- workspace <role> <id> --out <dir>` (outside the repository), the brief's `<project-root>` filled with `<dir>` | `npm run spec -- collect <role> <id> --from <dir> --model <model> --brief <brief file>` for each, then `npm run spec -- check <id>` | each collect lists only its side's files; `check: 1 unit(s), 0 failed`; every disagreement ruled from the spec and recorded as a hole; commit |
| 2. Attack | `adversary-code.md`; `adversary-checks.md`, which runs `npm run spec -- mutate <id>` | | each reviewer reports with evidence |
| 3. Findings | you; `port-tests.md` for accepted checks | `npm run spec -- mutate <id> --only <the round's survivors>`, the round's `mutation.json` committed first (README, "Mutation testing", "After gap-closing checks") | `verdict: no unclassified survivor and no gap`; commit |
| 4. Repeat 2–3 with fresh reviewers, only if the round found a fault in the code or a defect in the node | | | a round finds neither |
| 5. Adjudication | `adjudication-review.md`, given only the hole ids | | each disagreement settled with the owner |
| 6. Lock | you | `npm run spec -- lock <id>` | `locked gen/<id>/ (… full lock)` and `blind split: recorded`, with no warning; `status` shows `fresh`; commit |

`mutate` runs only for a target that supports mutation testing; for one that
does not, it refuses (exit 2), steps 2 and 3 rest on the reviewers'
findings, and the lock does not warn about missing mutation evidence.
Survivors are classified with
`npm run spec -- mutate <id> --classify <mutant>=equivalent --note "<why>"`
(or `unpromised`, `gap`; README, "Mutation testing"). To see the lock work,
append a line to a file in `gen/<id>/`: `npm run spec -- check` then fails
with `HAND-EDIT` and `status` shows the unit `drift`; restore it with
`git checkout`.

**A change to a generated unit with the layer** takes the tier that `plan`'s
verdict and the README, "Changing a requirement" (with "When this path does
not apply"), allow:

- **Selective patch.** Run `selective-checks.md` for the checks `plan`
  lists, then `npm run spec -- redfirst <id>` (done when
  `verdict: captured`). Then `selective-code.md` for the code `plan` lists,
  then `npm run spec -- check <id> --allow-unlocked-changes`, then
  `npm run spec -- mutate <id> --changed`, a narrow adversarial pass, and
  `npm run spec -- lock --selective <id>`. Done when `status` shows `fresh`
  with `1 selective patch since full lock`. Do not commit anything under
  `gen/<id>/` before `mutate --changed`: it diffs against `HEAD`. For a
  target without mutation testing, skip `mutate --changed`: the selective
  lock then rests on the red-first evidence, the full check and the narrow
  adversarial pass, and says so before writing the lock; aim that pass at
  the changed requirements with particular care.
- **Clarification** (wording changed, behaviour not). Run
  `npm run spec -- redfirst <id>` (done when `verdict: not captured`), then
  `npm run spec -- lock --clarification <id>`. It refuses if any
  implementation file changed, or without that red-first record for the node
  and the check files as they stand.
- **Blind reimplementation or full regeneration.** Remove the files the tier
  regenerates: the implementation files (coordinator brief, "Blind
  reimplementation", step 3), or all of `gen/<id>/` with
  `git rm -rq gen/<id>`. Do not commit yet. Run step 1 above, then
  `npm run spec -- compare <id>`, which compares with the generation in
  `HEAD`. Done when it ends `verdict: clean`. Each difference it reports is
  ruled on as a hole. Then the adversarial review and `lock <id>`.

Code regenerated under an unchanged node (a code fault) is locked with
`npm run spec -- lock --regenerated "<reason>" <id>`; a plain full lock
refuses it.

Easy to miss: any edit to `## Contract`, prose included, closes the
selective path, so keep limits and numbers in requirements. The thresholds
count requirements changed since the last full lock: in a four-requirement
node one change warns (25%) and two close the selective path (above 40%);
tune them in `spec/config.json`. Past the limit `redfirst` still runs, as
the evidence a clarification lock needs, and `lock --selective` refuses.
`redfirst` reports `captured` only when every changed requirement is
captured: give a changed ID that needs no failing check a reason with
`--uncaptured <ID>="<reason>"`. Do not touch `check/` between `redfirst` and
the lock, except to add `adv-` checks: the lock checks the check files
against the ones `redfirst` ran.

## 10. Running it as the coordinator

The coordinator brief (`briefs/coordinator.md`) is the playbook, and the
README, "Running a project", gives its rules and the reasons for them: the
project before the method, evidence in proportion to risk, a decision that
blocks put to the owner at once, an outside measure of progress, the session
report, and every unit left `fresh`. Two of them are first steps:

- **Ask the owner** how progress will be measured from outside the project's
  own checks, and add it as the package script `progress`
  (`npm pkg set scripts.progress="<command>"`; while there is none,
  `npm pkg set scripts.progress="echo no outside measure yet"`). Done when
  `npm run progress` prints a value or that line.
- **Ask the owner** which instruments of the evidence layer each unit takes
  (section 9), and record the answer in the commit that locks the unit.

These the tool cannot enforce, and the brief assumes:

- **Restate a terse instruction before acting on it**: the requirement IDs,
  old and new behaviour, an input that tells them apart. Wait for
  confirmation (on the project the method was developed with, misread short
  instructions caused most misapplied changes).
- **A decision is `decided` only once the owner has settled it** (writing
  guide, section 4).
- **A review is a reading.** Lock an in-place unit only after its code and
  checks were read against the node as `plan` lists them; the lock records
  what changed, not that it was read.
- **A subagent's report is neither approval nor verification.** Re-run each
  claimed result (`check`, `mutate`, `compare`) yourself before locking.
- **Label unverified commits** `WIP (unverified)` if anything forces one, and
  pass the last verified commit as `--ref` to `mutate --changed`/`compare`.
- **Keep blind agents apart**, where a unit takes blind generation: a fresh
  scratch directory each, outside the repository; move a finished agent's
  out of reach before the next blind agent starts; hand files over yourself.
- **Clean up processes**: after each agent, look for leftover processes of
  the target's checks (each target's `ADOPTING.md` names them); the tool
  cleans up only its own runs.
- **Do not take `fresh` as verified.** Section 12 lists the gates that can be
  passed without the evidence they stand for, and each target's
  `ADOPTING.md` lists those of its own checks; cover each by hand.
- **Stop and ask the owner** for `needs-owner` decisions that block
  progress, holes of class `decision` or `upstream-gap`, rulings the
  adjudication reviewer disputes, constraint changes, and a tool or target
  upgrade that changes units' status.

## 11. Without subagents

Without separate agents, the loop works as it is: nodes, citations, locks,
`status`, `plan`, review and the lock of in-place units need none. What is
lost is the independence the evidence layer rests on: checks written by
whoever wrote the code share its assumptions, so disagreement no longer
exposes ambiguity in the spec; you review your own work; nobody checks your
rulings. The mechanical instruments still work (`redfirst`, `mutate`,
`compare`). To recover part of the rest:

- Write the checks first, from the node only, and commit them; then write
  the code without touching them.
- Run full mutation testing (`mutate <id>`, no sample) where the target
  supports it; classify every survivor in writing.
- Have the owner, or a session the owner starts, read the hole records as
  adjudication reviewer.
- Say in each lock's commit message that the unit had no blind split, so a
  blind regeneration can be scheduled.

If the owner can start separate sessions, one per brief, the method works as
designed, with files handed over between them.

## 12. Limits today

- Each target defines its limits for unit layout, in-place support, evidence and commands.
- **In-place units** require a target that supports them and a spec root within the
  repository that holds their code. The evidence layer's tool steps refuse them until they are
  regenerated (section 8). That a lock followed a reading of the code is
  convention: the lock records what changed since the previous one.
- The layout of generated units is fixed (`spec/`, `gen/<id>/`, one
  directory per unit), and generated code may use only what its target
  allows. A generated unit that depends on an in-place unit may need a
  constraint narrowed (the target's `ADOPTING.md`).
- **Shape.** One repository, one spec root, one owner who rules, and a
  coordinator that can start fresh agents from a brief and hand them files
  (section 11 covers working without agents). Blindness between agents holds
  only as far as their workspaces go (README, "Roles").
- `mutate` runs several copies of a unit's checks at once: checks that use
  fixed file paths or ports collide, so give each run its own temporary
  directory and port.
- What the tool enforces and what is convention: the README, "Status".
- The thresholds (`warnPatches` 3, `maxPatches` 5, `warnChanged` 25%,
  `maxChanged` 40%) are guesses, not measurements. The size limits
  (`limits` in `spec/config.json`: a node of more than 1400 lines, a
  requirement of more than 2000 characters) are set from one project's
  nodes so that only its largest node and its longest few requirements
  warn; they are well above the writing guide's advice to split a node past
  a few hundred lines, and only warn.
- **Review stamps say that a record was stamped, not that it was read.**
  A link to a whole node (`affects: [<node id>]`, a hole's `applied`) turns
  suspect on any edit of that node, so prefer requirement IDs. `--baseline`
  stamps what has never been reviewed as it stands: records that were
  already behind their targets when it ran stay behind, unflagged, until
  their targets change again; read them once by hand after adopting.
- **`fresh` is not proof.** Gaps in the tool's gates at this version; the
  coordinator covers them by hand (each target's `ADOPTING.md` lists the
  gaps of its own checks):
  - When the code of a unit is regenerated under an unchanged node, its
    dependants' hashes do not change, so they stay `fresh` and `recheck`
    finds nothing to do. The lock runs the checks of every locked unit
    that depends on it, and exits 1 naming any that fails; but `status` does
    not remember that failure. Read the end of every lock's output, and do
    not commit while a dependant's check fails.
  - The reasons given with `--regenerated`, `--uncaptured` and
    `--accept-errored` are recorded, not judged. Read them in the lock's
    output and in `lock.json` and `redfirst.json`.
- Cost of the evidence layer, as reported by one agent harness on one
  project of five generated units (a library implementing written
  specifications: four units of the `ts` target and one of the `tla`
  target; not billed cost; coordinator excluded): 76 delegated runs, about
  17.3 million tokens by plain sum (resumed runs count twice). Per run: a
  node 170–400k tokens, an implementation 140–210k, checks 200–390k, an
  adversarial review 160–280k; one small selective patch about 370k in all.
  A full mutation run took 30–60 minutes per unit; some check writers ran
  over two hours. The method was developed on that project; the further a
  project is from it, the more these limits matter.

## 13. Where to read more

| To | Read |
|---|---|
| understand the method | README, "The core loop", then through "Targets" |
| run the method | `briefs/coordinator.md`; README, "Running a project" |
| write or review spec text: a node, a decision, an upstream record, a hole | `WRITING-SPECS.md` (the checklist is its section 11) |
| write or revise a node | README, "Behaviour node format", "Closed world"; `briefs/spec-author.md`, `briefs/spec-reviser.md` |
| record a decision, an upstream document, a finding | README, "Authored nodes", "Holes"; `WRITING-SPECS.md`, sections 4 to 7 |
| review an in-place unit | README, "Review and regeneration"; the coordinator brief, "In-place units" |
| generate code and checks | README, "Generated unit layout", "Traceability"; `briefs/implementer.md`, `briefs/check-writer.md` |
| add evidence: roles and blindness, adversarial review, mutation, tiers, comparison | README, "The evidence layer" through "Comparing generations"; `briefs/README.md` |
| know what a target is and decides | README, "Targets"; `WRITING-TARGETS.md` |
| work with the existing graph | [Specification guide](../spec/README.md) and [Rust target guide](../targets/rust/README.md) |
| write a target | [Target guide](WRITING-TARGETS.md) and [example](examples/text-target/README.md) |
| look up a command; know what is enforced | README, "Commands", "Status" |
| choose constraints | `constraints/traceability.md`; `targets/<name>/constraints/*.md` |
