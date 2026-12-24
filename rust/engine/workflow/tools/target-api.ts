// The target interface: what a unit of one target is made of, how its citations are read and
// how its checks run. The tool's core (specgraph.ts, mutate.ts, compare.ts) is the same for
// every target; everything a target decides sits behind this interface. Types only: a target
// imports this module with `import type`, so nothing of the core is loaded through it.
//
// A target module's default export is a TargetFactory. The core gives it a Host (the services
// it lends: supervised runs, the unit's files, the ID syntax) and the name the project's
// spec/config.json gives the target; nodes and constraints use that name (`target:`,
// `targets:`).

import type {
  BehaviourNode,
  CommandContext,
  FileAnalysis,
  Finding,
  RunResult,
  Spec,
  runSupervised,
  runSupervisedAsync,
  runSupervisedBatch,
} from './specgraph.ts';

export type {
  BatchJob,
  BatchResult,
  BehaviourNode,
  Citation,
  ClassifiedFailure,
  CommandContext,
  FailingTest,
  FileAnalysis,
  Finding,
  RunResult,
  Spec,
  TestRun,
} from './specgraph.ts';

/** The version of this interface; a target built for another is refused at load. */
export const TARGET_API = 1;

/** A target module's default export. `name` is the key the project's config gives it. */
export type TargetFactory = (host: Host, name: string) => Target | { errors: string[] };

export interface Target {
  readonly api: typeof TARGET_API;
  /** The name the project gives the target (spec/config.json "targets"). */
  readonly name: string;
  /** One line, for status and --help. */
  readonly description: string;
  /** How checks run, for the report (the runner's name). */
  readonly runner: string;
  /** Whether the run records (`tests` in check --json) name the runner; false for records that predate the field. */
  readonly runnerInRecords?: boolean;
  /** Unit-relative directories the target writes evidence into, never hashed into a lock. */
  readonly evidenceDirs: readonly string[];
  /** The directory (relative to the module) of the constraint files the target brings. */
  readonly constraintLibrary: string;
  /** Requirement ID → how this target checks it; an in-scope requirement not listed is `manual`. */
  readonly mechanised: Readonly<Record<string, string>>;

  // Nodes

  /** Frontmatter keys only this target's nodes take; on a node of another target each is a graph error. */
  readonly nodeKeys?: Readonly<Record<string, NodeKey>>;
  /** Parse this target's keys from a node's frontmatter (every node's: a key on a node of another target is still read, then refused). */
  readNodeKeys?(fm: ReadonlyMap<string, string | string[]>, report: (message: string) => void): Map<string, unknown>;
  /** Semantic checks of this target's keys, once the whole graph is read (asked for every node, as its keys are read on every node). */
  validateNode?(node: BehaviourNode, spec: Spec, report: (message: string) => void): void;
  /** The names a `## Contract` section declares, and its errors (whole messages); absent: the contract is prose. */
  contract?(section: { text: string; line: number }): { names: string[]; errors: string[] };
  /**
   * Whether `dependant` may depend on `dependency` when their targets differ: null when it may,
   * else the whole message. Asked of the dependant's target, then of the dependency's; when
   * neither has the hook, a dependency across targets is refused.
   */
  dependencyError?(dependant: BehaviourNode, dependency: BehaviourNode): string | null;
  /**
   * Notes `status` and `trace` print under a node, asked of every target. `target` (asked of the
   * node's own target) extends the core's `target <name>` note of a node not of the default target.
   */
  statusNotes?(node: BehaviourNode, spec: Spec): { target?: string; notes: string[] };
  /**
   * Fields `status --json` adds to every node, after `target`, asked of every target in the
   * order the config names them (the node keys a target defines, and what follows from them).
   */
  statusFields?(node: BehaviourNode, spec: Spec): Record<string, unknown>;
  /** Lines `trace <ID>` prints under a requirement of a node of this target (each indented by the core). */
  traceNotes?(node: BehaviourNode, requirementId: string, spec: Spec): string[];
  /**
   * Check files that may be added after a red-first run, and still let the selective lock
   * through: the killing tests of mutation gaps found since. Absent: none may be added.
   */
  readonly addedChecks?: {
    allows(rel: string): boolean;
    /** How a refusal names them ('<pattern> files'). */
    files: string;
    /** How a refusal says only such files were added. */
    added: string;
  };

  // Traceability (both directions)

  /** The unit's files with their citations (and, with `scan`, the target's per-file findings). */
  analyze(unit: UnitView, opts: { scan: boolean }): FileAnalysis[];
  /** The words of the core's traceability messages, so they read in the target's notation. */
  readonly citationForms: CitationForms;
  /** The citations of a file outside the units of other targets (`trace <path>`); null: none. */
  traceFile?(abs: string, rel: string, inCheck: boolean): FileAnalysis | null;

  // Constraint checks and runs

  /** The target's constraint findings for each unit (one batch: e.g. one compiler program for all of them). */
  findings(units: UnitView[], opts: { implOnly: boolean }): Map<string, TargetFindings>;
  /** Run the unit's checks (synchronous, under the host's supervisor). */
  runChecks(unit: UnitView, opts?: { timeoutMs?: number }): ChecksRun;

  // Optional capabilities

  /** Validate the target's own settings: spec/config.json under the target's name. */
  loadConfig?(raw: unknown, root: string): { config: unknown; errors: string[] };
  /** Run the unit's checks in a copy of the project (needed by mutation and comparison). */
  readonly tree?: TreeCapability;
  /** `mutate`; the selective lock's mutation gate. */
  readonly mutation?: MutationCapability;
  /** Cross-check A and the bench of `compare`. */
  readonly comparison?: ComparisonCapability;
  /** Commands the target adds. */
  readonly commands?: Readonly<Record<string, TargetCommand>>;
  /**
   * In-place units: a node with `code:` (and optionally `checks:`) names existing files where they
   * are, instead of a gen/<id>/. With this true, `analyze`, `findings` and `runChecks` accept a
   * unit whose `node.inPlace` is set: its code is `inPlace.code`, its checks `inPlace.checks`
   * (spec-root-relative paths, directories expanded; `dir` does not exist), a none-citation counts
   * in any of its code files, and the checks run from the spec root. Absent: a node of this target
   * with `code:` is a graph error.
   */
  readonly inPlace?: boolean;

  // Setting up a project (`init`, `doctor`)

  /** What `init` sets up for this target besides copying its constraint library (files at the spec root, ignore lines, notes). */
  init?(ctx: SetupContext): InitPlan;
  /** The target's own requirements, one line each, for `doctor` (its packages or runtime, say). */
  doctor?(ctx: SetupContext): DoctorLine[];
}

/** What `init` and `doctor` tell a target about the project. */
export interface SetupContext {
  /** The spec root, absolute. */
  root: string;
  /** The directory of the target's module, absolute. */
  moduleDir: string;
  /** The target's settings in spec/config.json (under its name); undefined when absent. */
  config: unknown;
}

/** What a target's `init` asks for; the core writes it, never overwriting what differs, and reports each step. */
export interface InitPlan {
  /** Files to create, spec-root-relative: written when absent, reported (never overwritten) when they exist and differ. */
  files?: { path: string; content: string }[];
  /**
   * Top-level fields of a JSON file (spec-root-relative) to set: a field absent is added, one set
   * to another value is reported and kept; a file absent is created with `create` and `fields`.
   */
  json?: { path: string; fields: Record<string, unknown>; create?: Record<string, unknown> }[];
  /** Lines for the repository's .gitignore, added when absent. */
  ignore?: string[];
  /** What is left for the adopter to do, printed as `note:` lines. */
  notes?: string[];
}

/** One line of `doctor`: `ok`, `fail` (doctor exits 1) or `note` (printed, not a failure). */
export interface DoctorLine {
  status: 'ok' | 'fail' | 'note';
  message: string;
}

export interface NodeKey {
  kind: 'bool' | 'list' | 'nodes' | 'requirements' | 'mapping';
  help: string;
}

/** The parts of the core's traceability messages that name the target's notation. */
export interface CitationForms {
  /** How a TRACE-3 finding names a citation of each kind ('// req:', 'test name'). */
  cites: Readonly<Record<'req' | 'req-none' | 'test' | 'skipped-test' | 'suite', string>>;
  /** TRACE-1: no check cites the requirement. `{unit}` and `{id}` are filled in. */
  missingCheck: string;
  /** TRACE-2: neither the implementation nor a none-citation cites it. `{unit}` and `{id}` are filled in. */
  missingImpl: string;
}

/** What `findings` reports for one unit: findings by requirement ID, and warnings. */
export interface TargetFindings {
  byRequirement: Map<string, Finding[]>;
  warnings: Finding[];
}

/** One unit as the core shows it to a target. */
export interface UnitView {
  id: string;
  root: string;
  /** gen/<id>/, absolute (it does not exist for an in-place unit: see `node.inPlace`). */
  dir: string;
  /** Its node; null for a unit directory without one. `node.inPlace` lists an in-place unit's files (the `inPlace` capability). */
  node: BehaviourNode | null;
  spec: Spec;
  /** The unit's analysis (`analyze` with scan), when the core has already made it. */
  analyses?: FileAnalysis[];
}

/**
 * pass; assertion: the check reached its verdict and it was false; errored: anything else (a
 * helper threw, the file did not load, a timeout, a cancellation); not-run: declared (cited in
 * `analyze` as a check) but no result came back; skipped.
 */
export type Outcome = 'pass' | 'assertion' | 'errored' | 'not-run' | 'skipped';

export interface CheckResult {
  name: string;
  /** Root-relative file the check is in ('' when unknown). */
  file: string;
  /** The requirement IDs it cites (for a failing check, also those its failing parts cite), sorted. */
  ids: string[];
  outcome: Outcome;
  /** The first line of what an errored check threw, at most 200 characters; '' otherwise. */
  error: string;
}

/** A run of a unit's checks. The core derives pass/fail, red-first's lists, mutation kills and compare's findings from `results`. */
export interface ChecksRun {
  /** One per check that reported a result (a failing check carries what its failing parts cite), plus one `not-run` per declared check that did not. */
  results: CheckResult[];
  /** The runner ran and exited normally. */
  ok: boolean;
  /** Why the checks did not run to the end (no checks, could not start, timed out); null when they did. */
  stopped: string | null;
  /** One line: counts and anything notable ('5/6 passed, 1 failed'). */
  message: string;
  /** The check files run, root-relative. */
  files: string[];
  /** The runner's own counts (a runner may count parts of a check too). */
  counts: { tests: number; pass: number; fail: number };
  /** The runner's output, shown (its end) when the run fails. */
  output: string;
  /** The runner's lines that name failing checks, shown under a failed run. */
  failed: string[];
  /** Lines the report always prints under the run (one per check, say). */
  report?: string[];
  /** Per-check records for --json. */
  details?: Record<string, unknown>[];
}

/** A run of a unit's checks in a copy of the project (mutation, comparison). */
export interface TreeRun {
  /** pass: every check passed; fail: some did not, or the runner failed; timeout: the run was killed. */
  status: 'pass' | 'fail' | 'timeout';
  /** The runner's exit status (null when it was killed). */
  exit: number | null;
  ms: number;
  /** The checks that failed (assertion or errored), sorted by file and name. */
  failing: CheckResult[];
  /** A failure the target cannot pin on a check (no failing check, or a file that failed as a whole): the unit may not even load. */
  suspect: boolean;
}

export interface TreeCapability {
  /** Lay out what the unit's checks need besides gen/ in a copy of the project at `dest` (configuration files, links to installed packages). */
  prepare(projectRoot: string, dest: string): void;
  /** The unit's check files in a tree laid out like the project (tree-relative), or why there are none. */
  checks(treeRoot: string, unit: string): { files: string[] } | { error: string };
  /** Run them; asynchronous, so several trees run at once. */
  run(treeRoot: string, files: string[], timeoutMs: number): Promise<TreeRun>;
  /** One line telling a person how to run the unit's checks in a tree at `dir`. */
  runHint(dir: string, unit: string): string;
}

/** A mutant: one edit of one implementation file (see mutate.ts). */
export interface MutantEdit {
  id: string;
  /** Unit-relative path. */
  file: string;
  line: number;
  op: string;
  start: number;
  end: number;
  original: string;
  replacement: string;
  note: string;
  problem: string;
}

export interface MutationCapability {
  /** The operators, in the order reports list them (the keys of mutation.json `operators`). */
  readonly operators: readonly string[];
  /** The implementation files mutants are made of (unit-relative path → content). */
  sources(root: string, unit: string): Map<string, string>;
  /** How a refusal names one of those files, with its article ('an implementation file'). */
  readonly sourceFile: string;
  /** Every mechanical mutant of those files, with stable ids, never on a citation. */
  mutants(sources: Map<string, string>): MutantEdit[];
  /** '' when a mutated file is well-formed, else why it is not (the mutant is invalid). */
  problem(file: string, text: string): string;
  /** '' when the mutated unit loads in the tree, else why not. */
  loads?(treeRoot: string, unit: string, file: string): Promise<string>;
}

/** A node process the core runs under its supervisor (the runtime the tool runs on). */
export interface Job {
  args: string[];
  /** Where the job writes its JSON result. */
  out: string;
}

export interface ComparisonCapability {
  /** The unit-relative file holding the comparison cases. */
  readonly casesFile: string;
  /** Writes `{ cases: [{ name, ids, out }] }` or `{ error }` to `out`. */
  cases(treeRoot: string, unit: string, seed: number, count: number, out: string): Job;
  /** Writes `{ bench: [{ name, sizes, cpuUs }] | null }` or `{ error }` to `out`. */
  bench?(treeRoot: string, unit: string, seed: number, count: number, out: string): Job;
}

export interface TargetCommand {
  usage: string;
  /** Whether it runs through the asynchronous CLI (downloads, parallel processes). */
  async: boolean;
  /** Flags the command takes (besides --root and --json). */
  flags?: readonly string[];
  run(ctx: CommandContext, extra: Record<string, unknown>, spec: () => Spec, options: ReadonlyMap<string, string>): Promise<RunResult> | RunResult;
}

/** What the core lends a target, so that a target needs no run-time import of the core. */
export interface Host {
  runSupervised: typeof runSupervised;
  runSupervisedAsync: typeof runSupervisedAsync;
  runSupervisedBatch: typeof runSupervisedBatch;
  unitFiles(root: string, id: string): Map<string, string>;
  parseIdList(s: string): { ids: string[]; rest: string };
  /** The requirement ID syntax, as a regular expression source. */
  ID_SOURCE: string;
  sha256(data: string | Buffer): string;
  listFiles(dir: string): string[];
  relTo(root: string, abs: string): string;
  cmp(a: string, b: string): number;
}
