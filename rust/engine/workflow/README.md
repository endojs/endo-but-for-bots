# Spec-graph driven development

*About this document: it is written for the agents, and the people directing them, who use the spec-graph method. Its instructions are the method's own, addressed to a reader who has chosen to follow it.*

A method of documentation-driven development. The spec is the documentation
people write and edit; the code is linked to the parts of the spec it exists
for; and when the spec changes, the tool marks the linked code as needing
review or regeneration. That loop is the method, and this document states it
first. Everything else it describes is downstream of the loop.

## The core loop

1. **The spec is a graph of items people edit**: requirements, grouped in
   behaviour nodes, one node per unit of code; constraints on code;
   decisions; upstream records, each one section of a pinned external
   document; and holes, the findings against the spec, the code or the
   checks. Each item has an id, and items name each other through typed
   links ("Graph", "Behaviour node format", "Authored nodes", "Holes").
2. **Code cites the requirements it exists for**, and so do the unit's
   checks, where it has any, in the forms the unit's target defines
   ("Traceability"). A **lock** records the spec and the code as they stood
   when the code was last reviewed or generated against the spec.
3. **When a spec item changes, the tool follows the links and flags the code
   that cites it.** `status` names each unit whose node, dependencies or
   constraints changed since its lock, with the requirement IDs that
   changed; `plan <unit>` lists the code and the checks that cite them
   ("Graph", "Commands").
4. **The flag is cleared by review or by regeneration.** Review: a person or
   an agent reads the code against the changed spec, edits it where it no
   longer holds, and runs `lock`. Regeneration: agents rewrite the unit's
   code from the spec, and `lock` records the new code ("Review and
   regeneration").

A unit is one of two kinds, and the loop is the same for both:

- an **in-place unit** is existing code, named by its node where it already
  is (`code:`, "Behaviour node format"). Its code is edited like any code,
  and its flag is cleared by review;
- a **generated unit** is code that agents write from the spec into
  `gen/<id>/`. Its flag is cleared by regeneration, of the whole unit or of
  the code that cites the changed requirements ("Changing a requirement").

An in-place unit can be turned into a generated one later, one unit at a
time, when its owner wants it rebuilt from the spec ("Review and
regeneration").

**Downstream of the loop.** The rest of this document serves the loop or
adds to it:

- what the tool reads to follow the links: the layout ("Project layout"),
  the formats ("Graph" to "Closed world"), the targets ("Targets"), and the
  commands ("Commands");
- how a project is run across sessions ("Running a project");
- **an optional layer of evidence** that a unit's code does what its spec
  says and that its checks would notice if it did not: blind generation,
  adversarial review, mutation testing, comparison of generations, and the
  tiers that keep generated code across a change on red-first evidence. A
  project adds it to a unit in proportion to the unit's risk, and the loop
  does not depend on it ("The evidence layer" and the sections after it).

The loop addresses two problems:

- **Documentation drifts from code.** Here the spec is the documentation,
  the code that exists for a requirement names it, and a change to the spec
  flags that code until someone has reviewed or regenerated it.
- **Being stuck on an existing implementation.** When code is the only
  statement of what a program does, its accidents become its contract. Here
  the behaviour is stated in the spec, so a unit's code can be rewritten
  from it; for a generated unit, that a rebuild passes the checks and
  differs from the previous generation only where the spec changed
  ("Comparing generations") is evidence that the spec pins the behaviour as
  far as the checks reach.

**Who changes code, and how.** A change of behaviour starts in the spec.
When a unit's behaviour is wrong, either the code violates the spec, or the
code satisfies the spec and the spec is wrong or silent, and then the spec is
changed first. What follows depends on the kind of unit:

- **A generated unit's code is never fixed by hand.** Code that violates
  the spec is regenerated; when the spec was wrong, the unit is regenerated
  after the spec edit ("Review and regeneration"; for a unit that takes the
  evidence layer, in the cheapest tier of "Changing a requirement" that the
  change allows). `check` fails a
  generated unit whose files differ from its lock (HAND-EDIT, "Generated
  unit layout").
- **An in-place unit's code is edited where it is**, by a person or an
  agent, and then reviewed against the node and locked. Code that violates
  the spec is fixed; when the spec was wrong, the spec is edited first and
  then the code that cites it. `status` shows an edit to the code as
  `changed` until a lock records it, and `check` does not fail on it.

This document is the **protocol**: it names no implementation language or
formalism. Each unit of a project is built for a **target**, a component the
project chooses that says how a unit of one language is laid out, how its
files cite requirements, how its checks run and which constraints apply to it
("Targets"). One spec graph can drive units of several targets, for example
code and a model of the same behaviour, linked only through the spec.
This repository configures the [Rust target](../targets/rust/README.md).

This directory holds the method (this file), the procedure for adding it to
a repository (`ADOPTING.md`), the guide to writing spec text
(`WRITING-SPECS.md`: how to word nodes, decisions, upstream records and
holes), what a target must provide (`WRITING-TARGETS.md`), the one
protocol-level constraint (`constraints/traceability.md`), briefs for the
agent roles (`briefs/`), the tooling (`tools/`) and a small example target
(`examples/text-target/`). The tool loads only the targets a project names
in its `spec/config.json` ("Targets"); it has none built in. It refers to no
particular project. Every id, requirement ID and file name in the examples
below is **illustrative**, taken from an invented small project with a
`pricing` unit (computes an order's total from its lines, discounts and tax)
and an `invoice` unit that depends on it. Where an example needs a concrete
notation it is a block introduced by "Illustration (target …)"; the protocol
does not depend on it.

## Project layout

A project that uses the workflow has this layout under its root:

```
package.json            the `spec` script that calls the tool ("Commands")
spec/nodes/<id>.md      behaviour nodes, one per unit
spec/constraints/<id>.md
                        constraint nodes (copied from a library, or the project's own)
spec/decisions/<id>.md  decision records
spec/upstream/<id>.md   upstream records: one section of a pinned external document
spec/sources.json       the pinned upstream repositories (url, commit, use)
spec/config.json        the targets the project uses ("targets", "defaultTarget"; required
                        once there is a node), overrides of the tool's thresholds ("selective")
                        and size limits ("limits"), settings of targets
spec/holes/<id>.md      findings; spec/holes/evidence/<unit>/ holds their evidence files
spec/reviews.json       written by review: per record, the hash of each link's target as of
                        the record's last review, and who reviewed it and why ("Authored nodes")
spec/locks/<id>.json    written by lock for an in-place unit (a node with `code:`, "Behaviour
                        node format"), which has no gen/<id>/
gen/<id>/               the generated unit: its implementation outside check/,
                        its checks in check/ ("Generated unit layout")
gen/<id>/lock.json      written by the tool
gen/<id>/redfirst.json  written by the tool during a selective change: the red-first evidence
gen/<id>/recheck.json   written by a failing recheck: the evidence for a patch with the node unchanged
gen/<id>/mutation.json  written by the tool: the outcomes of mutation testing and the survivors' classes
gen/<id>/compare.json   written by the tool: the comparison with the previous generation
gen/<id>/provenance.json
                        written by collect: who produced each file of the unit, from which workspace
.upstream/<name>/       not committed: clones of the pinned sources, written by
                        fetch-upstream, so the tool can verify upstream hashes
```

A target adds what its units need: project files for its compiler or
checker, an evidence directory under `gen/<id>/`, tools it downloads. Each
target's README lists them. The target itself (its module, documents and
constraint library) is a directory committed in the repository, outside any
`node_modules`, such as `targets/<name>/` beside `workflow/`;
`spec/config.json` names its module by a path relative to the spec root
("Targets").

## Graph

Two kinds of node.

**Behaviour nodes** (`spec/nodes/<id>.md`) say what a unit does. A node
with `code:` is an **in-place unit**: its code is the existing files the key
names, where they are, and its lock is `spec/locks/<id>.json`. A node without
it is a **generated unit**, which owns exactly one directory, `gen/<id>/`,
holding its code, its checks and its lock ("Generated unit layout"). A node
may use other nodes only through
their *contract*, and only those listed in `depends`. Each has a *target*
("Targets"); a node without `target:` has the default target (the project's
`defaultTarget` in `spec/config.json`; the tool has none of its own). A unit
depends only on units of its own target: code and
a model of it are linked through the spec, never through each other.

**Constraint nodes** (`spec/constraints/<id>.md`) say what must be true of
code. They own no code. Each has a `scope` (`all`, or a list of node ids), the
`targets` whose units it applies to (default: the default target) and a
mechanical check. Which constraints apply to an in-place unit: "Behaviour
node format".

Invalidation:

| Change | Status | What clears it |
|---|---|---|
| A node's body (requirements, vectors, decisions, introduction) | `stale-body` | an in-place unit: a review of the code citing the changed requirements, then `lock`; a generated unit: a regeneration, in one of the three tiers of "Changing a requirement" ("Review and regeneration") |
| A node's `## Open questions` section | — | nothing (it is not normative) |
| A node's `## Contract` section | `stale-body`, and `stale-dep` for every dependant | the unit, as for its body (a generated unit is regenerated fully); each dependant is rechecked, and reviewed or regenerated only if its check fails |
| A dependency's node, its `## Contract` section unchanged | `recheck` for every dependant | `recheck`; if the dependant's check fails, its node is revised, or its code reviewed (in place) or regenerated |
| A constraint added, changed or removed | `recheck` for every in-scope locked unit | `recheck`; only the files that fail the constraint's check or the checks are reviewed or regenerated |
| A unit's own code or check files, and nothing it was locked against | `drift` (generated), `changed` (in place) | a generated unit: its locked files restored, or `lock --regenerated`; an in-place unit: a review, then `lock` |

A unit in `recheck` is otherwise fresh: `missing`, `stale-body` and
`stale-dep` take precedence, and the status detail names the constraints that
changed and the dependencies that changed without changing their contract
("dependency pricing changed without changing its contract: re-run this
unit's checks"). `recheck [unit...]` runs the unit's constraint checks and
checks. If all pass, it rewrites only the constraint and dependency hashes in
`lock.json`; the node and file hashes are untouched. It refuses, changing
nothing, if the unit is not otherwise fresh, if its files differ from the
lock, or if anything fails; on failure it prints the failing constraint
requirement IDs with file:line and the failing checks, and those files are
what gets regenerated (`briefs/selective-code.md`, then `mutate --changed`
and `lock --selective`, which for a unit whose node is unchanged needs the
failing recheck's record: on failure `recheck` writes `gen/<id>/recheck.json`,
the failing checks and constraint findings with the hashes of the node and the
checks it ran, and that is its red-first evidence; a recheck that passes
leaves nothing to patch). So a loosened or removed constraint costs one
`recheck` and no regeneration; a tightened one regenerates only what fails.
Nobody edits a generated unit's code by hand. For an in-place unit, `recheck`
rewrites the hashes in `spec/locks/<id>.json`; when it fails it writes no
`recheck.json`, and the code it names is reviewed and edited where it is,
then locked.

A **contract change** flags the changed unit (a generated unit is
regenerated fully: the contract hash changed, so the selective path is
closed to it; an in-place unit is reviewed) and leaves each dependant
`stale-dep`. A dependant's own node has not changed, so it is not regenerated
on principle: once the changed unit is locked, `recheck` runs the dependant's
full check, which checks it against the new contract (for a target with a
type checker, that includes the type check) and runs its checks. If that
passes, `recheck` rewrites only the dependency hashes (and the constraint
hashes, if those changed too) in its `lock.json`; if it fails, it prints what
failed, leaves the lock, and the dependant is regenerated, or reviewed if it
is in place. `recheck` refuses
a `stale-dep` unit while any of its dependencies is not `fresh`: lock the
dependency first.

A **behaviour change behind an unchanged contract** — a requirement of
`pricing` rewritten, a selective patch, a clarification — leaves the contract
dependants are built against as it was, but not necessarily what their checks
see. So `lock.json` records, for each dependency, its node hash beside its
contract hash: the node hash the dependency's own lock records, the node its
code was built from. A dependant whose recorded contract hashes all match but
a recorded node hash does not is in `recheck`, naming the dependency.
`recheck` runs its full check against the dependency as it now is, and waits,
like a `stale-dep` unit, until that dependency is fresh. If it passes, only
the dependency hashes (and the constraint hashes, if those changed too) are
rewritten. If it fails, it prints the failing checks and leaves the lock, and
one of two things follows: the dependant's node assumed the old behaviour, so
its node is revised (it is then `stale-body` and takes one of the three tiers
of "Changing a requirement"), or the node still holds and the code is wrong
for the dependency's new behaviour, so the files that fail are regenerated
and locked with `lock --selective`, the failing recheck being the red-first
evidence (an in-place unit's code is reviewed, edited and locked). A unit locked while a dependency's edit is not yet locked records
that dependency at its locked node hash, so it stays in `recheck` until the
dependency is locked and the unit is rechecked against it. A lock written
before node hashes were recorded holds the contract hash alone; it is treated
as matching, and the next lock or `recheck` of the unit writes the node hash.
Every lock form of a unit ends by listing the dependants now in `recheck` (or
`stale-dep`) because of it, with the `recheck` command to run, and then runs
the checks of every locked unit that depends on it, directly or transitively:
a unit's code can change under an unchanged node and contract (regenerated
for a code fault), which no hash a dependant records shows. The lock is
written either way; when a dependant's check fails, the lock exits 1 and
names it, and the dependant is handled like one whose recheck failed.

A unit whose node, dependencies and constraints are all unchanged since its
lock but whose files differ from it (implementation or check files) is
`drift`, not `fresh`: a hand edit, or code regenerated and not yet locked.
`missing`, `stale-body`, `stale-dep` and `recheck` take precedence over it, with
the differing files as a note. A full `lock` of a unit whose node is unchanged
since its lock refuses while files differ from that lock, unless it is told
the files were regenerated: `lock --regenerated "<reason>" <id>` records the
reason in the lock as `regenerated` and resets the generation like any full
lock, except that a full lock under the unchanged node that changes no
implementation file (only check files, or none) keeps the generation. An
in-place unit in the same state is `changed` (`code changed since review`):
its code is edited where it is, so `check` notes the change without failing,
`recheck` refuses the unit, and a plain `lock` after a review clears it.

With no arguments `recheck` takes every unit in `recheck` and every
`stale-dep` unit, in build order, passing over (and naming) those whose
recheck a dependency caused while that dependency is not fresh; a dependency
rechecked earlier in the same run counts as fresh for its dependants, so a
chain settles in one run.

## Behaviour node format

Frontmatter is `key: value` lines; a list is either inline (`[a, b]`) or a
block of `  - item` lines; `#` starts a comment. Section headings must be
spelled exactly as below. Subheadings (`###`) are allowed inside any section.

```
---
id: pricing
kind: behaviour
depends: []                 # node ids; only their contracts may be used
upstream: [taxguide:rounding.md]  # name:path, see spec/sources.json
prefix: PRICE               # optional; requirement-ID prefix, default is the id upper-cased
world: closed               # optional; closed (default) or open, see "Closed world"
target: ts                  # optional; a target of the project, default the default target ("Targets")
code: [src/pricing/]        # optional; an in-place unit: its existing code, where it is (below)
checks: [test/pricing/]     # optional, only with code:; the in-place unit's checks
                            # ... and any keys the node's target defines
---
# Title

One paragraph: what this unit is for.

## Contract
The exact public surface of the unit, in the form its target defines (for a
programming language, a block of declarations), plus prose for anything
observable that the declarations cannot say (errors, ordering, mutation,
resource use).

## Requirements
- **PRICE-TAX-1** One testable statement per bullet. IDs are
  `<PREFIX>-<TOPIC>-<n>`, never renumbered, never reused.

## Vectors
Concrete examples, each an input and its outcome (a returned value, an error,
or an effect the contract makes observable), in a form a check can consume
directly.

## Decisions
One line per decision the node follows: in one sentence what the node does,
naming the decision record and the requirement IDs. The reason, alternatives
and status are in the record only. A decision is normative; the requirements
must already reflect it.

## Open questions
Things the spec owner (a human) must settle. Each names the requirement IDs
that would change and the `needs-owner` or `open` decision record, or the
hole, that holds it (`holes --owner` lists those; nothing lists this section).
```

**In-place units: `code:` and `checks:`.** `code:` names an in-place unit's
code and `checks:` its checks ("Graph"). Each key is a list of paths relative to the spec root: a file, or a directory, meaning
every file under it (`node_modules` and directories whose name starts with
`.` skipped, symlinks not followed). `..` is allowed, but every path must
resolve inside the git repository that contains the spec root. `checks:`
lists the unit's checks the same way; a unit without `checks:` has none. The
code and checks cite requirements in the target's citation forms; a
none-citation may stand in any code file. The lock is `spec/locks/<id>.json` ("Commands", `lock`). Graph errors:
`checks:` without `code:`; either key not a list, or empty; a path that does
not exist, lies outside that repository, or lies under `gen/`; a file in the
code or checks of two nodes, or in both lists of one node; an in-place unit
that also has a `gen/<id>/`; the spec root in no git repository; and a node
of a target without the in-place capability ("Targets"), the error naming
the target. A constraint whose `scope` is `all` applies to the generated
units of its targets, and to an in-place unit only if it is the protocol's
`traceability` constraint (it holds `TRACE-1`
to `TRACE-3`); any other applies to it only when its `scope` names the unit.
`TRACE-1` applies only when the node has `checks:`.

**Keys a target defines.** A target may define frontmatter keys of its own
for its nodes (a permission its constraint checks read, the units a model
abstracts, how its evidence is drawn); the target's README lists them, and
such a key on a node of another target is a graph error. A target may also
read the `## Contract` section for its own checks (that the unit exposes
exactly the declared names, say) and reject a contract it cannot read. The
protocol itself never parses a contract: "the contract changed" means the
hash of the `## Contract` section changed.

Illustration (target `ts`):

```ts
// ## Contract of pricing
export interface Line { readonly sku: string; readonly cents: number; readonly qty: number }
export function total(lines: readonly Line[], taxRate: number): number;
```

The dependant `invoice` (illustrative) would say `depends: [pricing]`,
`prefix: INVOICE`, and use only what `pricing`'s `## Contract` states.

Requirement IDs are never renumbered or reused: a requirement is rewritten in
place, new IDs are added at the end of a topic, and a void requirement becomes
a one-line "Withdrawn: …" bullet. Retired vector IDs are not reused either.

## Generated unit layout

Every generated unit, whatever its target, has the same shape:

```
gen/<id>/                 the implementation: every file outside check/, the records
                          and evidence directories excepted
gen/<id>/check/           the checks; adv-* check files are gap-closing checks from adversarial review,
                          until promoted; the comparison cases, where the target has them
gen/<id>/lock.json        written by the tool: hashes this unit was built from
gen/<id>/redfirst.json    written by redfirst: evidence for the next selective or clarification lock
                          ("Changing a requirement", which gives the format, as for recheck.json)
gen/<id>/recheck.json     written by a failing recheck: evidence for a selective lock with the node unchanged
gen/<id>/mutation.json    written by mutate: mutant outcomes and the survivors' classes ("Mutation testing")
gen/<id>/compare.json     written by compare: the comparison with the previous generation
                          ("Comparing generations")
gen/<id>/provenance.json  written by collect: for each file, the role, model and view that produced it ("Roles")
gen/<id>/<evidence dir>/  written by the tool for a target that keeps evidence of its runs
```

Which files the implementation and the checks are made of, and which
evidence directory a target writes, is defined by the target. **Boundaries**, a protocol rule each target
mechanises in its own terms: a unit uses its dependencies only through their
contracts, and its checks use the unit only through its contract.

`lock.json` records:

```
id            the node id
nodeHash      the node's normative text (everything but ## Open questions)
requirements  { "<REQ-ID>": hash of that requirement's text }
sections      { contract, vectors, other }: hashes of ## Contract, ## Vectors and
              the rest of the normative text
deps          { "<dependency>": { contract, node } }: the hash of its ## Contract section, and
              the node hash its own lock records (the node its code was built from; its current
              node hash if it has no lock). An old lock has the contract hash alone, as a
              string: its node then counts as matching until the next lock or recheck writes it
constraints   { "<constraint>": hash of each constraint node in scope for the unit and its target }
files         { "<unit-relative path>": hash of each file, the records and evidence directories excepted }
generation    { patches, changed }: the selective patches since the last full lock,
              and the requirement IDs they changed, added or removed (a sorted set)
regenerated   only in a lock written by lock --regenerated: the reason given (absent
              otherwise, and in every lock written before the field existed)
```

An in-place unit's lock, `spec/locks/<id>.json`, records the same hashes,
without `generation`, with `files` keyed by paths relative to the spec root, `inPlace: true`, and
`reviewed`: the requirements and the files changed since the previous lock,
which is what that lock's review covered.

The records (`lock.json` and the evidence records listed above) and a
target's evidence directories are not code: they are excluded from the
lock's file hashes and from hand-edit detection. The next lock deletes `redfirst.json` and
`recheck.json`; `mutation.json` and `compare.json` stay, and are judged by
their hashes. A locked unit whose files differ from its lock fails `check`
(HAND-EDIT) unless `--allow-unlocked-changes` is given while it is being
regenerated. A symlink anywhere under `gen/<id>/` fails `check` (SYMLINK): it
would be neither hashed nor read by any check. A run can end early and still
report success, so `check` also requires every check the unit's files
declare to report a result, and fails the unit when one never does (how a
target finds the declared checks, and its limits: its README).

## Traceability

In both directions, in the citation forms the unit's target defines:

- every check names the requirement ID(s) it checks;
- implementation code carries a citation of a requirement on the code that
  exists because of it; a requirement that needs no code of its own is
  listed in a none-citation, with the reason, where the target says.

No citation names an ID that does not exist. The `traceability` constraint
(`constraints/traceability.md`) states this, and the tool checks it from the
citations the target reads.

Illustration (target `ts`):

```ts
test('PRICE-TAX-1, PRICE-TAX-2: tax is rounded per line', () => { /* ... */ });
// req: PRICE-TAX-1
const lineTax = (cents: number, rate: number): number => Math.round(cents * rate);
// in index.ts:
// req-none: PRICE-TOTAL-3 — the sum of an empty list is already 0
```

`trace` follows the links from a requirement to its code and checks, or from
a file and line back to requirements.

## Review and regeneration

A unit is `fresh` when nothing it was locked against has changed; any other
status is a flag ("Graph"). A flag is cleared by a lock that follows a
review, for an in-place unit, or a regeneration, for a generated one.

**Reviewing an in-place unit.**

1. `status` lists the unit under `to review, then lock`: `missing` (never
   locked; its first review covers every requirement), `stale-body` (its
   node changed: `needs review or regeneration`) or `changed` (its code or
   check files changed since its lock: `code changed since review`). A unit
   in `stale-dep` or `recheck` (a dependency or a constraint changed) is
   rechecked first, `recheck <unit>`, and reviewed only if that fails.
2. `plan <unit>` lists the requirements changed, added and removed, the
   checks and the code that cite them, and the files changed since the
   lock, and ends `verdict: review the code citing these requirements, then
   lock`.
3. The reviewer reads that code, and the code it calls, against the node as
   it now stands, and edits code and checks where they no longer hold. An
   added requirement needs citations; a citation of a removed requirement is
   a `check` failure.
4. `check <unit>` checks the citations and the constraints that apply to the
   unit, and runs its checks when its node has `checks:`.
5. `lock <unit>` writes `spec/locks/<id>.json` and prints what the review
   covered: the requirements changed since the previous lock (every
   requirement, at the first lock) and the files changed since then.

The lock records what changed since the previous lock, not that anyone read
it: that the review was done is convention ("Status").

**Regenerating a generated unit.** Agents rewrite the code from the spec,
and the lock records the new code. In its plain form an implementer and a
check writer (their briefs, "Roles") write all of the unit's code and checks
from the node into `gen/<id>/`, `check <unit>` passes, and `lock <unit>`
writes `gen/<id>/lock.json`. The evidence layer adds to this: the two agents
kept blind to each other, an adversarial review before the lock, a
comparison with the previous generation, and, for a change to a unit that
has a lock, tiers that keep as much of the code as the change allows, on
the evidence each requires ("Changing a requirement"). Code regenerated
under an unchanged node (a code fault) is locked with `lock --regenerated
"<reason>"`.

**After any lock**, the units that depend on the one locked are in `recheck`
or `stale-dep`; `recheck` runs their checks against it and clears them when
they pass ("Graph"). Every lock form also warns about the records linked
to the unit that its change left behind, to be read and stamped ("Authored
nodes", review stamps).

**From in place to generated.** An in-place unit becomes a generated one
when `code:` and `checks:` are removed from its node and a full generation
writes `gen/<id>/`; the lock of `gen/<id>/` removes `spec/locks/<id>.json`.
While the unit is in place, `workspace`, `collect`, `redfirst`, `mutate`
and `compare` refuse it and say how to regenerate it. To compare the new
code with the old, the old code and its checks are committed first, as
generation 0 in `gen/<id>/` on a side branch that `compare --ref` names
(`ADOPTING.md`, section 8).

## Authored nodes

Behaviour nodes are derived text: an agent wrote them from the inputs below.
The inputs are **authored nodes**. They are the only places a human decision
or an external fact enters the graph, and each carries `affects` edges to what
was derived from it. `impact <id>` follows those edges. Authored nodes are
validated but never hashed into a lock: they are not normative for code.
Instead each of their links carries a **review stamp** ("Review stamps"
below), so that a record left behind by a change to what it is about is
flagged instead of silently wrong.

**Decision** (`spec/decisions/<id>.md`) — one choice between legitimate
alternatives.

```
---
id: tax-rounding
kind: decision
status: decided        # who may change the choice:
                       # decided:     settled by the owner, directly or by a rule the owner
                       #              stated (a decided record of its own); only the owner
                       #              changes it
                       # convention:  chosen by an agent; internal shape or style, no effect on
                       #              compatibility with other programs (clients, other
                       #              implementations) or with stored data, no credible
                       #              alternative; an agent may change it.
                       # needs-owner: chosen by an agent as a working default, but it departs from
                       #              or goes beyond an upstream source, affects compatibility
                       #              with other programs or stored data, is security-relevant,
                       #              or sets a limit reachable by untrusted input. Stands until
                       #              the owner rules.
                       # open:        no working choice yet
                       # superseded:  no longer stands: another record answers the question,
                       #              named in superseded-by
                       # withdrawn:   no longer stands: the question is gone
affects: [PRICE-TAX-3, INVOICE-LINE-2]   # requirement IDs; a bare node id means the whole node
                                         # (may be empty once the record no longer stands)
sources: [upstream:taxguide-rounding]
# superseded-by: tax-rounding-per-line   # required with status: superseded: a decision id
---
# Title             (the choice, as a sentence about behaviour)
## Decision          (the behaviour chosen, in full, and the reason as consequences)
## Alternatives      (each with what would change)
```

A record is `decided` only once the owner has settled the choice. A rule the
owner states for many choices is a `decided` record of its own, and a choice
that two agents applying that rule would make identically is `decided` too,
naming the rule's record. The status
is the only statement of who may change it: the text states the choice and
its reason, never who chose or that another implementation does the same
(`WRITING-SPECS.md`, section 4). When the owner rules on a `needs-owner`
record, the record is rewritten to state the ruled choice in full, with the
losing choice among the alternatives, and the status changes; who ruled and
when belong in the commit message. A new ruling is applied by rewriting,
never appended; when reading an older record with a `Ruling` line appended
at the end, that line overrides the Decision text above it. An answer the
owner adopts on trial is `decided` like any other ruling ("Running a
project").

**Upstream** (`spec/upstream/<id>.md`) — one section of a pinned external
document.

```
---
id: taxguide-rounding
kind: upstream
source: taxguide:rounding.md     # <name>:<path>; <name> is a key of spec/sources.json
section: Rounding                # heading text at the pinned commit
lines: 120-188
sha256: <hash of those lines>    # changes when upstream changes; upstream-hash computes it
affects: [PRICE-TAX-1, PRICE-TAX-3]
# status: withdrawn              # optional: the record no longer stands (absent: it stands)
---
One-line summary.
```

The repositories are pinned in `spec/sources.json`:

```json
{ "taxguide": { "url": "https://example.org/taxguide.git",
                "commit": "<full sha>", "use": "the rounding rules pricing follows" } }
```

Once the file exists, an upstream record whose `source` names a repository
missing from it is a graph error. `fetch-upstream [name...]` clones each
source at its pinned commit into `.upstream/<name>/`, skipping one already at
that commit and re-fetching one at another. `status` then checks every upstream record's hash
against the clone. To move a pin, change `commit`, run `fetch-upstream`, and
read the records whose hash no longer matches.

Once a node exists, the node wins over upstream: upstream changes are adopted
by editing nodes, never by the code following upstream directly.

**Records that no longer stand.** A decision replaced by another record is
`status: superseded` with `superseded-by: <decision id>`, which must name a
decision record (a graph error otherwise; a warning when the successor does
not stand either). A decision whose question is gone is `status: withdrawn`,
and so is an upstream record that no longer bears on the spec. Such a record
may keep or empty its `affects`; it counts for no requirement's coverage, has
no requirements in `impact`, is not listed by `holes --owner`, and its links
are not checked for review (it describes the past). A link to it from what
stands is reported as a warning: a standing decision's `sources` naming a
withdrawn upstream record, or a node's `## Decisions` line naming such a
record in backticks. The other statuses keep their meaning. Rewriting a
record in place remains the way to change an answer (`WRITING-SPECS.md`,
section 7); these statuses are for a record kept beside its successor, or
kept because its question was asked and closed.

**Review stamps.** For each typed link from a record to another item,
`spec/reviews.json` holds the hash of the target's normative content as of
the record's last review:

| Link | Target | What its hash covers (and what does not ripple) |
|---|---|---|
| a decision's or an upstream record's `affects`, a hole's `about` | a requirement ID | the requirement's text, as the lock hashes it per requirement: from its bold ID to the next requirement or heading, whitespace normalised; not its position in the node, nor the rest of the node |
| the same, and a hole's `applied` | a bare node id | the node's hash, as the lock has it: its whole normative text (`## Open questions` aside) |
| the same | a constraint, or one of its requirements | the constraint's file; the requirement's text |
| a decision's `sources` | `upstream:<id>` | the upstream record's source, cited lines, their `sha256` and its summary (the text under its frontmatter); not its id, its `section` heading or its own `affects` |

A link whose target's hash differs from its stamp is **suspect**: the target
changed since someone last read the record against it. A link with no stamp
is **never reviewed**. Only the links of records that stand are checked: an
open hole's, those of a decision that is not superseded or withdrawn, and
those of an upstream record that is not withdrawn; a resolved hole describes
the past and its links are never suspect. `suspect` lists both kinds;
`status` prints one summary line, `reviews: N links, S suspect, U never
reviewed`, and a warning per suspect link (the first ten, then `and N more:
run suspect`). Neither changes a unit's state or touches a lock: a suspect
link is about a record, not about generated code. `lock <unit>`, in every
form, prints a warning for each suspect link whose target is the unit's node
or one of its requirements, and locks all the same: a decision left stale
by the change being locked is then seen before it is forgotten.

**Reviewing** a record is reading it against each target it links to,
rewriting it where it no longer holds (`WRITING-SPECS.md`, section 7), and
then stamping it: `review <record-id> --by <role> --reason "<text>"` stamps
that record's links at their targets as they stand and records the role, the
reason and the time as the record's last review. Several ids may be given;
there is deliberately no form that reviews every record, since a stamp says
someone looked. The one exception is adopting the stamps in a project that
has records already: `review --baseline --by <role> --reason "<text>"` stamps
every link of a standing record that has **no** stamp yet, never a suspect
one (and drops the stamps of records that no longer exist). Only the tool
writes the file, with sorted keys, so that a review reads as a small diff:

```json
{
  "version": 1,
  "records": {
    "tax-rounding": {
      "links": { "INVOICE-LINE-2": "<sha256>", "PRICE-TAX-3": "<sha256>", "upstream:taxguide-rounding": "<sha256>" },
      "review": { "by": "spec-reviser", "reason": "read against the reworded PRICE-TAX-3; still holds", "at": "<ISO time>" },
      "baseline": { "by": "coordinator", "reason": "adopting review stamps", "at": "<ISO time>" }
    }
  }
}
```

`review` is the record's last `review <id>`, `baseline` the last baseline
that stamped one of its links. A record's review replaces its stamps with
those of its current links, so a link dropped from the record loses its
stamp.

## Holes

A **hole** (`spec/holes/<id>.md`) is a finding against the spec, the code or
the checks. Holes are not normative and never invalidate a unit.

```
---
id: pricing-0007
kind: hole
about: [PRICE-TAX-3, INVOICE-LINE-2]   # requirement IDs or node ids
found-by: adversary-code       # spec-author | tool-builder | implementer | checker | adversary-code | adversary-checks | differential
class: contradiction           # see table; the class decides whether it blocks
status: open                   # open | resolved
applied: [pricing]             # optional: touched units whose nodes applied the resolution
# blocks: false                # optional: overrides the class default ...
# blocks-reason: <one line>    # ... and then, while open, must say why
evidence: [spec/holes/evidence/pricing/tax-3-check]   # files that show it: a failing check, a mutant, a trace
---
# Title
What was found: the readings and the input that tells them apart, or the
failing check / surviving mutant.
## Resolution      (proposed while open; what was done once resolved, with the
                    requirement IDs, vectors or decision it produced, or the
                    ruling and the node text it rests on)
```

| Class | Meaning | Resolved by | Blocks by default |
|---|---|---|---|
| `contradiction` | requirements disagree, or one cannot be met | agent, reviewed | yes |
| `clarification` | intent is clear, text is not | agent | no |
| `outside-contract` | nobody may depend on it | agent, by declaring it | no |
| `decision` | two legitimate behaviours a caller could care about | the owner → a decision node | no |
| `upstream-gap` | the upstream documents do not say | the owner → a decision node | no |
| `code-fault` | code violates a clear requirement | regenerate (an in-place unit: fix, review, lock) | yes |
| `check-gap` | a faulty implementation passes the checks | a new check | no |

A blocking open hole stops its units from being locked. The class decides
whether a hole blocks; `blocks` is set only to depart from the class default
(a security-relevant `decision`, say), and an open hole that does so must
carry `blocks-reason`, or the graph is invalid.

**Rulings are holes too.** Every finding the coordinator dismisses or rules
on — outside the contract, not promised, an equivalent mutant, a spec defect
rather than a code fault — is a hole record whose `## Resolution` gives the
ruling and the requirement IDs or node text it rests on, and whose evidence
lets a reader judge it; it is resolved once what the ruling calls for is
done. These are what the adjudication review reads.

**Holes that span units.** A hole whose `about` touches more than one unit,
directly or through requirement IDs, is recorded once. As each node applies
its resolution, that unit is added to `applied`; naming a unit the hole does
not touch is a graph error. A blocking open hole blocks only the touched units
not yet in `applied`, and `holes` shows the applied and pending units. The hole
is resolved when `applied` covers every unit it touches (`holes` warns when
that is so and the hole is still open). A hole seen in two nodes is a sign the
rule belongs in a constraint; lift it into one once it is settled.

Rules: a resolved hole adds a vector or check that tells the readings apart,
or records the ruling that it needed none; resolved holes stay, so a
requirement can be traced to why it exists. An open hole's `about` and
`applied` links carry review stamps like a decision's ("Authored nodes"): a
requirement it is about, reworded while it is open, makes it suspect, so its
readings are checked against the new text. A resolved hole describes what
was found and done at the time: its links are never suspect, and it is not
rewritten when the requirement changes later. `holes` lists the open ones;
`--owner` lists only those that need the owner, with the decisions awaiting a
ruling. One that stops a unit from being generated or locked is put to the
owner when it first blocks, and a node revision waiting for it is kept out
of the node or finished on a working default ("Running a project").

## Closed world

Requirements must be precise enough that two independent implementations agree
on every behaviour the node promises. **Closed world**, the method's default:
what a node's Contract and Requirements do not state is outside the contract;
callers must not depend on it and checks must not assert it. This covers the
incidental shape of what a unit returns (where an error's fields live,
prototypes, key order beyond what a caller needs) and how a unit reads its
arguments (receivers, overridden methods, objects that only imitate a declared
type). Arguments are assumed to be genuine values of their declared types —
every value of those types. A node says "outside the contract" explicitly only
where a reader would otherwise assume a promise.

**Open world.** A unit whose callers are not trusted code — anything
reachable by untrusted code: plugins, scripts loaded at run time, other
tenants' code — says `world: open` in its
frontmatter, backed by a decision record whose `affects` names that node. For
such a unit, how arguments are read (which properties, how often, what an
imitation object or a hostile getter gets) and the shape of what is returned
are in scope: the node states them as requirements, checks assert them, and
adversaries may report them as findings. Everything else about the unit is as
in a closed world. The tool validates the value and reports it; what it means
is carried by the briefs.

## Targets

A **target** is what a unit is written in and how it is checked, named by
its node's `target:`. What this document describes is the same for every
target: the graph, the lock and its hashes, `status` and staleness, `plan`,
`redfirst`, the lock forms, `recheck`, holes, `trace` and `impact`, and the
rule that a generated unit's implementation is everything in `gen/<id>/`
outside `check/` and its checks are `check/`. A target provides the rest:

- **files**: which files of a unit it reads as implementation and as checks,
  and the evidence directory it writes, if any;
- **citations** in both directions: how implementation files and checks name
  the requirements they exist for ("Traceability");
- **running checks**: how the unit's checks run, and one outcome per
  declared check: pass, assertion failure, errored, not run, or skipped; the
  gates read only these outcomes (red-first counts only assertion failures
  as evidence; an errored check may be a broken check);
- **constraints**: a constraint library, and which of its requirement IDs the
  tool checks mechanically; the rest are reported as manual;
- **node keys** its nodes may carry, and how it reads a `## Contract`
  section, if it does; and which other targets its units may depend on
  (by default only its own);
- **briefs**: an addendum to each general brief, or a replacement brief
  where a role is shaped differently for it.

Optional capabilities, and what the core does without them:

| Capability | Gives | Without it |
|---|---|---|
| a tree to run checks in a copy | what mutation and comparison run in | `mutate` and `compare` refuse (exit 2) |
| mutation | `mutate`, and the mutation gate of `lock --selective` | `mutate` refuses; locks print no mutation warnings; `lock --selective` rests on the red-first evidence and the full check, and says so |
| comparison | `compare`: the comparison cases (cross-check A) and the bench | with a tree, `compare` runs cross-checks B and C and skips A and the bench with a note (`target <name> has no comparison cases: cross-check A and the bench were skipped`); the full adversarial review carries the weight of A |
| commands | commands of its own (fetching its tools, drawing its evidence) | — |
| in-place units | nodes with `code:` and `checks:` ("Behaviour node format"): its analysis, constraint findings and check runs read the files the node names, the checks run from the spec root | a node of the target with `code:` is a graph error naming the target |

A constraint applies to the targets its `targets:` names (default: the
default target). The protocol's own constraint, `traceability`, is phrased in
terms of citations and holds for every target that cites requirements in the
forms above; a target may mechanise the same rule under IDs of its own. In
this version its file names no `targets`, so the tool applies it to units of
the default target, and the `tla` target mechanises the rule as `TLA-7`.

A project names the targets it uses in `spec/config.json`, each by the path
of its module relative to the spec root, and the default target:

```json
{ "targets": { "<name>": "<module path, relative to the spec root>" }, "defaultTarget": "<name>" }
```

The tool loads those modules and no other target. A config that names no
targets has none: every node is then a graph error (`no target is configured
(spec/config.json "targets")`, or `no target named '<x>' is configured` for
a node whose target is not named), and `check`, `lock`, `plan`, `redfirst`,
`recheck`, `trace`, `impact`, `mutate` and `compare` refuse (exit 1);
`status`, `holes`, `upstream-hash` and `fetch-upstream` still run.

`WRITING-TARGETS.md` says what a target must provide and why, how a project
declares the targets it uses, and walks through the example target
(`examples/text-target/`). The interface is defined in `tools/target-api.ts`;
`tools/targets.ts` is the loader. The core imports no target: its own tests
(`tools/check/separation.test.ts`) hold that its modules import only the
runtime's built-in modules and each other, that no name or string of the
core names a reference target or that target's tools, that `status` and
`check` run on a project of the example target with the reference targets'
compiler package made unloadable, and that every module of a target, the
example included, imports the core only as types from `tools/target-api.ts`.
See the [Rust target](../targets/rust/README.md) and the [example text target](examples/text-target/README.md).

## The evidence layer

The loop needs a node, citations and a lock. What the sections from here to
"Comparing generations" describe is evidence about a unit, which a project
adds in proportion to what a fault in the unit would cost ("Running a
project", "Evidence in proportion to risk, behaviour first"): that the code
does what the spec says, that the checks would notice if it did not, and
that the spec pins the behaviour. A unit locks without any of it; `lock`
warns about evidence that is missing, and refuses only where a lock form
rests on it (the selective patch and the clarification).

| Instrument | What it shows | Section |
|---|---|---|
| blind generation: an implementer and a check writer who see only the spec, never each other's work | where the spec reads two ways (they disagree); checks derived from the requirements and vectors, not from the code | "Roles" |
| adversarial review, with an adjudication review of the rulings | faults the checks miss, and behaviour the spec leaves unpinned | "Full generation of a unit, step by step", "Adversarial review" |
| mutation testing | changes to the code that no check notices | "Mutation testing" |
| tiers of change, with red-first evidence | that a selective patch, which keeps the code a change does not touch, is backed by new checks that fail on the old code and reject near-misses of the new | "Changing a requirement" |
| comparison of generations | that a rebuilt unit behaves differently only where the spec changed | "Comparing generations" |

These instruments act on generated units. An in-place unit takes none of
the tool's (`workspace`, `collect`, `redfirst`, `mutate` and `compare`
refuse it); its evidence is its own checks and the review. To gather the
rest for existing code, regenerate it ("Review and regeneration").

## Roles

Every project has an owner, who rules, and a coordinator, who runs the loop
and the tool; spec authors and revisers write its nodes. The other roles
write and attack generated units, and the rules that keep them apart are the
first instrument of the evidence layer.

| Role | Does | Brief |
|---|---|---|
| **Owner** | A human. Makes the decisions between legitimate alternatives; rules on `needs-owner` decisions, on holes of class `decision` and `upstream-gap`, and on rulings the adjudication reviewer disputes. | — |
| **Coordinator** | The session that runs the workflow: reviews in-place units (or has them reviewed) and locks them, spawns the other roles, adjudicates findings from the spec and records every ruling as a hole, runs the tool, locks, commits. | `coordinator.md` |
| **Spec author / reviser** | Writes or revises a behaviour node from the authored inputs. | `spec-author.md`, `spec-reviser.md` |
| **Implementer** | Writes the unit's implementation (everything in `gen/<id>/` outside `check/`) from the spec alone; never reads the checks. | `implementer.md`, `selective-code.md` |
| **Check writer** | Writes `gen/<id>/check/` from the spec alone; never reads the implementation. | `check-writer.md`, `selective-checks.md`, `port-tests.md` |
| **Adversarial reviewers** | Read everything, write nothing in the project but the evidence the tool writes for them; one attacks the code, one attacks the checks with `mutate`. | `adversary-code.md`, `adversary-checks.md` |
| **Adjudication reviewer** | A fresh agent that took no part in generating or reviewing the unit; before the lock, reads the coordinator's rulings against the node and reports those it disagrees with. | `adjudication-review.md` |

Each general brief is completed by the unit's target: a target supplies an
**addendum** to a brief (its file layout, citation forms, how to run its
checks) or, where a role is shaped differently for it, a **replacement**
brief, which must keep the same blindness. Each target's README lists, per
role, which it supplies. `briefs/README.md` lists the briefs and when each is
used.

The blindness rules are the point of the roles: implementer and check writer
each see only the spec, so a disagreement between them exposes a spec
ambiguity; no agent reads another agent's scratch directory. Agreement is
weaker evidence than disagreement: it shows that the text read the same way
to these two readers, not that the reading is right. Agents of one model
family share misreadings, as independently written programs have long been
measured to share failures, and on the project the method was developed with
two blind agents agreed on every check at first contact while a reviewer's
injected faults still passed those checks. Adequacy comes from the steps
after agreement: adversarial review and mutation testing.

The tool makes the views and records the split. `workspace <role> <unit>
--out <dir>` writes, outside the project, a directory holding exactly what
the role may read for the unit, laid out like the project so the tool runs
in it; the role's agent is pointed at that directory and nowhere else.
`collect <role> <unit> --from <dir>` copies back only what the role writes
(the implementation, or `check/`), refuses any other change made in the
workspace, and records in `gen/<id>/provenance.json` who produced each file
from which view. `lock` and `status --json` report whether every file of
the unit is covered by that record, from a view that held none of the other
side's files (below). The views, per role:

| Role (brief) | The view holds | It lacks |
|---|---|---|
| implementer (`implementer.md`) | the node; each dependency's node cut to its frontmatter, title and `## Contract`, for its dependencies transitively; the constraints in scope for the unit; the decision and upstream records the node links to (their `affects` names the node or one of its requirements, or the node names them in backticks), under `context/`; the implementation files of its dependencies, transitively (present so that the unit compiles and runs against them; the brief still has the role use them through their contracts only); the method, the general brief and the target's addendum or replacement, and the target's README, under `context/`; what the target's tree lays out besides `gen/` | the unit's existing implementation and its checks, every record of the unit, the dependencies' checks, records and requirements, holes, git history |
| selective implementer (`selective-code.md`) | as the implementer, and the unit's implementation files, and `context/failures.json`: the names and cited IDs of the failing checks of `redfirst.json` (or `recheck.json`) | the unit's checks and `redfirst.json` |
| check writer (`check-writer.md`), selective check writer (`selective-checks.md`) | as the implementer, and the unit's `check/` | the unit's implementation (an empty slot: the checks are run against it once both are collected) |
| porter of adversary checks (`port-tests.md`) | as the check writer, without the decision and upstream records, and with the unit's hole evidence directory under `context/` | the unit's implementation |
| adversaries (`adversary-code.md`, `adversary-checks.md`) | the whole `spec/`, and everything under `gen/` of the unit and its dependencies, records included | git history, other agents' scratch directories |
| adjudication reviewer (`adjudication-review.md`) | the node, its dependencies' contracts, the constraints in scope, the decision records the node links to, the hole records that touch the unit (or those `--holes` names) with their evidence, and `gen/<id>/mutation.json` | the rest of `gen/`, the coordinator's messages, other hole records |

`provenance.json` records who produced the unit's files (`collect`):

```
files    { "<unit-relative path>": { sha256, role, model, brief, view, at } }: for each file a
         collect copied in, its hash then, the role that produced it, the model identifier given
         (--model; null if none), the sha256 of the brief given (--brief; null if none), the
         view hash of the workspace it came from, and the time of the collect
views    { "<view hash>": { role, unit, created, files } }: each view an entry names: the role
         and unit it was made for, when, and the files it held when it was made
         ({ "<workspace-relative path>": sha256 }; a symbolic link by its target); the view
         hash is the sha256 of the sorted lines `<path> NUL <sha256>`
```

A collect replaces the entries of the files it produced (added or changed in
the workspace) and drops those of files it removed; a file it carried over
unchanged keeps its entry; the entries of the other role's files stay. The
blind split is **recorded** when every implementation and check file of the
unit has an entry with its current hash, of a role that writes it, whose view
is present and matches its hash, and whose view held no check file of the
unit (for an implementing role) or no implementation file of it (for a
check-writing role). Otherwise `lock` warns, naming the files without
provenance, the files changed since they were collected, and the views that
were not blind; it never refuses: a unit generated without workspaces locks
as before. `status --json` gives the same as `blindSplit` on each node
(`recorded`, `implFiles`, `checkFiles`, `missing`, `changed`, `unproven`,
`notBlind`, `invalid`; null for a unit with no `gen/<id>/`).

Where a target replaces a brief, its replacement takes the general brief's
place in the view (a target brief whose opening paragraph says it
**Replaces** the general brief's file); an addendum joins it. Which files
are implementation and which are checks is the protocol's rule (`check/`,
and the rest outside the records); the views name no target.

The lock is mechanical: the tool decides whether a unit may be locked, so it
does not matter who runs it. Independence is required of **adjudication**
instead. The coordinator decides which findings count, and a coordinator that
is wrong in a consistent direction would otherwise go unnoticed; so every
ruling is written down and read by an agent that did not make it.

## Full generation of a unit, step by step

A full generation with the whole evidence layer. A unit that takes less of
it leaves out the steps it does not take: without blind generation, one
agent, or agents not kept apart, write step 2; without adversarial review,
steps 3 to 5 are left out and the lock follows step 2.

1. **Spec.** An agent writes or revises the node from the authored inputs
   (decisions with their rulings, upstream sections, open holes, and the
   unit's `adv-` checks, which it promotes), verifies every vector by code it
   ran, and re-reads the node as an implementer and as a check writer.
2. **Implementation and checks, in parallel and blind to each other,** into
   a fresh `gen/<id>/` (the old one goes, `adv-` checks included now that they
   are promoted). The implementer reports every place the node promises
   something unclear; the check writer leaves a disagreeing check failing and
   reports it. A disagreement is adjudicated from the spec: regenerate the
   code, or fix the spec and regenerate what it touched. When the unit had a
   committed generation and its target offers comparison, run `compare
   <unit>` once the new code passes its checks, and rule on every unexplained
   difference and every B or C finding ("Comparing generations").
3. **Adversarial review** (below): one reviewer attacks the code with its own
   reference model, one runs `mutate` and attacks the checks with the
   survivors.
4. **Findings become hole records**, dismissed ones included; gap-closing
   checks join the checks as `adv-` files (`briefs/port-tests.md`); spec
   defects are fixed in the node.
5. **Adjudication review.** A fresh agent that took no part in steps 1–4
   reads the unit's ruled hole records against the node and reports the
   rulings it disagrees with (`briefs/adjudication-review.md`); the
   coordinator settles each disagreement with the owner.
6. **Lock** with a full lock, `lock <unit>`.

A target whose roles are shaped differently replaces the briefs of steps 2
and 3 with its own while preserving the same separation between roles.

Lessons from the project the method was developed with (one project, a
library; keep what fits yours):

- Timing checks measure CPU time, not wall-clock time, and must pass with
  several suites running at once.
- Every check run, mutant or comparison starts in its own process group, and
  the whole group is killed on timeout; a hung mutant otherwise keeps a core
  busy after its agent has finished. The tool does this; an agent that runs
  anything by hand does the same.
- An absolute claim in prose ("never", "no other error is raised", "does not
  depend on") is the commonest spec defect found. State the cases, or back the
  claim with a property check.
- Write invisible or ambiguous characters in vectors as escapes.

## Adversarial review

After implementation and checks first pass, fresh agents that see everything
(spec, code, checks) attack the unit. The node's `world` decides what counts
as a promised behaviour. A finding counts only with mechanical evidence:

| Target | Evidence | Outcome |
|---|---|---|
| Code violates a requirement | a failing check citing the requirement | check joins the checks as an `adv-` file; affected code regenerates |
| Checks miss a fault | a mutant of the code that the suite passes | a new `adv-` check citing the requirement |
| Spec leaves behaviour unpinned, and a caller could reasonably depend on it | two readings + an input that tells them apart | the owner pins it or leaves it outside the contract |

A check that asserts behaviour no requirement states is not a finding against
the code; it is a spec gap. A round that finds a fault in the code or a
defect in the node is followed, once the fault is regenerated or the node
fixed, by another round with fresh reviewers; a round that finds only gaps in
the checks is followed by porting the gap-closing checks, with no further
round. Then the adjudication review, then the lock. This full round is run
at most once per generation of a unit's code, for a unit whose risk calls for
it; a change to a locked unit gets the pass its tier names instead ("Running
a project").

## Mutation testing

The check adversary's instrument is a tool step: `mutate <unit>` generates
mutants of the unit's implementation, runs the unit's checks against each, and
records the outcomes. The mechanical work is the tool's; the judgment stays
with the agents, who classify the survivors and write the checks that kill
the ones that matter. It needs a target that offers mutation ("Targets"); for
a unit of any other target it refuses (exit 2).

- **Mutants** are single source-level edits of the implementation files,
  generated by the target's named operators (comparisons swapped, constants
  moved by one, conditions forced, guards deleted, and so on; each target's
  README lists its own). Implementation citations are never touched. Each
  mutant has a stable id derived from its file, position, operator and
  replacement (`cmp-3f2a9c1b`).
- **Semantic mutants.** Mechanical operators do not write the bugs a careful
  implementer makes; the adversary does, as `--extra <file.json>`: an array
  of `{ "id": "S01", "file": "<unit-relative path>", "find": "<exact text
  occurring once>", "replace": "<text>", "note": "<what bug this resembles>" }`.
  A `find` that does not occur exactly once is reported invalid, not run.
- **Running.** Each mutant runs in a copy of the unit and the units it depends
  on, outside the project (with what the target needs to run its checks
  there, linked rather than copied), with only the unit's checks, under a
  timeout of max(4 × the baseline, 30 s). Outcomes: `killed` (a check fails),
  `timeout` (counted as killed, recorded apart), `survived`, `invalid` (the
  mutated file is not well formed, or the unit does not load; not counted).
  The unmodified suite runs first, alone, and must pass; it runs again at the
  chosen `--jobs` concurrency, and if it fails there the command stops and
  says to lower `--jobs`. A mutant killed only by checks citing a constraint
  requirement (timing or memory checks) runs again alone; if it then passes,
  it is a survivor.
- **Selection.** By default every mutant; `--sample <n>` a seeded sample
  stratified over file × operator (`--seed`), extras always; `--only <ids>`
  exactly those; `--changed [--ref <ref>]` every mechanical mutant whose
  replaced text touches a line of an implementation file that differs from
  that file at the ref (default `HEAD`): the lines `git diff -U0` reports
  added or modified, all of a file the ref does not have, none for lines only
  deleted. It never samples (`--sample` with it is a usage error), extras
  still run, and the project must be inside a git repository. The changed
  set is recorded in `mutation.json` as `changed`; when no implementation
  line differs, the report says so and records an empty set, and when lines
  differ but no operator touches them it says so too and warns. Outcomes
  accumulate in `mutation.json` for the implementation and checks they were
  recorded for: a mutant with an outcome is not run again unless `--rerun`.
- **Classifying.** Each survivor is classed with `mutate <unit> --classify
  <id>=<class> [--note "..."]`: **equivalent** (no promised behaviour
  changes: say which behaviour the node does not state), **unpromised** (the
  mutant changes behaviour the node leaves unstated, a caller could depend on
  it, and the node should say: a spec gap, recorded as a hole), or **gap** (a
  requirement is violated and no check notices: it needs a killing check and a
  hole of class `check-gap`). `--list` lists every mutant with its outcome;
  `--show <id>` prints a mutant as a diff;
  `--materialize <id> <dir>` writes the mutated tree, so that the killing
  check can be written and seen to fail on the mutant and pass on the
  original.
- **Report.** Counts generated, run, invalid, killed, timeout and survived;
  the survivors grouped by class, unclassified first; the mutation score,
  killed ÷ (run − invalid − equivalent − unpromised); and how many generated
  mutants were not run. It exits 0 only when no survivor is unclassified and
  none is a gap. A `--changed` run also gives the changed lines and the
  counts of the changed set, lists only the survivors of the changed set and
  the extras, and decides its exit code by them alone. `lock --selective`
  refuses while the changed set is incomplete, or when every mutant of it is
  invalid ("Changing a requirement");
  every lock form warns (without refusing) when `mutation.json` is missing
  or stale, or has unclassified or gap survivors anywhere in the unit.

Gap-closing checks are written by an agent that saw the code, so they are not
blind. They are kept, in check files whose names start with `adv-`, and each
must be **promoted** at the node's next revision: the spec author or reviser
states what it checks as a vector or a property in the node, so that the next
full generation of the checks derives it from the spec alone. A full
generation may drop a unit's `adv-` checks only once they are promoted.

**After gap-closing checks.** An added `adv-` check file changes the check
hash, so every outcome in `mutation.json` goes stale and `mutate <unit>`
would run every mutant again. While the implementation files and the
existing check files are unchanged, a mutant they killed is still killed, so
less is enough: commit the round's `mutation.json` before the `adv-` files
are added (that commit is the record of the full run), then run
`mutate <unit> --only <ids>` with every survivor that record lists, whatever
its class (the classes of those that survive again are carried over), and
the `--extra` file for the semantic ones among them. The record is then
current, so the lock's warnings (missing, stale, unclassified, gap) are true
of it; its report counts the other mutants as not run, and the full run's
counts and score are read from the commit. When an implementation file or an
existing check file changed, every mutant is run again: machine time,
minutes to an hour per unit, not agent time. How often a full round is run
at all is in "Running a project".

`mutation.json` records the outcomes:

```
implHash      hash over the implementation files (outside check/)
checkHash     hash over the check files
baselineMs    wall time of the unmodified suite
operators     { "<operator>": mechanical mutants generated, per operator of the unit's target }
generated     mechanical mutants generated in all
mutants       [ { id, file, line, op, original, replacement, outcome, killedBy, class, note } ]: each mutant
              run; outcome killed | timeout | survived | invalid; killedBy the failing checks (at most
              5; for an invalid mutant, why); class null | equivalent | unpromised | gap
retained      [ { id, class, note } ]: classes of survivors whose outcomes went stale, kept until the
              mutant runs again
changed       null, or { ref, commit, ids, lines }: the changed set of the last `mutate --changed` run;
              ref as given and the commit it named, ids every mechanical mutant on a changed line,
              lines { "<file>": [[first, last], ...] } the added or modified lines of each
              implementation file that differs from the commit (a file the commit lacks: all of it)
```

When `implHash` or `checkHash` no longer matches, the outcomes are stale and
are discarded by the next run, the `changed` record with them; the class and
note of a survivor that survives again are kept. A run without `--changed`
keeps a current `changed` record.

## Changing a requirement

This section is about generated units; an in-place unit whose node changed
is reviewed instead ("Review and regeneration"). Any edit to a node's
normative text marks the whole unit `stale-body` ("Graph"), and its code is
regenerated in one of three tiers, from the cheapest to the most thorough.
A unit that takes none of the evidence layer is regenerated whole, as in
"Review and regeneration", and locked with a full lock. For a unit that
takes it, code is kept by default: the cheapest tier that applies is taken, and the code is replaced whole only when the
change or the drift since the last full lock rules the cheaper tiers out (how
to word an edit so that they stay open: `WRITING-SPECS.md`, section 9).

| Tier | Code | Checks | Evidence | Lock |
|---|---|---|---|---|
| **Selective patch** | only the files citing the changed requirements, rewritten by an implementer who sees them | only the checks citing the changed requirements | red-first: the new checks fail on the old code (`redfirst`); mutation of the changed lines: they reject near-misses of the new code (`mutate --changed`) | `lock --selective` (a patch) |
| **Blind reimplementation** | all of it, from the spec alone, by an implementer who never sees the old code | only the checks for the changed requirements; the rest stand | the comparison with the old generation (`compare`) | `lock`: no old code survives, so the patch counter returns to 0 |
| **Full regeneration** | all of it | all of them | the comparison with the old generation (`compare`) | `lock` |

Which tier:

- **selective patch** when `plan` says "selective path available" and no item
  of "When this path does not apply" (below) holds;
- **blind reimplementation** when the code should not be patched but the
  checks of the unchanged requirements can stand: the patch counter or the
  changed fraction is past its threshold, the change is a property over all
  inputs, a resource bound or a removal of behaviour, or the unit is past a
  warning threshold; and the `## Contract` section is unchanged and the lock has
  per-requirement hashes, so that `plan` can name the checks to regenerate;
- **full regeneration** when the `## Contract` section changed, the lock is
  an old lock, the checks themselves are in question (most requirements
  changed, mutation testing found the suite weak, `adv-` checks wait to be
  promoted into the node), or the unit has never been generated.

The two tiers that regenerate all the code end with a comparison of the new
generation with the old one ("Comparing generations", below); the rest of
this section is the selective patch. It regenerates only the checks and the
code that cite the changed requirements. The tool tells which requirements
changed, gates the path on red-first evidence and on the mutation of the
changed lines, and caps how far a unit may drift from its last full
generation.

**What the lock records.** Beside the node hash, `lock.json` records a hash of
each requirement's text (from its bold ID to the next requirement bullet or
heading) and of three sections: `contract` (the `## Contract` section, the
hash dependants record), `vectors` (the `## Vectors` section) and `other`
(everything else that is normative: frontmatter, title and introduction,
`## Decisions`, text in `## Requirements` outside the bullets). Requirement,
`vectors` and `other` hashes ignore trailing whitespace and runs of blank
lines; `## Open questions` is outside every hash. So `status` can say, for a
`stale-body` unit, which requirement IDs changed, were added or removed, and
which sections changed. A lock without `requirements` and `sections` (an old
lock) reads as `fresh` while its node hash matches; once the node changes,
what changed is unknown and the unit can only be fully regenerated. A full
lock always writes both.

Every edit to a requirement is first declared as one of:

- **clarification**: the text changes, the promised behaviour does not;
- **behaviour change**: some input now has a different promised outcome. The
  edit must come with at least one vector that tells old from new (the same
  rule as for resolving a hole).

Then:

1. **`plan <unit>`.** It prints the changed, added and removed requirement
   IDs; the checks whose citations name them ("checks to regenerate",
   file:line and name); the implementation citations naming them ("code to
   re-check"); whether vector data must be re-extracted (the `## Vectors`
   section changed); and a verdict. **Selective path available**, or **full
   regeneration required**, with every reason that applies: the `## Contract`
   section changed (and then which dependants to recheck after the lock); the
   lock is an old lock; the patch counter is at `maxPatches`; the cumulative
   changed fraction (below) exceeds `maxChanged`. A change to `other` text
   alone is not a reason: it is a clarification. On a full verdict, run a full
   generation and stop here.
2. **Regenerate the checks** for the changed requirements only: the checks
   `plan` lists, any reference-model rule or generator in the check helpers
   that encodes the old rule, and new checks for added IDs. The check writer
   sees the spec and the existing checks, never the implementation, and stops
   once the checks are written (`briefs/selective-checks.md`).
3. **`redfirst <unit>`** runs the regenerated checks against the existing,
   old code. It refuses unless the unit is `stale-body` with a lock that has
   per-requirement hashes, every implementation file (all of `gen/<unit>/`
   outside `check/`, except the records) is byte-identical to the lock, and
   the `## Contract` section is unchanged. Past `maxPatches` or `maxChanged`
   it still runs, saying that the selective path is closed: its record is then
   evidence for `lock --clarification` only. It records the check files it
   ran, by hash: the lock that follows requires the same ones. Each
   failing check is classified. It is an **assertion failure** when the check
   reached its verdict and the verdict was false: the check itself, or, for a
   check that failed through its sub-checks, every failing sub-check.
   Anything else is **errored**: a helper that fails before the unit is
   reached, a timeout, a cancelled sub-check, a failing setup step, a check
   file that does not load. The unit's target tells the two apart (each
   target's README says how). Only an assertion failure shows that the old
   code gave the wrong answer; an errored check may show only that the check
   is broken. It writes the evidence to `gen/<unit>/redfirst.json` and prints
   the failing checks, the errored ones under a heading of their own with the
   first line of their error, and a verdict, the first row that applies:

   | Verdict | Meaning | Next |
   |---|---|---|
   | **errored checks** | a check failed without reaching an assertion | the check itself may be broken; fix or explain before proceeding: have the check fixed and rerun `redfirst`, or, where the old code makes a correct check fail before its assertion, `redfirst <unit> --accept-errored "<reason>"` |
   | **unrelated failures** | an assertion failure cites none of the changed IDs | the regenerated checks broke something, or the old code was already wrong; do not proceed selectively until it is explained |
   | **captured** | every changed ID is cited by an assertion failure, or has a recorded reason (`--uncaptured`) | step 4 |
   | **partly captured** | some changed IDs are captured, others neither captured nor given a reason | get a distinguishing check written for the others and rerun; where one needs none (only reworded), `redfirst <unit> --uncaptured <ID>="<reason>"` |
   | **not captured** | no check fails | a clarification: `lock --clarification <unit>` (step 7); a behaviour change: the checks did not capture it, so get a distinguishing check written, or regenerate the whole unit |

   Errored checks come first: while a check may be broken, neither a capture
   nor an unrelated failure can be read from the run. `--accept-errored
   "<reason>"` runs the checks again and counts the errored checks as failing
   (toward captured and unrelated failures alike), recording the reason in
   `redfirst.json`; `lock --selective` prints it, with the accepted checks,
   before it writes the lock. It is for the legitimate case only: the old
   code returns something the check rejects by failing before its assertion,
   and the reason says why. A declared clarification that comes out captured
   was a behaviour change after all, or the code was already wrong: treat it
   as a behaviour change. `--uncaptured <ID>="<reason>"` (repeatable)
   records why a changed requirement needs no failing check; the reason is
   recorded in `redfirst.json` and printed by `lock --selective`, like an
   accepted error, and the tool does not judge it.
4. **Regenerate only the code that cites the captured requirements** (its
   implementation citations; `plan` lists them). The implementer sees the
   spec, the existing implementation files, and the names of the failing
   checks from `redfirst.json`, with their expected-versus-actual output on
   request, never check source; it is responsible for the whole file it
   rewrites (`briefs/selective-code.md`).
5. **Run the whole unit's checks.** All green, including everything unrelated
   to the change.
6. **`mutate <unit> --changed`** runs every mechanical mutant (no sample)
   whose replaced text touches a line of an implementation file that differs
   from the commit holding the previous locked generation (`--ref`, default
   `HEAD`; so the patch is not committed before its lock), plus any
   `--extra` mutants. Red-first showed that the new checks reject the old
   code; this shows that they reject near-misses of the new code, which a
   patch written against a handful of failing check names can pass with room
   to spare. Every survivor on the changed lines is classified, by the
   coordinator or by a fresh check adversary, never by the agent that wrote
   the patch; a `gap` gets a killing check, ported as an `adv-` file, and the
   run is repeated (the check hash changed). An added `adv-` check file is the
   one change of the check files the red-first record allows.
7. **A narrow adversarial pass** aimed at the changed requirements (code and
   checks), the adjudication review of its rulings, then the lock:
   `lock --selective <unit>` after a captured change, `lock --clarification
   <unit>` after a clarification (no code changed, so no step 6; the
   not-captured `redfirst.json` of step 3 is its evidence).

The lock forms:

| Form | When | Code changed? | `patches` | `changed` |
|---|---|---|---|---|
| `lock` | after a blind reimplementation or a full regeneration | all of it | reset to 0 | reset to `[]` |
| `lock --regenerated "<reason>"` | the node unchanged, the code regenerated (a code fault) or checks added | all of it, or the files regenerated | reset to 0; same when no implementation file changed | reset to `[]`; same when no implementation file changed |
| `lock --selective` | behaviour change captured red-first | only what failed | + 1 | grows |
| `lock --clarification` | text changed, behaviour did not | none | same | same |
| `recheck` | a constraint changed, or a dependency (its contract, or its node behind an unchanged contract) | none | same | same |

`lock --selective` refuses unless there is a `redfirst.json` recorded for the
node as it now stands whose verdict was captured (errored checks, unrelated
failures, partly captured and not captured are refused alike), the check
files are the ones that run recorded (only `adv-` check files may have been
added), an implementation file differs from the lock (a patch is a change of
the code), the `## Contract` section is unchanged since the lock, the
cumulative changed fraction does not exceed `maxChanged`, the patch count
would not exceed `maxPatches`, the mutation of the changed lines is complete,
and the full check passes. The mutation is complete when `mutation.json` is
current for the implementation and the checks as they stand, carries the
changed set of a `mutate --changed` run taken against a commit whose
implementation files are the ones `lock.json` records, gives every mutant of
that set an outcome, and none of them is a survivor left unclassified or
classed `gap`, and not every one of its mutants is invalid (a set whose every
mutant fails to load tests nothing); the refusal says which of these fails
and the command to run. When lines changed but no mutation operator touches
them, the set is empty: the lock says so and warns. Where every other lock
form only warns about mutation evidence, this one refuses: a patch is the
cheapest tier, and the mutation of the lines it touched is what stands in for
the full adversarial review it skips. Before writing the lock it prints the
classified survivors of the changed set (id, file:line, original →
replacement, class, note), or that all of the changed-line mutants were
killed, so that the rulings are in the record of the lock. It warns, without
refusing, when an implementation file changed that cites none of the changed
IDs, and lists those files. It writes the new lock with `generation.patches`
one higher and the changed IDs added to `generation.changed`, and deletes
`redfirst.json` (every lock form deletes it: the evidence belongs to the
change the lock concludes); `mutation.json` stays. For a unit whose node is
unchanged it needs, instead of `redfirst.json`, the `recheck.json` of a
failing recheck (after a constraint change or a dependency's change),
recorded for the node and the check files as they stand: the failing recheck
is the red-first evidence. `lock --clarification` refuses unless the unit is
`stale-body` with a lock that has per-requirement hashes, the `## Contract`
section is unchanged, every implementation file is byte-identical to the lock
(check files may have changed), a `redfirst.json` recorded for the node and
the check files as they stand has the verdict not captured, and the full
check passes; it leaves `generation` as it was, since a clarification is not
a patch.

**Thresholds.** `generation.patches` counts the selective patches since the
last full lock; `status` shows a non-zero count in the unit's detail and warns
at or above `warnPatches` (default 3), and a selective path is closed beyond
`maxPatches` (5). `generation.changed` is the set of requirement IDs the
selective patches since the last full lock changed, added or removed. The
**cumulative changed fraction** is the size of that set united with the IDs
changed now, divided by the number of requirements in the node now: `status`
and `plan` warn at or above `warnChanged` (0.25), where rebuilding the code
(a blind reimplementation) is advised, and above `maxChanged` (0.40) the
selective path is closed. A project overrides any threshold in
`spec/config.json`, for example `{ "selective": { "maxPatches": 4 } }`; an
unknown key or an out-of-range value is a graph error.

**When this path does not apply**, take one of the other two tiers and run
the full adversarial review. The tool closes the path itself for the first
three; the rest are judged by the coordinator before step 2:

- the `## Contract` section changes (dependants are rechecked regardless);
- the unit is at `maxPatches`, or the cumulative changed fraction is above
  `maxChanged`;
- the lock is an old lock, without per-requirement hashes;
- the requirement is a property over all inputs (round trip, split
  independence, "no other error is raised"): a finite check can pass on code
  that violates it;
- the requirement is a resource bound (time, memory);
- the change removes behaviour, so that old checks may all still pass;
- the unit is past `warnPatches` or `warnChanged`, with a rebuild of its code
  due anyway. Code that survives many edits accumulates history; a clean rebuild
  from the spec is the remedy, and that it still passes is evidence that the
  spec pins the behaviour as far as the checks reach.

Passing checks only prove what the checks cover (on the project the method
was developed with, the adversarial reviews of fully green suites found
gaps, and a full mutation run of each of four units whose suites were green
found 24 mutants, of about 3,500, that violated a requirement and passed),
so steps 6 and 7 are not optional; the tool enforces step 6.

**A target without mutation or comparison.** The tiers are the same for a
unit whose target does not offer mutation or comparison ("Targets"), with two
differences: a selective patch skips step 6 (the lock says so, and rests on
the red-first evidence, the full check and the narrow adversarial pass), and
a blind reimplementation or a full regeneration has no comparison with the
old generation, so the full adversarial review carries that weight. The
target's README says which adversary's pass replaces them.

An illustrative case: a blind check for `PRICE-TAX-3` disagrees with the
code; the owner rules on the reading; the node's text is clarified with a
vector that tells the readings apart. `plan pricing` lists `PRICE-TAX-3`
as changed, two checks and one code location citing it, and "selective path
available". The `PRICE-TAX-3` checks are regenerated; `redfirst pricing`
reports them failing on the old code: captured. The one file of `pricing`
whose implementation citations name `PRICE-TAX-3` is regenerated; the whole
suite passes; `mutate pricing --changed` runs the 14 mutants on the lines the
patch changed: 13 are killed, and the coordinator classes the survivor, a
`<=` where `<` cannot differ for the amounts the code reaches, as equivalent;
a narrow adversarial pass on `PRICE-TAX-3` finds nothing, the adjudication
reviewer agrees with the rulings, and `lock --selective pricing` prints
that classification, takes the patch counter from 0 to 1 and
`generation.changed` to `[PRICE-TAX-3]`, and ends by listing `invoice`, now in
`recheck` because `pricing` changed behind its unchanged contract;
`recheck invoice` passes, and only its dependency hashes change. Had
the owner only reworded `PRICE-TAX-3`, `redfirst` would have found nothing
failing and `lock --clarification pricing` would have left both alone
(`invoice` would still be rechecked once: a clarification changes the node).

`redfirst.json` records the run of the regenerated checks against the old
code:

```
nodeHash           the node hash the run was made for
changed            requirement IDs changed, added or removed since the lock
failing            [ { name, file, ids } ]: the failing checks the verdict counts, each with its file
                   and the IDs it and its failing sub-checks cite: the assertion failures, and the
                   errored checks too when they were accepted
errored            [ { name, file, ids, error } ]: every failing check that did not reach an
                   assertion; error is the first line of its message, at most 200 characters
acceptedErrored    null, or the reason given with --accept-errored (recorded only when a check errored)
captured           the IDs in changed that at least one check in failing cites
unrelatedFailures  names of the checks in failing that cite none of the changed IDs
uncapturedReasons  { "<REQ-ID>": reason }: changed IDs no failing check captures, each with the
                   reason given with --uncaptured
checkFiles         { "<unit-relative path>": hash }: the check files the run ran
checkHash          the hash over those files (as mutation.json's checkHash)
```

A `redfirst.json` without `errored` (written before errored checks were told
apart) or without `checkFiles` (written before the check files were recorded)
is not evidence: `lock --selective` and `lock --clarification` ask for
`redfirst` to be run again.

`recheck.json` records a failing `recheck`: `nodeHash`, `checkHash` and
`implHash` of what it ran, `failing` (the failing checks, as in
`redfirst.json`), `findings` (the failing constraint checks, one line each),
and the `constraints` and `deps` it was in recheck for.

## Comparing generations

A blind reimplementation or a full regeneration replaces all of a unit's
code. The old generation is still at hand: the unit's files as of the last
commit. `compare <unit>` runs the two generations against each other to show
that the difference in behaviour is exactly the difference in the spec. It
compares the generation committed at a git ref (`--ref`, default `HEAD`)
with the working tree, materialising the old one with git into a temporary
directory; both run against the working tree's versions of the units they
depend on. It needs a target that can run a unit's checks in a copy of the
project ("Targets"); for a unit of any other target it refuses (exit 2). For
a target without comparison cases it runs B and C and skips A and the bench,
with a note.

**Changed requirements** are the IDs whose text differs between the old
generation's `lock.json` and the node now, added and removed IDs included.
When the old lock is an old lock (no per-requirement hashes), every
requirement counts as possibly changed, and the report says so.

Three cross-checks:

| Cross-check | Runs | A failure |
|---|---|---|
| **A. behaviour** | every comparison case of the new generation against each generation, each in its own process, comparing canonical outcomes | a case whose outcome differs is **explained** when one of the requirement IDs it names changed, **unexplained** otherwise: the behaviour changed where the spec did not |
| **B. old checks on new code** | the old generation's checks against the new implementation | a failing check that cites only unchanged IDs is a **finding**: the new code broke something that was pinned. Failures citing a changed ID are expected and listed apart |
| **C. new checks on old code** | the new checks against the old implementation | a failing check citing only unchanged IDs is a **finding**: the new suite asserts something the spec did not promise, or the old code had a fault nobody caught. Failures citing a changed ID are expected: they are the red-first signal |

The **comparison cases** are written by the check writer from the spec
alone, in a file of `check/` whose form the target defines. Each case has a
name, the requirement IDs it exercises, and a way to run it against a unit;
the cases depend only on a seed and a count (`--seed`, default 1; `--cases`,
default 2000), since the same cases are run against both generations. A
case's **outcome** is what it returns, or the error it fails with, serialised
canonically by the target, so that equal behaviour gives equal text. Without
comparison cases, cross-check A is skipped with a note, and B and C still
run.

**Bench.** A target may let the cases file also declare benchmarks: each
runs at each of its sizes in both generations, alone, measured in CPU time
(the minimum of 5 runs after a warm-up). A new generation more than twice as
slow as the old at the largest size gets a slowdown note in the report, never
a failure: resource bounds are the checks' business.

The verdict is **clean** (no unexplained difference, no B or C finding) or
**differences to rule on**, with the counts; only clean exits 0. A first
generation (no implementation at the ref) has nothing to compare. Every
unexplained difference and every B or C finding becomes a hole record
(`found-by: differential`): either the behaviour is pinned, with a new
requirement and a vector that tells the readings apart, or it is declared
outside the contract. A C finding that is an old fault nobody caught is a
resolved `code-fault`: the new generation is the remedy.

**Whole units are selected, never merged.** After the rulings the new
generation is kept as a whole. If the rulings find it wrong, it is
regenerated; it is never repaired by taking files, or behaviour, from the old
one. The old generation stays in git history, and `compare --ref <commit>`
compares against it again at any time. A full `lock` warns when the unit
replaces a committed generation and there is no `compare.json` for the node
and implementation as they stand.

An illustrative case: `pricing` has taken three selective patches and
`PRICE-TAX-3` changes again. `plan` would allow a fourth, but the change is a
property over all inputs, so the coordinator takes a blind reimplementation:
the `PRICE-TAX-3` checks are regenerated, the implementation files are
removed and written afresh by an implementer who sees only the spec, and the
whole suite passes. `compare pricing` reports 2000 cases, 1987 the same, 12
explained (all naming `PRICE-TAX-3`) and one unexplained: an order with no
lines now totals `0` where it failed with an error before, and the
node says nothing about it. B and C each report one expected failure (the
old and the new `PRICE-TAX-3` checks) and no finding. The owner pins the
empty-order case in `PRICE-TOTAL-4` with a vector; once the checks carry it,
`compare` is clean and `lock pricing` takes the patch counter back to 0.

`compare.json` records the comparison:

```
oldRef, oldCommit  the ref compared against and the commit it named
nodeHash, implHash the node and the new implementation the comparison was made for
changed            the requirement IDs changed, added or removed since the old generation's lock
allChanged         true when the old lock had no per-requirement hashes (everything counts as changed)
a                  { skipped, cases, same, explainedTotal, unexplainedTotal, explained: [names, at
                   most 50], unexplained: [ { name, ids, old, new }, at most 50 ] }
b, c               { expected, findings }: failing checks { name, file, ids } of the old checks on the
                   new code (b) and of the new checks on the old code (c)
bench              [ { name, sizes, oldCpuUs, newCpuUs, ratio, slowdown } ]
verdict            clean | differences to rule on
```

## Running a project

These rules are the coordinator's, across units and sessions; the tool
enforces none of them (steps: coordinator brief, "Sessions, the owner and the
method").

**The project before the method.** A defect or gap in the tool, a brief or
this protocol, met while working on a project, is written down and the
project's work continues; it is fixed at once only if it stops a unit from
being locked or makes a gate or a report say something false, and the rest
waits for a time the owner chooses for method work. It is written as a line
`Method gap: <what failed, how, what was done instead>` in the message of the
commit of the step where it was met (`git log --grep='^Method gap:'` lists
them). Reason: on the project the method was developed with, the tool was
fixed each time a use showed a gap, and over one long session grew to more
than twice the size of the product while no product behaviour was added.

**Evidence in proportion to risk, behaviour first.** The loop is the method;
the evidence layer is chosen per unit, by what a fault in the unit would
cost. The coordinator proposes, and the owner decides, which of its
instruments a unit takes; a unit whose faults are cheap to find and fix may
take none, and an in-place unit takes none of the tool's until it is
regenerated. Before the evidence for locked units is deepened, a thin slice
of the project's riskiest behaviour (often behaviour over time, or between
parties) works end to end as units of its own, even with few requirements.
The full adversarial round (both reviewers; every mechanical mutant, where
the target offers mutation) is done at most once per generation of a unit's
code (a full generation or regeneration, a blind reimplementation), for a
unit that takes it, and repeated only after a round that found a fault in
the code or a defect in the node; a change to a locked unit gets what its
tier requires (below) and no more; after gap-closing `adv-` checks are added, only the
round's survivors are run again ("Mutation testing"). Reason: evidence about
the units that exist says nothing about behaviour no unit has; on the project
the method was developed with, leaf units had about five lines of checks per
line of code and two full mutation rounds while its riskiest behaviour had no
unit.

**A decision that blocks does not wait in a batch.** A decision or hole that
needs the owner and stops a unit from being generated or locked is put to the
owner when it first blocks, on its own, with the options, the evidence for
each, what each costs and the coordinator's recommendation; every report to
the owner lists the blocking items first, with how long each has blocked. An
answer the owner adopts on trial is `decided`; its record says what
observation would reopen the choice, and the commit message says it is on
trial. Reason: on the project the
method was developed with, one decision put to the owner inside long batches
of other questions kept a unit stale, and the project's check failing, for ten
days.

**An outside measure of progress.** A project names a measure its own checks
do not supply (a conformance suite it does not own, interoperation with
another implementation, a scenario a user can run) as the package script
`progress`, which runs it and prints its value; until there is one, `progress`
prints `no outside measure yet`, and getting one is early work. Reason: checks
written from the project's own spec show that the code agrees with the spec,
not that the product works with anything outside it.

**A report with a fixed first line.** At the end of each working session the
coordinator reports first the product behaviour added: requirements newly
locked in units that implement product behaviour (checks added to locked units
do not count) and the value of `progress`, or in plain words that none was
added. Then the units not fresh, since when and why; what waits for the owner,
blocking items first, since when; and roughly where the agent effort went (the
product, evidence about existing units, the method and the tool). The report
is the message of the session's last commit, where the next session reads it.
Reason: checks can stay green and evidence grow through a session that adds
nothing a user can run.

**Fresh is the resting state.** No unit is left other than `fresh` between
sessions unless the session report names it, with the commit that made it so
and the reason. A node revision that waits for the owner is finished, its
requirements following a working default recorded as a `needs-owner` decision
so that the unit is reviewed or generated, and locked; or it is kept out of the node, as
the proposed `## Resolution` of an open hole of class `decision` or
`upstream-gap` (which does not block) named in the node's `## Open questions`
(which no hash covers). Either way `status` shows the unit fresh and `check`
passes while the question is open. Reason: a half-changed unit costs every
later session the work of finding out its state, and a failing project check
reports nothing else.

**What each kind of change costs**, summarised from "Review and
regeneration", "Changing a requirement" and "Full generation of a unit, step
by step". The node edit that starts a change is the coordinator's or a spec
reviser's; every lock is followed by `recheck`. The first two rows are the
loop alone; the others are a generated unit with the evidence layer.

| Change | Roles spawned | Tool steps |
|---|---|---|
| Review of an in-place unit | none required: the coordinator reviews, or has a person or an agent review | `plan`, `suspect`, `review`, `check`, `lock` |
| Generation or regeneration without the evidence layer | spec author or reviser (for a new or revised node); implementer and check writer | `suspect`, `review`, `check`, `lock` |
| Full generation, or full regeneration | spec author or reviser; implementer and check writer, blind; both adversaries, one round, and another only after a round that found a fault in the code or a defect in the node; porter of adversary checks; adjudication reviewer | `suspect`, `review`, `workspace`, `collect`, `check`, `compare` (when a generation is committed and the target compares), `mutate` (every mutant), `mutate --only` (the survivors, after porting), `lock` |
| Blind reimplementation | selective check writer; implementer; both adversaries, not narrowed; porter; adjudication reviewer | `plan`, `suspect`, `review`, `workspace`, `collect`, `check --allow-unlocked-changes`, `compare`, `mutate`, `lock` |
| Selective patch | selective check writer; selective implementer; both adversaries, narrowed to the changed requirements; porter if a check is accepted; adjudication reviewer of the new rulings | `plan`, `suspect`, `review`, `redfirst` (captured), `check --allow-unlocked-changes`, `mutate --changed`, `lock --selective` |
| Clarification | selective check writer; both adversaries, narrowed; adjudication reviewer of the new rulings | `plan`, `suspect`, `review`, `redfirst` (not captured), `lock --clarification` |

## Commands

```
node <workflow>/tools/specgraph.ts --root <project> [--json] <command>
```

| Command | Does |
|---|---|
| `init --target <name>=<module path> [--target ...] [--default <name>]` | set up the spec root: create `spec/nodes`, `spec/constraints`, `spec/decisions` and `gen`; copy the protocol's constraint and each named target's constraint library into `spec/constraints/`; write `spec/config.json` (each module path, given relative to the current directory, written relative to the spec root; `--default`, else the first target named, as `defaultTarget`; other keys kept); add the `spec` script to the nearest `package.json` above the current directory; append `node_modules/` and `.upstream/` to the repository's `.gitignore`; run each target's `init` hook (files at the spec root, ignore lines, notes: `WRITING-TARGETS.md`); print each step, then `status`. A file that exists and differs is reported as `kept`, never overwritten; a module under `node_modules` or one that does not load is refused, before anything is written. Idempotent: a second run prints `init: nothing to do`; without `--target` it redoes the setup of the targets the config names |
| `doctor` | check the setup, one line each (`ok`, `FAIL`, `note`); exit 1 if one fails: the Node version; git, and the spec root inside a repository; `spec/config.json` present and each target module loading (the loader's error if not); a default target where a node or constraint names none; each target's `doctor` hook (its packages or runtime); a constraint file naming a target the config does not configure; constraint copies that differ from the libraries (a note) |
| `status [--verbose]` | unit staleness (`missing`, `stale-body`, `stale-dep`, `recheck`, `drift`, `changed`, `fresh`; `drift`: nothing a generated unit was locked against changed, but its files differ from the lock; `changed`, the same of an in-place unit: its code or check files changed since its lock, named, `code changed since review: <file> (<change>), ...`, which waits for a review and a lock; an in-place unit whose node changed is `stale-body` with the reason `needs review or regeneration`; `missing` for an in-place unit reads `no spec/locks/<id>.json: not reviewed and locked yet`; each in-place unit has the note `in place: code <paths>; checks <paths>` or `...; no checks (none run for this unit)`; the summary counts `changed` only in a project with an in-place unit, and `to review, then lock (in-place units; plan <id> lists what changed): ...` lists those `missing`, `stale-body` or `changed`, apart from `to (re)generate`); for a `stale-body` unit, the requirement IDs changed, added and removed and the sections changed; for a `recheck` unit, the constraints changed and the dependencies changed without changing their contract; patch counts and changed-fraction warnings, graph validation, build order, authored records and open holes; the review summary (`reviews: N links, S suspect, U never reviewed`) and a warning per suspect link (ten at most, then `and N more: run suspect`); size warnings: a behaviour node longer than `limits.nodeLines` lines (default 1400) and one of its requirements longer than `limits.requirementChars` characters (default 2000), both set in `spec/config.json`; `--json` also gives each node's `world` and `placement` (`in-place` or `generated`; for an in-place unit also `code` and `checks`, as the node writes them), each unit's `changes`, `staleDeps` and `recheckDeps`, the `limits` and the `reviews` counts. An unreadable `spec/reviews.json` is an error |
| `check [id...] [--allow-unlocked-changes] [--no-tests]` | constraint checks and the unit's checks (default: every unit in `gen/` and every in-place unit); a locked unit whose files differ from `lock.json` fails (HAND-EDIT), a unit holding a symlink fails (SYMLINK), and so does a unit in which a declared check never reports a result. An in-place unit (`check <id> (in place)`) is checked against the constraints that apply to it ("Behaviour node format"), its checks are run when its node has `checks:` (without, the row reads `none  tests  ...  none: an in-place unit without 'checks' has no checks to run` and does not fail), and files changed since its lock are a note, not a failure (`note: code changed since review (spec/locks/<id>.json): <file> (<change>), ...; review it, then lock <id>`). `--no-tests`: the constraint checks only, nothing in `check/` is run (what a blind implementer runs). What else a target reports here (bounds, states, traces): its README |
| `plan <id>` | read-only, for a `stale-body` unit: the changed, added and removed requirement IDs, the checks to regenerate, the code to re-check, whether vector data must be re-extracted, and the verdict (selective path available, or full regeneration required, with the reasons and the dependants to recheck). For an in-place unit (`plan <id> (in place): stale-body, needs review or regeneration`): the changed, added and removed IDs and sections, the checks citing them, the code citing them, the files changed since its lock, the dependants to recheck when the contract changed, and `verdict: review the code citing these requirements, then lock` (no tier, no thresholds; `--json`: `placement`, `verdict: "review"`, `changedFiles`); for an in-place unit in another status, what to do (for `changed`: review the changed files against the node, then lock) |
| `redfirst <id> [--accept-errored "<reason>"] [--uncaptured <REQ-ID>="<reason>" ...]` | after the checks for the changed IDs were regenerated and before any code is: run the unit's checks against the old code, classify each failing check as an assertion failure or errored, write `gen/<id>/redfirst.json` with the check files it ran, print errored checks / unrelated failures / captured / partly captured / not captured (exit 1 on the first two and on partly captured); refuses unless the unit is `stale-body`, its implementation files match the lock and its contract is unchanged (past the thresholds it runs, as evidence for a clarification only). `--accept-errored` counts the errored checks as failing and records the reason; `--uncaptured` records why a changed ID needs no failing check. Refuses an in-place unit (exit 1; see `workspace`) |
| `lock [--selective \| --clarification \| --regenerated "<reason>"] <id>` | write `gen/<id>/lock.json`, only if `check <id>` passes and no blocking hole is open for the unit. Full lock: resets the generation, but keeps it when the node is unchanged since the lock and no implementation file differs from it; with the node unchanged since the lock and files differing from it, refused unless `--regenerated` says why (recorded as `regenerated`). `--selective`: needs a captured `redfirst.json` for the current node and check files (or, with the node unchanged, the `recheck.json` of a failing recheck for the current check files), a changed implementation file, an unchanged contract, the thresholds, and a complete mutation of the changed lines (a current `mutation.json` whose `changed` set, taken against the commit holding the locked generation, has every outcome, not all of them invalid, and no unclassified or `gap` survivor); prints that set's classified survivors before it writes the lock; adds a patch. `--clarification`: needs no implementation file changed, an unchanged contract, and a not-captured `redfirst.json` for the current node and check files; keeps the generation. Every form warns, without refusing, when `mutation.json` is missing, stale, or has unclassified or gap survivors; the full form also when the unit replaces a committed generation and has no `compare.json` for the node and implementation as they stand, or one whose verdict is not clean. Every form ends by listing the dependants now in `recheck` or `stale-dep` because of the unit, and the `recheck` command to run, then runs the checks of every locked unit that depends on it (transitively): exit 1, the lock written, when one fails. For a unit whose target lacks mutation or comparison, the warnings and the mutation gate about it are left out Every form warns about each suspect link (`suspect`) to the unit's node or one of its requirements, and locks all the same. The lock of a generated unit removes a `spec/locks/<id>.json` left by its in-place past. **An in-place unit** takes the plain form only (`--selective`, `--clarification` and `--regenerated` are refused, exit 1: `refusing to lock <id> --selective: <id> is an in-place unit. --selective, --clarification and --regenerated are lock forms of generated code in gen/<id>/ (...); an in-place unit is reviewed (plan <id>), then locked with: lock <id>`); it needs no graph error, no blocking hole and `check <id>` passing (citations, the constraints that apply, its checks when it has any), whatever changed since its previous lock; it prints what the review cleared (`reviewed: first lock: every requirement (N): ...`, or `reviewed: requirements changed X; added Y; removed Z`, and `reviewed: code changed since the previous lock: <file> (<change>), ...`), then `locked <id> in place: spec/locks/<id>.json (N files, M tests passed)` (or `no checks`), and writes `spec/locks/<id>.json`: the lock's fields, `files` keyed by spec-root-relative path, `inPlace: true` and `reviewed: { requirements, files }`; the suspect-link warnings, the dependants to recheck and their checks follow as for any lock |
| `recheck [id...]` | after a constraint changed, or a dependency (its contract, or its node behind an unchanged contract): run the constraint checks and the unit's checks; on success rewrite only the lock's constraint and dependency hashes, on failure print what failed, write `gen/<id>/recheck.json` (the evidence `lock --selective` needs with the node unchanged) and leave the lock (default: every unit in `recheck` and `stale-dep`, in build order, those whose recheck a dependency caused only once it is fresh). An in-place unit: the hashes are rewritten in `spec/locks/<id>.json`; a failure writes no `recheck.json` and reads `recheck <id> (in place)  FAILED — review the code below against the node and its dependencies, edit it, then lock <id> (or regenerate the unit):`; a unit whose code changed since its lock is refused (`its code changed since review: ...; review it, then lock <id>`) |
| `mutate <id> [--sample <n>] [--seed <s>] [--only <id,...>] [--rerun] [--jobs <n>] [--extra <file.json>]` | (units whose target offers mutation; any other, and an in-place unit, is refused, exit 2) mutation testing of the unit's checks: generate the mechanical mutants (and the extras), run the selected ones not yet run for this implementation and these checks (`--jobs`, default 2, in parallel; the baseline first, alone and at that concurrency), confirm alone those killed only by timing or memory checks, write `gen/<id>/mutation.json`, report counts, score and survivors; exits 1 while a survivor is unclassified or a gap |
| `mutate <id> --changed [--ref <ref>] [--rerun] [--jobs <n>] [--extra <file.json>]` | every mechanical mutant (never a sample) on a line of an implementation file that differs from the commit at `<ref>` (default `HEAD`), and the extras; records the changed set as `changed` in `mutation.json`; reports the changed lines, the changed set's counts and survivors; exits 1 while a survivor of the changed set (or an extra) is unclassified or a gap. Needs git |
| `mutate <id> --classify <mutant>=equivalent\|unpromised\|gap [--note <text>] ...` | record the class (and note) of survivors in `mutation.json`, then report |
| `mutate <id> --show <mutant>` \| `--materialize <mutant> <dir>` \| `--list` | print a mutant as a unified diff \| write the mutated tree (the unit, its dependencies, and what the target adds to run its checks there) into `<dir>`, outside the project \| list every mutant generated for the implementation as it stands, with its outcome when it has one (the ids for `--only`) |
| `compare <id> [--ref <ref>] [--cases <n>] [--seed <s>]` | (units whose target can run checks in a copy of the project; any other, and an in-place unit, is refused, exit 2; for a target without comparison cases, A and the bench are skipped with a note) compare the generation committed at `<ref>` (default `HEAD`) with the working tree: changed requirements; A, the comparison cases (default 2000, seed 1) against both, explained and unexplained differences; B, the old checks on the new code; C, the new checks on the old code; the bench; write `gen/<id>/compare.json`; exits 0 only when clean (and for a first generation, with nothing to compare) |
| `trace <REQ-ID \| path[:line]>` | requirement ↔ code and checks (an in-place unit's files by their spec-root-relative paths) |
| `impact <id...>` | blast radius of a decision, upstream record, hole, requirement or node id: requirements, checks and code files (in-place ones included) |
| `holes [--owner] [--all]` | open holes by class, with applied and pending units (`--all`: resolved too; `--owner`: what needs the owner) |
| `fetch-upstream [name...]` | clone the sources in `spec/sources.json` at their pinned commits into `.upstream/<name>/` |
| `suspect [--strict]` | the links of standing records whose target changed since the record's last review (record, field, target, `changed since reviewed`, the first line of the target's text now, and who last reviewed the record and why), then the links never reviewed, by record, then what is not checked (the links of records that no longer stand, links whose target does not exist). Exit 0 when nothing is suspect, 3 when a link is; never-reviewed links alone exit 0, or 4 with `--strict`; 1 when `spec/reviews.json` cannot be read. Writes nothing |
| `review <record-id>... --by <role> --reason "<text>"` | stamp each named record's links (a decision, upstream record or hole) at their targets' hashes as they stand, replacing its stamps, and record the role, the reason and the time as its last review in `spec/reviews.json`; refuses, stamping nothing, an id that is not a record, or a record with a link whose target does not exist |
| `review --baseline --by <role> --reason "<text>"` | stamp every link of a standing record that has no stamp yet, never a suspect one, and drop the stamps of records that no longer exist: for adopting the stamps in a project that has records |
| `workspace <role> <unit> --out <dir> [--holes <id,...>]` | write into `<dir>` (new or empty; inside the project it is refused, and it belongs outside the repository too, where version control does not see it and nothing of the repository lies beside it) exactly what `<role>` may read for the unit ("Roles": `implementer`, `selective-code`, `check-writer`, `selective-checks`, `port-tests`, `adversary-code`, `adversary-checks`, `adjudication-review`), as plain files laid out like the project, with what the unit's target lays out to run its checks (its tree), and the manifest `specgraph-workspace.json` (the files it holds, with their hashes, and the view hash); lists the files. `--holes`: the hole records an adjudication reviewer reads (default: every hole touching the unit). `workspace`, `collect`, `redfirst`, `mutate` and `compare` refuse an in-place unit: `refusing to run <command> for <id>: it is an in-place unit (code: <paths>), and <command> is about generated code in gen/<id>/. An in-place unit is reviewed and locked (plan <id>, review, then lock <id>); to regenerate it, remove 'code' and 'checks' from its node and run a full generation into gen/<id>/` (exit 2 for `mutate` and `compare`, 1 for the others) |
| `collect <role> <unit> --from <dir> [--model <id>] [--brief <file>]` | for a role that writes (implementing or check-writing): refuse, listing them, if files changed in the workspace other than the role's own (`gen/<unit>/` outside `check/`, or `check/`) and the tool's records there; otherwise make the unit's files of that side what the workspace holds (removing those it lacks) and record each file produced in `gen/<unit>/provenance.json` ("Generated unit layout") |
| `upstream-hash <name>:<path> <a>-<b>` | sha256 of lines a..b of `.upstream/<name>/<path>`, for upstream records |

A target may add commands; each target's README lists its own (the `tla`
target adds `fetch-tools` and `diagram`). They exist only in a project whose
`spec/config.json` names the target.

`--json` gives machine-readable output; `-h` prints the usage: the commands
above and those of the targets the project at `--root` configures (none
outside a project, or in one without targets). Two more tools
take `--root` too: `specgraph-svg.ts` draws the graph as an SVG, and
`specgraph-explorer.ts [out.json]` writes `spec/explorer-data.json`, the data
for an interactive viewer page (units, constraints, requirements with their
code and checks, decisions, upstream records, holes). From this repository's root, use `rust/engine/spec/specgraph <command>` for the existing graph.
For a separate project initialized with `init`, use the generated `npm run spec -- <command>` script
([setup guide](ADOPTING.md#4-set-up-the-spec-graph)).

The tool needs Node 22.18 or later (it runs through type stripping) and no
package at run time (the development dependencies in `workflow/package.json`
are for its own tests and type check); `fetch-upstream`, `mutate
--changed` and `compare` also need `git`; `compare` needs the project to be
inside a git repository, since the previous generation of a unit is read
from its history, and so does an in-place unit, whose paths must lie inside
the repository that holds the spec root. A target may need more (a compiler, a model checker, a
runtime for it); its README says what, and what fails without it.

## Status

What the tool enforces today, for every target (each target's README lists
what it enforces besides):

- **graph validity**: frontmatter and required sections of every node and
  record, unique and well-formed IDs, `depends` that exist and have no cycle
  and stay within a target, a node's `target` and the keys its target
  defines, a constraint's `targets`, `affects`, `about` and `applied`
  references that resolve, evidence files that exist, decision statuses,
  hole classes and `world` values from the fixed lists, `blocks-reason`
  where an open hole overrides its class, upstream sources listed in
  `spec/sources.json`, `spec/config.json` thresholds and target settings,
  upstream hashes against the clones when present;
- **targets as configured**: only the targets `spec/config.json` names are
  loaded, each refused with its cause (a module that is missing, under
  `node_modules`, fails to load, has no factory as its default export,
  implements another interface version, calls itself by another name, or
  claims a command or evidence directory another target claims), and a node
  of a target that is not configured is a graph error;
- **staleness** by node hash and by the contract hash of each dependency,
  `recheck` when an in-scope constraint changed since the lock or a
  dependency's node changed behind an unchanged contract (by the dependency
  node hashes the lock records), and, per requirement and per section, what
  changed in a `stale-body` node;
- the **constraint checks** a target mechanises, including **traceability in
  both directions**, plus the unit's checks; the constraints that apply are
  those whose `targets` include the unit's, and an in-scope requirement no
  check mechanises is reported as manual;
- **lock refusal** while `check` fails or a blocking hole (by class, or by
  override) is open for the unit; and, for a full lock of a unit whose node is
  unchanged, while files differ from the lock without `--regenerated` and a
  reason, which the lock records;
- **checks that ran**: a run that ends before its declared checks report
  fails the check, whatever its exit status;
- the **selective path's gates**, each refusal listed under "Changing a
  requirement": the red-first record (byte-identical old code, assertion
  failures told from errored checks, the captured IDs, the check files run;
  for `lock --selective` captured, every changed ID captured or given a
  recorded reason, for the node and check files as they stand, `adv-` files
  aside; for `lock --clarification` not captured, with no implementation
  change), or with the node unchanged a failing `recheck` record; a changed
  implementation file for `lock --selective`; an unchanged contract; the
  thresholds; the warning for changed files citing none of the changed IDs;
  and, for a target with mutation, the complete mutation of the changed lines;
  the accepted errors and recorded reasons, and the changed set's classified
  survivors, printed before the lock;
- **recheck** without regeneration ("Graph"), refusing on drift, on a
  dependency that is not fresh, or on failure (recorded in `recheck.json`);
  the dependants listed, and their checks run, transitively, after every lock;
- **hand-edit detection** against `lock.json`, with the records
  (`lock.json`, `redfirst.json`, `recheck.json`, `mutation.json`,
  `compare.json`, `provenance.json`) and the targets' evidence directories outside it: `check`
  fails (HAND-EDIT) and `status` shows `drift`; and no symlink under a unit;
- **in-place units** ("Behaviour node format"), for a target with the
  capability: the graph errors of `code:` and `checks:`; the lock in
  `spec/locks/<id>.json`, plain form only, recording what changed since the
  previous lock as `reviewed`; staleness by the same hashes, with `changed`
  (not `drift`) when their code or check files differ from the lock, which
  `check` reports without failing and `recheck` refuses; the constraints that
  apply (traceability, any other only when its `scope` names the unit;
  `TRACE-1` only with `checks:`); and the refusal of `workspace`, `collect`,
  `redfirst`, `mutate` and `compare`;
- **mutation testing**, for a target with mutation, as far as it is
  mechanical ("Mutation testing": mutants, extras, sample, copies, baseline,
  timeout, outcomes, confirmation, staleness, score, changed set); and
  `lock`'s warnings about missing, stale, unclassified or gap evidence;
- **generation comparison**, for a target with comparison ("Comparing
  generations": the old generation from git, the three cross-checks, the
  bench note, the verdict); and the full `lock`'s warning when a committed
  generation is replaced without a clean comparison;
- **blind views, and their record**, for roles run through `workspace` and
  `collect`: each view holds only what its role may read ("Roles"); a
  collect takes back only the role's own side and refuses any other change;
  `provenance.json` records, for each file, the role, model, brief hash and
  the files its view held; `lock` and `status --json` report whether the
  split is recorded (a warning, never a refusal);
- **review stamps** on the links of decisions, upstream records and open
  holes ("Authored nodes"): a link whose target changed since the record's
  last review is suspect, listed by `suspect` and warned about by `status`;
  `review` stamps one named record at a time (and `--baseline` only links
  never stamped); superseded and withdrawn records, their successors and the
  links to them; size warnings past `limits`;
- **impact, trace, plan and hole queries**, and **fetch-upstream**;
- **process hygiene**: every check run, mutant and comparison runs in a
  process group of its own, which is killed when the run ends or times out,
  so nothing a check started outlives it;
- in the tool's own tests, the **separation of the core from the targets**
  (`tools/check/separation.test.ts`; "Targets" says what it checks).

What is convention, carried by the briefs and the coordinator, not enforced:

- the declaration of an edit as a clarification or a behaviour change, and
  the items of "When this path does not apply" that the tool cannot see
  (properties over all inputs, resource bounds, removed behaviour), the
  choice between the three tiers, and that a full lock follows only a blind
  reimplementation or a full regeneration;
- in the selective path: that the checks were regenerated by an agent who did
  not read the code (the tool sees only that the implementation files are
  unchanged when `redfirst` runs), that only the code citing the failing
  requirements was regenerated (`lock --selective` warns about other changed
  files but accepts them), and the narrow adversarial pass before the lock;
- in a blind reimplementation: that the implementer saw neither the old code
  nor its history (the tool sees only the comparison);
- that a review stamp means the record was read against its targets and
  rewritten where it no longer held: the tool records who stamped it and
  why, not what was read; and that a size warning is acted on;
- that a reason given with `--accept-errored`, `--uncaptured` or
  `--regenerated` is true (the tool records it, and prints the first two; it
  does not judge them), and so that code locked with `--regenerated` was
  regenerated, not edited by hand;
- that a blind implementer runs `check --no-tests`, never the checks (the
  tool offers the switch; it cannot see who runs what);
- that the lock of an in-place unit follows a review of its code and checks
  against the node (the tool records what changed since the previous lock,
  not that anyone read it);
- the judgment over the tools' evidence: the classification of every
  survivor (the tool sees that a class was given, not that it is right; on
  the selective path, that it was not given by the agent that wrote the
  patch), the semantic mutants, the killing check and the `check-gap` hole
  for every gap, the ruling on every difference `compare` reports, and that
  the new generation is kept whole; `lock` warns about missing evidence but,
  except for the changed lines of a selective patch, does not refuse;
- which instruments of the evidence layer a unit takes; and, for a unit that
  takes the adversarial loop, the rule that it is locked only after a round
  that finds no fault in the code and no defect in the node;
- the rules of "Running a project": which method gaps are fixed at once, the
  order of units and the depth of evidence, when the owner is asked, the
  outside measure, the session report, and that units are left fresh;
- the blindness between roles beyond what a workspace holds: the tool shows
  what each view contained and who produced each file from which view, not
  what an agent read outside its workspace (the project, the git history, the
  workflow directory, another workspace), nor that a recorded model or brief
  is the one actually used; and for roles not run through workspaces, all of
  it (implementer never reads checks, check writer never reads
  implementation, adversaries write nothing in the project but
  `mutation.json` through `mutate`, the adjudication reviewer sees no
  coordinator messages), with the same blindness in a target's replacement
  briefs;
- that every ruling is recorded as a hole, and the adjudication review;
- the promotion of `adv-` checks;
- what each decision status and each `world` value means, and that
  `world: open` is backed by a decision record.
