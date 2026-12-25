# Briefs

*About this document: it is written for the agents, and the people directing them, who use the spec-graph method. Its instructions are the method's own, addressed to a reader who has chosen to follow it.*

Task briefs for the roles of the workflow (`../README.md`, "Roles"). Each is a
template: the coordinator fills in the placeholders (`<workflow>`,
`<project-root>`, `<unit>`, `<node-file>`, `<dependencies>`, `<scratch-dir>`,
`<target-addendum>`, `<target-dir>` where a target's brief uses it, and any
brief-specific ones listed in its header) and
hands the result to a fresh agent. Each header says who spawns the brief,
what to fill in, and what the role may and may not read.

The briefs in this directory name no implementation language or formalism.
Every unit is built for a target (`../README.md`), and what depends on it
(how the unit's files are laid out, how requirements are cited, how checks
are written and run, which constraints apply) is in the target's briefs,
below.

## Roles

| Role | Writes | Blind to |
|---|---|---|
| coordinator | the spec's authored records and holes, the locks, the commits; spawns every other role | nothing |
| spec author | a new behaviour node, and decision records for the choices it had to make | `gen/` |
| spec reviser | an existing node, to absorb rulings, decisions, holes, promoted `adv-` checks or a dependency's changed contract | `gen/` |
| implementer | the implementation files of a unit | the unit's checks |
| check writer | the checks of a unit | the unit's implementation (it uses the unit only through its contract) |
| code adversary | nothing in the project: failing checks of its own, as evidence | nothing in the unit |
| check adversary | nothing in the project but the mutation record, through the tool: semantic mutants, survivor classes, killing checks | nothing in the unit |
| adjudication reviewer | nothing: a report | the coordinator's messages, any agent's report, `gen/` but the mutation record |

The selective variants of the implementer and the check writer
(`selective-code.md`, `selective-checks.md`) and the porting of adversary
checks (`port-tests.md`) are the same roles, narrowed.

Blindness rules, common to all briefs and to every target's briefs:

- the implementer never reads checks;
- the check writer never reads the implementation (it uses the unit through
  its contract and runs it);
- adversaries read everything but write nothing in the project, except the
  evidence the tool writes for them (`mutation.json`, through `mutate`);
- a selective implementer may see failing check names and expected-versus-actual
  output, never check source;
- the adjudication reviewer took no part in the unit and sees the node and the
  hole records, not the coordinator's messages;
- nobody reads another agent's scratch directory; files are handed over by the
  coordinator.

## General briefs

| Brief | Role | Used when |
|---|---|---|
| `../ADOPTING.md` | coordinator | first: running the local tool or setting up a separate project |
| `coordinator.md` | coordinator | always: the playbook of the session that runs the workflow, the review and lock of in-place units included |
| `../WRITING-SPECS.md` | spec author, spec reviser, coordinator, adjudication reviewer | whenever a node, decision, upstream record or hole is written, edited or reviewed: how to word spec text, with a checklist |
| `spec-author.md` | spec author | a new behaviour node is written (full generation, step 1), including a node for existing code that stays in place |
| `spec-reviser.md` | spec reviser | an existing node absorbs rulings, decisions, holes, `adv-` checks to promote or a dependency's changed contract (full generation, step 1; the node edit before "Changing a requirement", when delegated) |
| `implementer.md` | implementer | full generation, step 2, in parallel with the check writer; the implementation of a blind reimplementation |
| `check-writer.md` | check writer | full generation, step 2, in parallel with the implementer: the checks, and the comparison cases where the unit's target supports comparison |
| `adversary-code.md` | code adversary | full generation, step 3, each round; narrowed in "Changing a requirement", step 7; may use `compare` against an earlier generation |
| `adversary-checks.md` | check adversary | as `adversary-code.md`, alongside it: runs `mutate`, writes semantic mutants, classifies every survivor, writes a killing check for each gap; in "Changing a requirement", steps 6–7, works from `mutate --changed` and classifies the changed set's survivors the coordinator has not |
| `port-tests.md` | check writer | full generation, step 4: accepted adversary checks join the unit's checks as `adv-` files |
| `adjudication-review.md` | adjudication reviewer | full generation, step 5, and "Changing a requirement", step 7: the coordinator's rulings, read against the node, before the lock |
| `selective-checks.md` | check writer | "Changing a requirement", step 2: new checks (and comparison cases) for the changed IDs `plan` lists, written but not run; the coordinator then runs `redfirst` (selective patch) or, after the implementation is rewritten, `compare` (blind reimplementation) |
| `selective-code.md` | implementer | "Changing a requirement", steps 4–5: rewrite the files citing the requirements `redfirst` captured; also the files a failing `recheck` names, after a constraint change or a dependency's change behind its contract |

## Target briefs: addenda and replacements

A target supplies its briefs in its own `briefs/` directory, in one of two
forms per role:

- **Addendum**: a file with the same name as the general brief
  (`<target>/briefs/implementer.md`). It says how the role's work is done
  for the target: file layout, citation forms, how to run, typecheck or
  model-check, the conventions of its check library, the commands of its
  evidence. It is read together with the general brief and changes neither
  what the role may read nor what it must deliver. The coordinator pastes
  it whole in place of the general brief's `<target-addendum>`; for a role
  the target has no addendum for, it writes "none". An addendum may use the
  placeholder `<target-dir>` (the absolute path of the target's directory),
  which the coordinator fills in too.
- **Replacement**: a brief that takes the place of a general brief, for a
  role the target shapes differently. It opens with a line naming the
  general brief(s) it replaces for this target, and restates the blindness
  rule of that role. The coordinator spawns it instead of the general brief,
  filling in its placeholders, `<target-dir>` included.

An addendum may also add to the coordinator's playbook (`coordinator.md`):
the steps that are different for the target's units. The coordinator reads
the addenda of every target its project uses before starting. Each target's
README lists, per role, "addendum" or "replaced by".
