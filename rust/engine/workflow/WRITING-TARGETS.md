# Writing a target

*About this document: it is written for the agents, and the people directing them, who use the spec-graph method. Its instructions are the method's own, addressed to a reader who has chosen to follow it.*

The protocol (`README.md`) names no implementation language. A **target**
says how units of one language or formalism are built and checked; a node
names it with `target:`. This is for whoever writes a target: what it must
provide and why, what is optional, and how a project declares it. The
[Rust target](../targets/rust/README.md) is configured for this repository's graph.
The [text target](examples/text-target/README.md) is walked through at the end.

The tool loads the targets a project names in its `spec/config.json` and no
other; it has none built in. A target is a module that implements the
interface in `tools/target-api.ts` ("The interface", below); writing one
needs no change to the tool.

## What stays in the core

The core owns the unit directory `gen/<id>/`; the rule that the
**implementation is every file outside `check/`** and the **checks are
`check/`**; the records `lock.json`, `redfirst.json`, `recheck.json`,
`mutation.json` and `compare.json`; every hash ("the contract changed" is
the hash of the `## Contract` section, never a parse of it); staleness,
`plan`, the red-first verdicts, the lock forms and their gates, `recheck`,
hand-edit detection, holes, `trace` and `impact`; and traceability
(`TRACE-1` to `TRACE-3`), computed from the citations the target reports. A
target reports facts; the core decides whether a unit may be locked.

## What a target must provide

**Files.** Which files of `gen/<id>/` it analyses as implementation and as
checks (the split by `check/` stands), and its **evidence directories**,
unit-relative and written only by the tool (the `tla` target's `traces/`):
the core excludes them from every hash and from hand-edit detection. Two
targets may not claim the same directory.

**Citations, in both directions.** For each file, the requirement IDs it
cites and where: an implementation citation on the code that exists because
of a requirement; a none-citation for a requirement that needs no code of its
own, with its reason, and the place it must stand; a check citation for each
declared check, naming the IDs it checks; skipped checks, shown but not
counted. Give the core the three forms as text, which it quotes in its
messages, and report placement errors (a none-citation in the wrong file) as
findings under `TRACE-2`. Without citations `plan` cannot name the checks and
code a change touches, and the selective path is closed.

**Running checks, one outcome per declared check.** Run the unit's checks
under the host's supervisor (a process group of its own, killed whole on exit
or timeout) and return a result for every check the files declare:

| Outcome | Meaning | Why the gates need it |
|---|---|---|
| `pass` | the check reached its verdict and it was true | — |
| `assertion` | the check reached its verdict and it was false | the only red-first evidence that old code gave a wrong answer; a mutant kill |
| `errored` | anything else: a helper failed, a file did not load, a timeout, a cancellation | may be a broken check; red-first stops on it (`errored checks`) |
| `not-run` | declared, but no result came back | a run that ended early must not pass; `check` fails the unit |
| `skipped` | declared as skipped | shown by `trace`, counted nowhere |

Tell assertion from errored as the language does (`ts`: code
`ERR_ASSERTION`; `tla`: a counterexample is an assertion failure, a parse or
evaluation error is errored).

**Constraints.** A library of constraint files with `targets: [<name>]`,
each saying what it costs, and the IDs the target checks mechanically, with
one line each on how; an in-scope ID nothing mechanises is reported as
manual. A target may mechanise the protocol's traceability rule under IDs of
its own (the `tla` target's `TLA-7`).

**An implementer-only run.** The constraint checks that need no check files
(type checks, import rules, scans), for a blind implementer's `check <unit>
--no-tests`.

## Hooks a target may provide

- **Node keys**: frontmatter keys only its nodes take, each with a kind and a
  help line, and semantic validation of them (the `tla` target's `models`
  must name units). A key of another target is a graph error.
- **Contract**: read the `## Contract` section for its own checks (the `ts`
  target holds the unit's exported names to the declared ones); absent, the
  contract is prose.
- **Dependencies between targets**: whether a unit may depend on a unit of
  another target, as the message that refuses it (asked of the dependant's
  target, then of the dependency's); absent on both, only units of the same
  target. The reference targets keep code and models apart.
- **Status notes** ("modelled by <unit>"), **status fields** that
  `status --json` adds to each node, and **trace notes** that `trace <ID>`
  prints under a requirement; **settings** from its key in
  `spec/config.json`; a **file outside any unit** for `trace <path>`.
- **Added checks**: check files that may be added after a red-first run
  and still let the selective lock through (the killing checks of mutation
  gaps, `adv-` files for the `ts` target); absent, no check file may be
  added.
- **Setup** (`init`, `doctor`): what `init` sets up for the target besides
  copying its constraint library and naming it in `spec/config.json`, as a
  plan the core carries out and reports: files to create at the spec root
  (a configuration file its checks need), top-level fields of a JSON file
  to set (created when absent), lines for the repository's `.gitignore`,
  and notes for what is left to the adopter (a download, a choice for the
  owner). The core never overwrites what exists and differs: it reports it
  as `kept`. And the target's own lines of `doctor`, each `ok`, `fail` or
  `note` (its packages resolve, its runtime is installed, its tools are
  fetched). Both are given the spec root, the directory of the target's
  module and the target's settings. Absent, `init` does only the core's part
  and `doctor` checks nothing of the target. The `ts` target writes its
  compiler configuration and makes `gen/` ES modules, and checks its
  packages; the `tla` target ignores its tools directory and notes
  `fetch-tools`, and checks for a runtime and the fetched tools. Its
  `ADOPTING.md`, "Setup", says what `init` does for it.

## Optional capabilities

| Capability | Provides | Without it, the core |
|---|---|---|
| tree | prepares a copy of the project to run a unit's checks in (the `ts` target copies its project files and links its packages); `workspace` lays out the same in a role's view | refuses `mutate` and `compare` (exit 2); a workspace holds `spec/`, `gen/` and `context/` only |
| mutation | operator names; mechanical mutants of implementation files, never on citations, with stable positions; whether a mutated file is well formed and whether the unit loads | refuses `mutate`; prints no mutation warnings at lock; `lock --selective` rests on red-first and the full check, and says so |
| comparison | the name of its cases file in `check/`; a job that runs the cases and writes `{ cases: [{ name, ids, out }] }` with canonical outcomes; optionally a bench job | runs cross-checks B and C when it has a tree, and skips A and the bench with a note |
| commands | commands of its own (`fetch-tools`, `diagram`) | — |
| in-place units (`inPlace: true`) | `analyze`, `findings` and `runChecks` accept a unit whose `node.inPlace` is set (a node with `code:`, `README.md`, "Behaviour node format"): its code is `inPlace.code`, its checks `inPlace.checks` (spec-root-relative file paths, directories expanded; `gen/<id>/` does not exist), a none-citation counts in any of its code files (never `counts: false`), and its checks run from the spec root; rules a target states about the layout of `gen/<id>/` (an entry file held to the contract, say) do not apply to it | a node of the target with `code:` is a graph error naming the target |

Their evidence uses the protocol's records (`mutation.json`,
`compare.json`), so the gates stay in the core.

## Declaring targets in a project

A project names the targets it uses in `spec/config.json`:

```json
{
  "targets": { "text": "workflow/examples/text-target/target.ts" },
  "defaultTarget": "text"
}
```

`targets` maps a name, the one nodes and constraints use (lowercase letters,
digits and hyphens, starting with a letter), to a module path resolved
against the spec root. `defaultTarget` is the target of a node without
`target:` and of a constraint without `targets:`; it is required when any
omits them (`no 'target', and spec/config.json names no "defaultTarget"`). A
top-level key equal to a target's name is that target's settings, passed to
its `loadConfig`.

**Loading.** For each entry the tool loads the module synchronously (so a
target may not use top-level await), calls its default export, a
`TargetFactory`, with the host and the name, and checks the result. Each
refusal is an error of `spec/config.json` that starts
`target '<name>': ` and names the cause: the module does not exist, is under
`node_modules` (the runtime does not strip types there: copy the target into
the repository, as for `workflow/`), fails to load (the first line of the
error, such as a missing package), has no default export that makes the
target, implements another `api` version than `TARGET_API`, or calls itself
by another `name` than the config gives it; and the errors its factory
returns. Two targets claiming one command or evidence directory, and a
`defaultTarget` that is not a loaded target, are errors too. A node whose
target is not configured is a graph error (`no target named '<x>' is
configured (spec/config.json "targets")`); with no `targets` at all, every
node is one (`no target is configured …`), and the commands that run a
unit's target refuse.

**What a target gets from the core.** A target imports nothing of the core
at run time: it imports `tools/target-api.ts` with `import type` only (that
module re-exports the core types a target needs: `BehaviourNode`, `Spec`,
`FileAnalysis`, `Citation`, `Finding`, `CommandContext`, `RunResult` and
others), and writes `api: 1` rather than importing `TARGET_API`. The
services it needs come through the `host` its factory receives: running a
process under the supervisor (synchronously, asynchronously, or a batch at a
given concurrency), a unit's files, the requirement ID syntax and its
parser, `sha256`, `listFiles`, `relTo` and `cmp`. Small pure helpers it
keeps its own copies of. The tool's tests check this
(`tools/check/separation.test.ts`).

## Briefs

The general briefs (`briefs/`) state each role's inputs, blindness, outputs
and report. A target supplies, per role, an **addendum** (its file layout,
citation forms, how to run and type-check, its check-library conventions) or
a **replacement** brief where the role is shaped differently, which must
restate the same blindness (the `tla` target's model author, property
writer and model adversary). Its README lists, per role, which it supplies.
The briefs live in the `briefs/` directory beside the target's module: an
addendum under the general brief's file name, a replacement under a name of
its own whose opening paragraph says it **Replaces** the general brief(s),
by file name in backticks. `workspace` reads them that way to put the
role's briefs in its view.

## The interface

The type is the tool's API, and the tool is written in the language of the
`ts` target, so it is shown in that language; a target's module is written
in it too, since the tool loads it, but the units it builds need not be.
The block abridges the comments of `tools/target-api.ts`, which is the
definition; the core types it re-exports are summarised at the end.

Illustration (target `ts`):

```ts
// workflow/tools/target-api.ts — imported by targets with `import type` only.
export const TARGET_API = 1;
export type TargetFactory = (host: Host, name: string) => Target | { errors: string[] };
export interface Target {
  readonly api: typeof TARGET_API;           // refused at load when it differs (a target writes `api: 1`)
  readonly name: string;                     // the name the config gives it; refused when it differs
  readonly description: string;              // one line, for status and --help
  readonly runner: string;                   // how checks run, for the report
  readonly runnerInRecords?: boolean;        // whether `check --json` run records name the runner
  readonly evidenceDirs: readonly string[];  // unit-relative dirs the target writes, never hashed
  readonly constraintLibrary: string;        // dir (relative to the module) of its constraint files
  readonly mechanised: Readonly<Record<string, string>>; // requirement ID → how; others in scope are manual
  // Nodes
  readonly nodeKeys?: Readonly<Record<string, NodeKey>>;
  readNodeKeys?(fm: ReadonlyMap<string, string | string[]>, report: (message: string) => void): Map<string, unknown>;
  validateNode?(node: BehaviourNode, spec: Spec, report: (message: string) => void): void;
  contract?(section: { text: string; line: number }): { names: string[]; errors: string[] };
  dependencyError?(dependant: BehaviourNode, dependency: BehaviourNode): string | null; // null: allowed
  statusNotes?(node: BehaviourNode, spec: Spec): { target?: string; notes: string[] };
  statusFields?(node: BehaviourNode, spec: Spec): Record<string, unknown>;       // status --json, after `target`
  traceNotes?(node: BehaviourNode, requirementId: string, spec: Spec): string[]; // under a requirement in trace
  readonly addedChecks?: { allows(rel: string): boolean; files: string; added: string };
  // Traceability (both directions)
  analyze(unit: UnitView, opts: { scan: boolean }): FileAnalysis[];   // citations + findings per file
  readonly citationForms: CitationForms;                               // words of the core's messages
  traceFile?(abs: string, rel: string, inCheck: boolean): FileAnalysis | null; // a path outside any unit
  // Constraint checks and runs
  findings(units: UnitView[], opts: { implOnly: boolean }): Map<string, TargetFindings>;
  runChecks(unit: UnitView, opts?: { timeoutMs?: number }): ChecksRun;  // synchronous, under the supervisor
  // Optional capabilities
  loadConfig?(raw: unknown, root: string): { config: unknown; errors: string[] };
  readonly tree?: TreeCapability;
  readonly mutation?: MutationCapability;
  readonly comparison?: ComparisonCapability;
  readonly commands?: Readonly<Record<string, TargetCommand>>;
  readonly inPlace?: boolean;                // reads in-place units (node.inPlace: their code and checks, where they are)
  // Setting up a project
  init?(ctx: SetupContext): InitPlan;        // what `init` sets up besides the constraint library
  doctor?(ctx: SetupContext): DoctorLine[];  // the target's own lines of `doctor`
}
export interface SetupContext { root: string; moduleDir: string; config: unknown } // config: its settings
export interface InitPlan {
  files?: { path: string; content: string }[];  // spec-root-relative; written when absent, else reported
  json?: { path: string; fields: Record<string, unknown>; create?: Record<string, unknown> }[]; // fields set when absent
  ignore?: string[];                            // .gitignore lines, added when absent
  notes?: string[];                             // printed as `note:` lines
}
export interface DoctorLine { status: 'ok' | 'fail' | 'note'; message: string } // fail: doctor exits 1
export interface NodeKey { kind: 'bool' | 'list' | 'nodes' | 'requirements' | 'mapping'; help: string }
export interface CitationForms {
  cites: Readonly<Record<'req' | 'req-none' | 'test' | 'skipped-test' | 'suite', string>>; // TRACE-3 wording
  missingCheck: string;   // TRACE-1; `{unit}` and `{id}` are filled in
  missingImpl: string;    // TRACE-2; likewise
}
export interface TargetFindings { byRequirement: Map<string, Finding[]>; warnings: Finding[] }
export interface UnitView { id: string; root: string; dir: string; node: BehaviourNode | null; spec: Spec;
  analyses?: FileAnalysis[] }    // dir: gen/<id>/, absolute (absent for an in-place unit); analyses: when the core already made them
export type Outcome = 'pass' | 'assertion' | 'errored' | 'not-run' | 'skipped';
export interface CheckResult { name: string; file: string; ids: string[]; outcome: Outcome; error: string }
export interface ChecksRun {     // results: one per check that reported, plus a `not-run` per declared check that did not
  results: CheckResult[]; ok: boolean; stopped: string | null; message: string; files: string[];
  counts: { tests: number; pass: number; fail: number }; output: string; failed: string[];
  report?: string[]; details?: Record<string, unknown>[] }
export interface TreeRun { status: 'pass' | 'fail' | 'timeout'; exit: number | null; ms: number;
  failing: CheckResult[]; suspect: boolean }
export interface TreeCapability {
  prepare(projectRoot: string, dest: string): void;  // what the checks need besides gen/ in a copy
  checks(treeRoot: string, unit: string): { files: string[] } | { error: string };
  run(treeRoot: string, files: string[], timeoutMs: number): Promise<TreeRun>;
  runHint(dir: string, unit: string): string;        // how a person runs the checks in a copy at dir
}
export interface MutantEdit { id: string; file: string; line: number; op: string; start: number; end: number;
  original: string; replacement: string; note: string; problem: string }
export interface MutationCapability {
  readonly operators: readonly string[];                  // keys of mutation.json `operators`
  sources(root: string, unit: string): Map<string, string>; // the files mutants are made of
  readonly sourceFile: string;                            // 'an implementation file', for refusals
  mutants(sources: Map<string, string>): MutantEdit[];    // stable ids, never on a citation
  problem(file: string, text: string): string;            // '' when a mutated file is well formed
  loads?(treeRoot: string, unit: string, file: string): Promise<string>; // '' when the mutated unit loads
}
export interface Job { args: string[]; out: string }      // a node process run under the supervisor
export interface ComparisonCapability {
  readonly casesFile: string;
  cases(treeRoot: string, unit: string, seed: number, count: number, out: string): Job; // { cases: [{ name, ids, out }] } | { error }
  bench?(treeRoot: string, unit: string, seed: number, count: number, out: string): Job; // { bench: [...] | null } | { error }
}
export interface TargetCommand { usage: string; async: boolean; flags?: readonly string[];
  run(ctx: CommandContext, extra: Record<string, unknown>, spec: () => Spec,
      options: ReadonlyMap<string, string>): Promise<RunResult> | RunResult }
export interface Host {  // what the core lends a target
  runSupervised: typeof runSupervised; runSupervisedAsync: typeof runSupervisedAsync;
  runSupervisedBatch: typeof runSupervisedBatch; unitFiles(root: string, id: string): Map<string, string>;
  parseIdList(s: string): { ids: string[]; rest: string }; ID_SOURCE: string; sha256(data: string | Buffer): string;
  listFiles(dir: string): string[]; relTo(root: string, abs: string): string; cmp(a: string, b: string): number;
}
// Re-exported from specgraph.ts (types only), among others:
// FileAnalysis: { abs, rel, inCheck, isTest, imports, findings: { req, line, message }[], citations: Citation[],
//                 warnings: { line, message }[] }
// Citation: { kind: 'req' | 'req-none' | 'test' | 'skipped-test' | 'suite', ids, line, name, note,
//             template?, counts? }        // counts: false — shown by trace, not counted
// BehaviourNode: { id, file, depends, requirements, contractLine, contractNames, keys, world, target,
//                 code, checks, inPlace: { code, checks } | null, ... }   // inPlace: an in-place unit's files
// Spec: { root, nodes, constraints, requirements, targetList, defaultTarget, targetConfig, ... }
```

## The example target, walked through

`examples/text-target/` is a complete target in about 300 lines, small
enough to read in one sitting; the tool's own tests drive the core with it.
Its units are plain text: the implementation is the `*.txt` files of
`gen/<id>/` outside `check/`, and the checks are `check/*.checks` files of
one check per line. Its files:

- `target.ts`: the module a project names. Its default export is the
  factory; it imports `../../tools/target-api.ts` with `import type` only,
  and uses the `host` for everything it needs of the core.
- `run.ts`: the checker, which the target runs as a process of its own
  under the host's supervisor; it prints one JSON line of results.
- `constraints/text.md`: its constraint library, one constraint with
  `targets: [text]` and one requirement, `TXT-1` (every implementation line
  is at most 80 characters).
- `README.md`: the unit's form, in a table.

**Citations.** `analyze` reads every file of the unit through
`host.unitFiles`. In an implementation file a line `req: ID, ID` is an
implementation citation and `req-none: ID — why` a none-citation, which
counts only in `main.txt` (elsewhere the citation gets `counts: false`, and
`findings` reports it under `TRACE-2`). In a check file each line
`ID[, ID]: <verb> <text>` is a check citation (`skip ID: …` a skipped one),
its name the whole line. The IDs are parsed with `host.ID_SOURCE` and
`host.parseIdList`, so they follow the protocol's ID syntax.
`citationForms` gives the words the core's traceability messages use
(`no check line in gen/{unit}/check/ cites {id}`).

**Checks.** `findings` reports `TXT-1` per line over 80 characters;
`mechanised` lists `TXT-1` and the three `TRACE` IDs. `runChecks` runs
`run.ts` with `host.runSupervised`, giving it the unit's directory and
those of the units it depends on (a check reads their text too). The
checker answers each line: `contains`, `lacks`, `has` (a line equal to the
text) or `agrees` pass or fail as an assertion; a malformed line or an
unknown verb is errored; a `stop` line ends the run, so the checks after it
come back as `not-run`, which the target adds for every declared check that
reported nothing. Capabilities: a `tree` whose `prepare` copies nothing,
`mutation` with one operator, `drop` (delete one implementation line), and
in-place units (the `*.txt` files of a node's `code:`, which `run.ts` reads
as `--impl` files, and the `*.checks` files of its `checks:`); no
comparison, so `compare` runs only cross-checks B and C; no contract
parsing, node keys, commands or setup hooks (`init` copies its constraint
library and needs nothing else).

**Trying it.** In a repository with the tool in `workflow/` (`ADOPTING.md`,
section 2), with the spec root at the repository root:

```sh
node workflow/tools/specgraph.ts --root . init --target text=workflow/examples/text-target/target.ts
mkdir -p gen/greeting/check
printf -- '---\nid: greeting\nkind: behaviour\ndepends: []\nupstream: []\n---\n# Greeting\n\nWhat the front desk says.\n\n## Contract\nOne line of text that greets a visitor.\n\n## Requirements\n- **GREETING-HELLO-1** The greeting says `hello, visitor`.\n- **GREETING-CALM-1** The greeting has no `!`.\n\n## Vectors\n- a visitor arrives: `hello, visitor`\n\n## Decisions\nNone.\n\n## Open questions\nNone.\n' > spec/nodes/greeting.md
node workflow/tools/specgraph.ts --root . status
printf 'req: GREETING-HELLO-1\nhello, visitor\nreq-none: GREETING-CALM-1 — no line above has one\n' > gen/greeting/main.txt
printf 'GREETING-HELLO-1: has hello, visitor\nGREETING-CALM-1, TXT-1: lacks !\n' > gen/greeting/check/greeting.checks
node workflow/tools/specgraph.ts --root . check
node workflow/tools/specgraph.ts --root . mutate greeting
node workflow/tools/specgraph.ts --root . lock greeting
node workflow/tools/specgraph.ts --root . status
```

`init` creates the layout, copies `traceability.md` and `text.md` into
`spec/constraints/` and writes `spec/config.json`
(`{ "targets": { "text": "workflow/examples/text-target/target.ts" }, "defaultTarget": "text" }`).
The first `status` shows `constraints: 2` and the unit `missing`; `check`
ends `check: 1 unit(s), 0 failed`; `mutate` kills its one mutant;
`lock` prints `locked gen/greeting/ (2 files, 2 tests passed; full lock)`;
and `status` then shows `greeting` `fresh`. After a hand edit,
`printf '!\n' >> gen/greeting/main.txt`, `check` fails with `HAND-EDIT` and
the `lacks !` check as an assertion, and `status` shows `drift`.

**Adapting it.** Copy the directory into the repository (outside
`node_modules`, under `targets/<name>/`, say), keep `api: 1`, and name it
in `spec/config.json`. Change first what a unit is made of: the file
extensions `analyze`, `checkFiles` and `mutation.sources` select, the
citation syntax in `analyze` and its words in `citationForms`, and the
`RUNNER`, which runs your checks and must report one outcome per declared
check, telling an assertion failure from an error. Then the constraint
library and `mechanised`, and `findings` to check it; the `drop` mutants
last, or drop the `mutation` capability until you have operators of your
own. Keep the import of `target-api.ts` type-only.
