// specgraph — the hand-written build system for the spec graph.
//
// spec/ is source, gen/ is a build artifact. This tool parses the spec graph,
// reports which generated units are stale, runs the mechanical constraint
// checks, stamps units with lock.json, and traces requirements <-> code/tests.
//
// Usage: node tools/specgraph.ts [--root <dir>] [--json] <command> [args]
//   status [--verbose]  staleness of every unit + graph validation + build order + authored records
//   check [id...] [--allow-unlocked-changes]
//                       constraint checks and tests (default: every unit in gen/); HAND-EDIT
//                       fails a locked unit whose files differ from its lock.json
//   lock [--selective | --clarification] <id>
//                       write gen/<id>/lock.json (only if `check <id>` passes and no blocking hole is open;
//                       an in-place unit, tools/inplace.ts: spec/locks/<id>.json, the plain form only);
//                       a full lock resets the generation (keeps it when, under the unchanged node, no
//                       implementation file changed); --selective (after a captured redfirst and
//                       mutate --changed) counts one more selective patch; --clarification (no code
//                       changed) keeps the generation
//   plan <id>           for a stale-body unit: what changed since the lock, which checks and code cite
//                       it, and whether the selective path is available
//   redfirst <id>       run a stale-body unit's regenerated checks against its old code and record
//                       the evidence in gen/<id>/redfirst.json
//   recheck [id...]     after a constraint or a dependency's contract changed: re-run checks and tests of a
//                       locked unit and, if they pass, rewrite only the constraint and dependency hashes
//                       of its lock (default: units in recheck, and stale-dep units whose dependencies are fresh)
//   mutate <id> [--sample <n>] [--seed <s>] [--only <mutant,...>] [--rerun] [--jobs <n>] [--extra <file.json>]
//   mutate <id> --changed [--ref <ref>] [--rerun] [--jobs <n>] [--extra <file.json>]
//   mutate <id> --classify <mutant>=<class> [--note <text>] ... | --show <mutant> | --materialize <mutant> <dir> | --list
//                       mutation testing of the unit's checks (tools/mutate.ts); gen/<id>/mutation.json
//   compare <id> [--ref <ref>] [--cases <n>] [--seed <s>]
//                       the generation committed at <ref> versus the working tree's (tools/compare.ts);
//                       gen/<id>/compare.json
//   fetch-upstream [name...]
//                       clone the sources of spec/sources.json at their pinned commits into .upstream/
//   trace <REQ-ID|path[:line]>
//   impact <id...>      blast radius of a decision / upstream / hole / requirement / node id
//   holes [--owner] [--all]
//   suspect [--strict]  links of authored records whose target changed since the record's review (tools/reviews.ts)
//   review <record-id>... | --baseline  --by <role> --reason <text>
//                       stamp a record's links in spec/reviews.json
//   upstream-hash <repo>:<path> <a>-<b>
//   <command> ...       the commands the project's targets add
//
// Units have a target (node frontmatter `target:`, else the project's `defaultTarget`), named by
// a string. What differs between targets sits behind the interface of tools/target-api.ts; a
// project names the modules of its targets in spec/config.json (tools/targets.ts loads them).
//
// spec/decisions, spec/upstream and spec/holes are validated but never hashed
// into a lock: they are not normative for code. Review stamps (spec/reviews.json,
// tools/reviews.ts) say when one has fallen behind what it is linked to.
//
// Zero runtime dependencies. Runs directly under Node 22 type stripping.

import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import type { CheckResult, TargetCommand, UnitView } from './target-api.ts';
import { type ProjectTargets, type Target, evidenceDirsOf, loadProjectTargets, targetNamed, targetOf } from './targets.ts';
import { setupCommand } from './init.ts';
import { blindSplit, blindSplitReport, workspaceCommand } from './workspace.ts';
import { type Limits, loadLimits, sizeWarnings } from './limits.ts';
import { isStanding, lockReviewWarnings, reviewCommand, reviewStatus, standingIssues } from './reviews.ts';
import { describePlacement, inPlaceIds, inPlaceLockRel, inPlaceRefusal, isInPlace, lockFileOf, placedFiles, readPlacement, resolveInPlace, strayLocks } from './inplace.ts';

// ---------------------------------------------------------------------------
// Constants

export const ID_SRC = '[A-Z][A-Z0-9]*(?:-[A-Z0-9]+)+';
const ID_RE = new RegExp(`^${ID_SRC}$`);
const ID_LIST_RE = new RegExp(`^(${ID_SRC}(?:\\s*,\\s*${ID_SRC})*)(.*)$`);
const REQUIRED_SECTIONS = ['Contract', 'Requirements', 'Vectors', 'Decisions', 'Open questions'];
const DEFAULT_ROOT = process.cwd();
/** The last two are records that no longer stand (tools/reviews.ts): `superseded` names its successor in `superseded-by`. */
const DECISION_STATUSES = ['decided', 'convention', 'needs-owner', 'open', 'superseded', 'withdrawn'];
const HOLE_FOUND_BY = ['spec-author', 'tool-builder', 'implementer', 'checker', 'adversary-code', 'adversary-checks', 'differential'];
/** In the order of the method's table of hole classes. */
export const HOLE_CLASSES = ['contradiction', 'clarification', 'outside-contract', 'decision', 'upstream-gap', 'code-fault', 'check-gap'];
/** Classes that block by default (the method's "Blocks" column); `blocks:` in a hole overrides it, with a `blocks-reason:`. */
const HOLE_CLASSES_BLOCKING = ['contradiction', 'code-fault'];
const OWNER_CLASSES = ['decision', 'upstream-gap'];
const WORLDS = ['closed', 'open'];

/** Selective-patch thresholds; a project overrides them in spec/config.json under "selective". */
export interface SelectiveThresholds {
  /** `status` warns for a unit with at least this many selective patches since its last full lock. */
  warnPatches: number;
  /** `lock --selective` refuses when the count would exceed this. */
  maxPatches: number;
  /** Fraction of a unit's requirements changed at which a selective change warns (consumed by per-requirement hashes). */
  warnChanged: number;
  /** Fraction of a unit's requirements changed above which a selective change is refused (consumed by per-requirement hashes). */
  maxChanged: number;
}
export const DEFAULT_SELECTIVE: SelectiveThresholds = { warnPatches: 3, maxPatches: 5, warnChanged: 0.25, maxChanged: 0.4 };

// ---------------------------------------------------------------------------
// Types

export interface Issue {
  file: string;
  line: number;
  message: string;
}

type FmValue = string | string[];

interface Section {
  name: string;
  line: number; // 1-based line of the heading
  start: number; // 0-based index of heading line
  end: number; // 0-based exclusive end
  text: string;
}

export interface Requirement {
  id: string;
  text: string;
  file: string;
  line: number;
  owner: string;
  ownerKind: 'behaviour' | 'constraint';
}

interface DocBase {
  id: string;
  file: string;
  hash: string;
  fm: Map<string, FmValue>;
  sections: Section[];
  requirements: Requirement[];
}

/** The parts of a node's normative text that a lock hashes separately. */
export type SectionName = 'contract' | 'vectors' | 'other';
export const SECTION_NAMES: SectionName[] = ['contract', 'vectors', 'other'];
export type SectionHashes = Record<SectionName, string>;

export interface BehaviourNode extends DocBase {
  depends: string[];
  contractHash: string;
  /** sha256 of each requirement's text (whitespace-normalised), by requirement ID. */
  requirementHashes: Record<string, string>;
  /** `## Contract` (= contractHash), `## Vectors`, and every other normative line that is not a requirement. */
  sectionHashes: SectionHashes;
  contractLine: number;
  /** The names the contract declares (its target's `contract` hook); [] for a prose contract. */
  contractNames: string[];
  /** Frontmatter keys the targets read (readNodeKeys), by key. */
  keys: ReadonlyMap<string, unknown>;
  /** `world:` in frontmatter; closed (the default) or open. Informational only. */
  world: 'closed' | 'open';
  /** `target:` in frontmatter: what the unit is written in and how it is checked (the project's defaultTarget when absent). */
  target: string;
  /** `code:` and `checks:` as written (spec-root-relative paths of files or directories); empty for a generated unit. */
  code: string[];
  checks: string[];
  /**
   * An in-place unit's files (tools/inplace.ts): spec-root-relative posix paths, directories
   * expanded, sorted. null for a generated unit (no `code:`, or a target without the capability).
   */
  inPlace: { code: string[]; checks: string[] } | null;
}

export interface ConstraintNode extends DocBase {
  scope: 'all' | string[];
  /** `targets:` in frontmatter: the targets whose units the constraint applies to (default: the project's defaultTarget). */
  targets: string[];
}

/** An authored decision (spec/decisions/<id>.md). Not normative for code: never hashed into a lock. */
export interface DecisionRecord {
  id: string;
  file: string;
  title: string;
  status: string;
  affects: string[];
  sources: string[];
  /** `superseded-by:`, the decision that replaces a `superseded` one ('' otherwise). */
  supersededBy: string;
}

/** One section of a pinned upstream document (spec/upstream/<id>.md). */
export interface UpstreamRecord {
  id: string;
  file: string;
  title: string;
  source: string;
  section: string;
  lines: { from: number; to: number } | null;
  sha256: string;
  affects: string[];
  /** `status: withdrawn`: the record no longer stands (the only status an upstream record takes; absent, it stands). */
  withdrawn: boolean;
  /** ok: hash matches the clone; upstream-changed: it does not (or the cited text is gone); unchecked: no clone / invalid record. */
  check: 'ok' | 'upstream-changed' | 'unchecked';
  actual: string;
  detail: string;
}

/** A finding against the spec, the code or the checks (spec/holes/<id>.md). */
export interface HoleRecord {
  id: string;
  file: string;
  title: string;
  about: string[];
  foundBy: string;
  class: string;
  status: string;
  /** Effective value: the explicit `blocks:` if given, else the class default. */
  blocks: boolean;
  /** The class default for `blocks`. */
  blocksDefault: boolean;
  /** `blocks-reason:`, required on an open hole whose explicit `blocks` differs from the class default. */
  blocksReason: string;
  evidence: string[];
  /** Units (behaviour node ids) the hole's `about` touches, directly or through requirement IDs. */
  units: string[];
  /** `applied:` — touched units whose nodes have already applied the resolution. */
  applied: string[];
  /** Touched units not in `applied`: the only units an open blocking hole blocks. */
  pending: string[];
}

/** One pinned upstream repository (spec/sources.json). */
export interface UpstreamSource {
  name: string;
  url: string;
  commit: string;
  use: string;
}

export interface Spec {
  root: string;
  nodes: Map<string, BehaviourNode>;
  constraints: Map<string, ConstraintNode>;
  requirements: Map<string, Requirement>;
  decisions: Map<string, DecisionRecord>;
  upstream: Map<string, UpstreamRecord>;
  holes: Map<string, HoleRecord>;
  /** spec/sources.json; null when the project has none. */
  sources: Map<string, UpstreamSource> | null;
  /** Thresholds, from spec/config.json over the defaults. */
  selective: SelectiveThresholds;
  /** Size limits status warns past (spec/config.json "limits" over the defaults; tools/limits.ts). */
  limits: Limits;
  /** The targets the project uses (spec/config.json "targets"; none when it names none). */
  targetList: readonly Target[];
  /** The target of a node without `target:` (null: the config declares targets but no default). */
  defaultTarget: string | null;
  /** Each target's settings (its loadConfig of spec/config.json under its name), by target name. */
  targetConfig: Map<string, unknown>;
  /** Behaviour-node requirement IDs that no decision or upstream record affects, per node. */
  uncovered: Map<string, string[]>;
  errors: Issue[];
  warnings: Issue[];
  /** One-line informational notes (e.g. upstream hashes not checked). */
  notes: string[];
  order: string[];
  units: string[];
}

export interface Lock {
  id: string;
  nodeHash: string;
  /** Per-requirement hashes; null in a lock written before they existed (an old lock). */
  requirements: Record<string, string> | null;
  /** Per-section hashes; null in an old lock. */
  sections: SectionHashes | null;
  /**
   * Per dependency: the hash of its `## Contract` section, and the node hash its code was built
   * from (null in a lock written before dependency node hashes were recorded: treated as matching).
   */
  deps: Record<string, LockDep>;
  constraints: Record<string, string>;
  files: Record<string, string>;
  /**
   * Since the last full lock: the selective patches (0 when lock.json has no `generation`) and
   * every requirement ID they changed, added or removed (sorted; [] when absent).
   */
  generation: { patches: number; changed: string[] };
  /**
   * The reason given with `lock --regenerated`: the full lock replaced files that differed from
   * the previous lock while the node was unchanged. null when the lock was not written so (and in
   * a lock written before the field existed: unknown).
   */
  regenerated: string | null;
  /** An in-place unit's lock (spec/locks/<id>.json): `files` are keyed by spec-root-relative path. */
  inPlace: boolean;
}

/** What a lock records of one dependency. On disk `{ contract, node }`; an old lock has the contract hash alone, as a string. */
export interface LockDep {
  contract: string;
  node: string | null;
}

/** What changed in a node since its lock, by requirement and by section. */
export interface NodeChanges {
  /** false for an old lock (no per-requirement hashes): the comparison is unavailable. */
  available: boolean;
  changed: string[];
  added: string[];
  removed: string[];
  sections: SectionName[];
  /** changed ∪ added ∪ removed, sorted. */
  ids: string[];
  /** generation.changed ∪ ids: the requirement IDs changed since the last full lock, counting this change. */
  cumulative: string[];
  /** Requirements in the node now. */
  total: number;
  /** |cumulative| / max(total, 1). */
  fraction: number;
}

/**
 * `drift`: nothing a generated unit was locked against changed, but its files differ from the
 * lock (a fault: code is never fixed by hand). `changed`: the same of an in-place unit, whose code
 * may be edited: it waits for a review and a lock.
 */
export type StatusKind = 'missing' | 'stale-body' | 'stale-dep' | 'recheck' | 'drift' | 'changed' | 'fresh';
export const STATUS_KINDS: StatusKind[] = ['missing', 'stale-body', 'stale-dep', 'recheck', 'drift', 'changed', 'fresh'];

export interface UnitStatus {
  id: string;
  status: StatusKind;
  reasons: string[];
  staleDeps: string[];
  /** Dependencies whose contract hash matches the lock but whose node hash does not: changed behind an unchanged contract. */
  recheckDeps: string[];
  /** In-scope constraints whose hash differs from the lock (changed, added or removed). */
  constraintChanges: { id: string; change: 'changed' | 'added' | 'removed' }[];
  /** Selective patches since the last full lock. */
  patches: number;
  /** For a unit with a readable lock: what changed in the node since it (all empty when nothing did). */
  changes: NodeChanges | null;
  notes: string[];
}

export interface Finding {
  file: string;
  line: number;
  message: string;
}

export interface ReqResult {
  id: string;
  constraint: string;
  status: 'pass' | 'fail' | 'manual';
  how: string;
  findings: Finding[];
}

export interface TestRun {
  ok: boolean;
  files: string[];
  tests: number;
  pass: number;
  fail: number;
  output: string;
  message: string;
  /** What ran the checks, for the report (the target's runner when absent). */
  runner?: string;
  /** Lines the report always prints under the tests row (one per check, say). */
  report?: string[];
  /** Per-check records for --json. */
  details?: Record<string, unknown>[];
}

export interface UnitCheck {
  id: string;
  ok: boolean;
  results: ReqResult[];
  tests: TestRun;
  warnings: Finding[];
  /** Set for an in-place unit only. */
  placement?: 'in-place';
  /** What the report says besides, without failing (an in-place unit's code changed since its review). */
  notes?: string[];
}

interface ImportRef {
  spec: string | null;
  line: number;
}

export interface Citation {
  kind: 'req' | 'req-none' | 'test' | 'skipped-test' | 'suite';
  ids: string[];
  line: number;
  name: string;
  note: string;
  /** A test name written as a template literal with substitutions: `name` is only its text before the first one. */
  template?: boolean;
  /** false: shown by trace, but not counted for traceability (a none-citation where the target does not count one). */
  counts?: boolean;
}

export interface FileAnalysis {
  abs: string;
  rel: string;
  inCheck: boolean;
  isTest: boolean;
  imports: ImportRef[];
  findings: { req: string; line: number; message: string }[];
  citations: Citation[];
  warnings: { line: number; message: string }[];
}

// ---------------------------------------------------------------------------
// Small helpers

export const sha256 = (data: string | Buffer): string => createHash('sha256').update(data).digest('hex');

export const toPosix = (p: string): string => p.split(path.sep).join('/');

export const relTo = (root: string, abs: string): string => toPosix(path.relative(root, abs));

export const isInside = (target: string, dir: string): boolean => target === dir || target.startsWith(dir + path.sep);

export const splitLines = (text: string): string[] => text.split(/\r?\n/);

export function listFiles(dir: string): string[] {
  const out: string[] = [];
  const walk = (d: string): void => {
    for (const e of fs.readdirSync(d, { withFileTypes: true }).sort((a, b) => cmp(a.name, b.name))) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (e.isFile()) out.push(p);
    }
  };
  if (fs.existsSync(dir)) walk(dir);
  return out;
}

export function cmp(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

function unquote(s: string): string {
  const t = s.trim();
  if (t.length >= 2 && ((t.startsWith('"') && t.endsWith('"')) || (t.startsWith("'") && t.endsWith("'")))) {
    return t.slice(1, -1);
  }
  return t;
}

export function pad(s: string, n: number): string {
  return s.length >= n ? s : s + ' '.repeat(n - s.length);
}

export function parseIdList(s: string): { ids: string[]; rest: string } {
  const m = ID_LIST_RE.exec(s.trim());
  if (!m) return { ids: [], rest: s.trim() };
  return { ids: (m[1] ?? '').split(/\s*,\s*/), rest: (m[2] ?? '').trim() };
}

// ---------------------------------------------------------------------------
// Spec parsing

export function parseFrontmatter(lines: string[], file: string, errors: Issue[]): { fm: Map<string, FmValue>; end: number } {
  const fm = new Map<string, FmValue>();
  if (lines[0]?.trim() !== '---') {
    errors.push({ file, line: 1, message: 'missing frontmatter (file must start with ---)' });
    return { fm, end: 0 };
  }
  let lastKey: string | null = null;
  for (let i = 1; i < lines.length; i++) {
    const line = lines[i] ?? '';
    if (line.trim() === '---') return { fm, end: i + 1 };
    const stripped = line.replace(/(^|\s)#.*$/, '').trim();
    if (stripped === '') continue;
    // YAML-style block list item belonging to the preceding `key:` with an empty value.
    const item = /^-\s+(.*)$/.exec(stripped);
    if (item && /^\s/.test(line) && lastKey !== null) {
      const prev = fm.get(lastKey);
      const arr = Array.isArray(prev) ? prev : [];
      arr.push(unquote(item[1] ?? ''));
      fm.set(lastKey, arr);
      continue;
    }
    lastKey = null;
    const m = /^([A-Za-z_][\w-]*)\s*:\s*(.*)$/.exec(stripped);
    if (!m) {
      errors.push({ file, line: i + 1, message: `malformed frontmatter line: ${line.trim()}` });
      continue;
    }
    const key = m[1] ?? '';
    const raw = (m[2] ?? '').trim();
    if (fm.has(key)) errors.push({ file, line: i + 1, message: `duplicate frontmatter key '${key}'` });
    if (raw.startsWith('[')) {
      if (!raw.endsWith(']')) {
        errors.push({ file, line: i + 1, message: `unterminated list for '${key}'` });
        continue;
      }
      const inner = raw.slice(1, -1).trim();
      const items = inner === '' ? [] : inner.split(',').map(unquote);
      if (items.some((x) => x === '')) errors.push({ file, line: i + 1, message: `empty list element in '${key}'` });
      fm.set(key, items.filter((x) => x !== ''));
    } else if (raw === '') {
      fm.set(key, []); // `key:` alone starts a block list (or is an empty list)
      lastKey = key;
    } else {
      fm.set(key, unquote(raw));
    }
  }
  errors.push({ file, line: 1, message: 'unterminated frontmatter (no closing ---)' });
  return { fm, end: lines.length };
}

function parseSections(lines: string[], start: number): Section[] {
  const out: Section[] = [];
  let fence = false;
  let cur: { name: string; start: number } | null = null;
  const close = (end: number): void => {
    if (!cur) return;
    const text = lines.slice(cur.start, end).join('\n').trimEnd() + '\n';
    out.push({ name: cur.name, line: cur.start + 1, start: cur.start, end, text });
  };
  for (let i = start; i < lines.length; i++) {
    const line = lines[i] ?? '';
    if (/^\s*(```|~~~)/.test(line)) {
      fence = !fence;
      continue;
    }
    if (fence) continue;
    const m = /^##[ \t]+(.*\S)\s*$/.exec(line);
    if (m) {
      close(i);
      cur = { name: (m[1] ?? '').replace(/\s+#+$/, ''), start: i };
    }
  }
  close(lines.length);
  return out;
}

const indentOf = (s: string): number => (/^\s*/.exec(s)?.[0] ?? '').length;

function extractRequirements(
  lines: string[],
  start: number,
  end: number,
  file: string,
  owner: string,
  ownerKind: 'behaviour' | 'constraint',
  errors: Issue[],
  warnings: Issue[],
): Requirement[] {
  const out: Requirement[] = [];
  const strict = ownerKind === 'behaviour';
  let fence = false;
  for (let i = start; i < end; i++) {
    const line = lines[i] ?? '';
    if (/^\s*(```|~~~)/.test(line)) fence = !fence;
    if (fence) continue;
    const bm = /^(\s*)[-*+]\s+(.*)$/.exec(line);
    if (!bm) continue;
    const indent = (bm[1] ?? '').length;
    const content = bm[2] ?? '';
    const idm = /^\*\*([^*]+)\*\*\s*(.*)$/.exec(content);
    if (!idm) {
      if (strict && indent === 0) warnings.push({ file, line: i + 1, message: 'Requirements bullet does not start with a **ID**' });
      continue;
    }
    const id = (idm[1] ?? '').trim();
    if (!ID_RE.test(id)) {
      if (strict) errors.push({ file, line: i + 1, message: `'${id}' is not a valid requirement ID` });
      continue;
    }
    const parts = [idm[2] ?? ''];
    const bulletLine = i + 1;
    let j = i + 1;
    while (j < end) {
      const l = lines[j] ?? '';
      if (l.trim() === '') {
        let k = j + 1;
        while (k < end && (lines[k] ?? '').trim() === '') k++;
        if (k < end && indentOf(lines[k] ?? '') > indent) {
          j = k;
          continue;
        }
        break;
      }
      if (indentOf(l) <= indent) break;
      parts.push(l.trim());
      j++;
    }
    i = j - 1;
    out.push({ id, text: parts.join(' ').replace(/\s+/g, ' ').trim(), file, line: bulletLine, owner, ownerKind });
  }
  return out;
}

/**
 * Whitespace normalisation for the per-requirement and per-section hashes: trailing
 * whitespace and runs of blank lines do not matter, nor do blank lines at either end.
 */
export function normaliseText(lines: string[]): string {
  const out: string[] = [];
  for (const l of lines) {
    const t = l.trimEnd();
    if (t === '' && (out.length === 0 || out[out.length - 1] === '')) continue;
    out.push(t);
  }
  while (out.length > 0 && out[out.length - 1] === '') out.pop();
  return out.join('\n');
}

const REQ_START_RE = /^\s*[-*+]\s+(\*\*([^*]+)\*\*.*)$/;
const HEADING_RE = /^#{1,6}[ \t]/;

/**
 * Split a behaviour node's lines for hashing: each requirement's text runs from its bold ID
 * to the next requirement bullet or heading; `## Contract`, `## Vectors` and `## Open
 * questions` are sections of their own; every other line (frontmatter, title and
 * introduction, `## Decisions`, text in `## Requirements` outside the bullets) is `other`.
 */
function nodePartHashes(lines: string[], sections: Section[], contractHash: string): { requirements: Record<string, string>; sections: SectionHashes } {
  const sectionAt = new Map<number, string>();
  for (const sec of sections) for (let i = sec.start; i < sec.end; i++) sectionAt.set(i, sec.name);
  const reqLines = new Map<string, string[]>();
  const other: string[] = [];
  const vectors: string[] = [];
  let cur: string[] | null = null;
  let fence = false;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i] ?? '';
    const sec = sectionAt.get(i);
    const isFence = /^\s*(```|~~~)/.test(line);
    if (sec !== 'Requirements') {
      cur = null;
      fence = false;
      if (sec === 'Vectors') vectors.push(line);
      else if (sec !== 'Contract' && sec !== 'Open questions') other.push(line);
      continue;
    }
    if (!fence && HEADING_RE.test(line)) {
      cur = null;
      other.push(line);
      continue;
    }
    const m = fence ? null : REQ_START_RE.exec(line);
    const id = (m?.[2] ?? '').trim();
    if (m && ID_RE.test(id)) {
      cur = reqLines.get(id) ?? [];
      reqLines.set(id, cur);
      cur.push(m[1] ?? '');
    } else (cur ?? other).push(line);
    if (isFence) fence = !fence;
  }
  const requirements: Record<string, string> = {};
  for (const id of [...reqLines.keys()].sort(cmp)) requirements[id] = sha256(normaliseText(reqLines.get(id) ?? []));
  return { requirements, sections: { contract: contractHash, vectors: sha256(normaliseText(vectors)), other: sha256(normaliseText(other)) } };
}

/** The requirement IDs of the protocol's traceability constraint, which the core mechanises from the citations. */
const TRACE_IDS = ['TRACE-1', 'TRACE-2', 'TRACE-3'];

/**
 * Whether constraint `c` applies to unit `id`: in its scope, and the unit's target among its
 * targets. For an in-place unit (existing code, never written to the project's generation rules),
 * a `scope: all` constraint applies only when it is the protocol's traceability constraint (it
 * holds TRACE-1..3); any other applies only when its scope names the unit.
 */
export function inScope(c: ConstraintNode, id: string, target: string, inPlace = false): boolean {
  const scoped = c.scope === 'all' ? !inPlace || c.requirements.some((r) => TRACE_IDS.includes(r.id)) : c.scope.includes(id);
  return scoped && c.targets.includes(target);
}

/** The target of unit `id` (its node's, or the default target for a unit without a node). */
export const unitTarget = (spec: Spec, id: string): string => spec.nodes.get(id)?.target ?? spec.defaultTarget ?? '';

/** Commands that read or run units refuse a project with no target before they get here (requireTargets). */
class NoTarget extends Error {}

/** The target unit `id` is built for (the project has at least one target: see requireTargets). */
export function ownTarget(spec: Spec, id: string): Target {
  const t = targetOf(spec, id);
  if (t === null) throw new NoTarget(NO_TARGETS);
  return t;
}

/** The target called `name` (the project has at least one target: see requireTargets). */
function targetCalled(spec: Spec, name: string): Target {
  const t = targetNamed(spec, name);
  if (t === null) throw new NoTarget(NO_TARGETS);
  return t;
}

/** Why a command that reads or runs units refuses a project whose config names no target. */
export const NO_TARGETS = 'no target is configured: spec/config.json names none in "targets" (each a name and the path of its module, relative to the spec root)';

export function loadSpec(root: string): Spec {
  const errors: Issue[] = [];
  const project: ProjectTargets = loadProjectTargets(root);
  const tlist = project.list;
  const names = tlist.map((t) => t.name);
  const named = (name: string): Target | null => targetNamed({ targetList: tlist, defaultTarget: project.defaultTarget }, name);
  const warnings: Issue[] = [];
  const nodes = new Map<string, BehaviourNode>();
  const constraints = new Map<string, ConstraintNode>();
  const requirements = new Map<string, Requirement>();
  const idOwner = new Map<string, string>();

  const parseDoc = (abs: string, expectKind: string) => {
    const file = relTo(root, abs);
    const buf = fs.readFileSync(abs);
    const lines = splitLines(buf.toString('utf8'));
    const { fm, end } = parseFrontmatter(lines, file, errors);
    const stem = path.basename(abs, '.md');
    const idv = fm.get('id');
    let id = stem;
    if (typeof idv !== 'string' || idv === '') errors.push({ file, line: 1, message: "frontmatter has no 'id'" });
    else {
      id = idv;
      if (id !== stem) errors.push({ file, line: 1, message: `id '${id}' does not match file name '${stem}.md'` });
    }
    const kind = fm.get('kind');
    if (kind !== expectKind) errors.push({ file, line: 1, message: `kind must be '${expectKind}' (got ${JSON.stringify(kind ?? null)})` });
    const prev = idOwner.get(id);
    if (prev !== undefined) errors.push({ file, line: 1, message: `duplicate id '${id}' (also ${prev})` });
    idOwner.set(id, file);
    const sections = parseSections(lines, end);
    return { id, file, hash: sha256(buf), fm, sections, lines, end, dup: prev !== undefined };
  };

  for (const abs of listFiles(path.join(root, 'spec', 'nodes')).filter((f) => f.endsWith('.md'))) {
    const d = parseDoc(abs, 'behaviour');
    const { file, fm, sections, lines } = d;
    const seen = new Set<string>();
    for (const s of sections) {
      if (seen.has(s.name)) errors.push({ file, line: s.line, message: `duplicate section '## ${s.name}'` });
      seen.add(s.name);
    }
    for (const req of REQUIRED_SECTIONS) {
      if (!seen.has(req)) errors.push({ file, line: 1, message: `missing required section '## ${req}'` });
    }
    const dep = fm.get('depends');
    let depends: string[] = [];
    if (dep === undefined) errors.push({ file, line: 1, message: "frontmatter has no 'depends' (use depends: [])" });
    else if (typeof dep === 'string') errors.push({ file, line: 1, message: "'depends' must be a list, e.g. [a, b]" });
    else depends = dep;
    if (new Set(depends).size !== depends.length) errors.push({ file, line: 1, message: "'depends' lists an id twice" });
    const worldV = fm.get('world');
    if (worldV !== undefined && (typeof worldV !== 'string' || !WORLDS.includes(worldV))) {
      errors.push({ file, line: 1, message: `'world' must be closed or open (got ${JSON.stringify(worldV)})` });
    }
    const targetV = fm.get('target');
    let target: string = project.defaultTarget ?? '';
    if (tlist.length === 0) {
      // A project whose config names no targets: no unit can be built or checked.
      const wanted = typeof targetV === 'string' ? targetV : project.defaultTarget;
      errors.push({ file, line: 1, message: wanted !== null ? `no target named '${wanted}' is configured (spec/config.json "targets")` : 'no target is configured (spec/config.json "targets")' });
      if (typeof targetV === 'string') target = targetV;
    } else if (targetV !== undefined) {
      const t = names.find((x) => x === targetV);
      if (t === undefined) errors.push({ file, line: 1, message: `'target' must be one of ${names.join(' | ')} (got ${JSON.stringify(targetV)})` });
      else target = t;
    } else if (project.defaultTarget === null) errors.push({ file, line: 1, message: `no 'target', and spec/config.json names no "defaultTarget"` });
    // The keys each target reads from a node's frontmatter (every node's: a key on a node of
    // another target is still read, then refused).
    const keys = new Map<string, unknown>();
    for (const t of tlist) for (const [k, v] of t.readNodeKeys?.(fm, (message) => errors.push({ file, line: 1, message })) ?? []) keys.set(k, v);
    const own = named(target);
    for (const t of tlist) {
      if (t === own) continue;
      for (const k of Object.keys(t.nodeKeys ?? {})) {
        if (fm.has(k) && own?.nodeKeys?.[k] === undefined) errors.push({ file, line: 1, message: `'${k}' applies to a node with target: ${t.name} only` });
      }
    }
    // The contract's names, when the target reads its contract (otherwise it is prose).
    const contract = sections.find((s) => s.name === 'Contract');
    let contractNames: string[] = [];
    if (contract && own?.contract) {
      const r = own.contract({ text: contract.text, line: contract.line });
      for (const e of r.errors) errors.push({ file, line: contract.line, message: e });
      contractNames = r.names;
    }
    const reqSec = sections.find((s) => s.name === 'Requirements');
    const reqs = reqSec ? extractRequirements(lines, reqSec.start + 1, reqSec.end, file, d.id, 'behaviour', errors, warnings) : [];
    if (reqSec && reqs.length === 0) warnings.push({ file, line: reqSec.line, message: 'Requirements section has no requirements' });
    // The node hash covers the normative text only: "Open questions" is a
    // work list for the spec owner, and editing it must not invalidate the unit.
    const oq = sections.find((s) => s.name === 'Open questions');
    const normative = oq ? [...lines.slice(0, oq.start), ...lines.slice(oq.end)] : lines;
    const contractHash = sha256(contract?.text ?? '');
    const parts = nodePartHashes(lines, sections, contractHash);
    // `code:` and `checks:` make an in-place unit; they are resolved once the graph is read.
    const placement = readPlacement(fm, (message) => errors.push({ file, line: 1, message }));
    const node: BehaviourNode = {
      id: d.id,
      file,
      hash: oq ? sha256(normative.join('\n').trimEnd()) : d.hash,
      fm,
      sections,
      requirements: reqs,
      depends,
      contractHash,
      requirementHashes: parts.requirements,
      sectionHashes: parts.sections,
      contractLine: contract?.line ?? 1,
      contractNames,
      world: worldV === 'open' ? 'open' : 'closed',
      target,
      keys,
      code: placement.code,
      checks: placement.checks,
      inPlace: null,
    };
    if (!d.dup) nodes.set(d.id, node);
  }

  for (const abs of listFiles(path.join(root, 'spec', 'constraints')).filter((f) => f.endsWith('.md'))) {
    const d = parseDoc(abs, 'constraint');
    const sc = d.fm.get('scope');
    let scope: 'all' | string[] = 'all';
    if (sc === undefined) errors.push({ file: d.file, line: 1, message: "frontmatter has no 'scope'" });
    else if (typeof sc === 'string') {
      if (sc !== 'all') errors.push({ file: d.file, line: 1, message: "'scope' must be 'all' or a list of node ids" });
    } else scope = sc;
    const tv = d.fm.get('targets');
    let targets: string[] = project.defaultTarget !== null ? [project.defaultTarget] : [];
    if (tv === undefined && project.defaultTarget === null && tlist.length > 0) errors.push({ file: d.file, line: 1, message: `no 'targets', and spec/config.json names no "defaultTarget"` });
    if (tv !== undefined) {
      if (typeof tv === 'string' || tv.length === 0) errors.push({ file: d.file, line: 1, message: `'targets' must be a non-empty list of ${names.join(', ')}, e.g. [${project.defaultTarget ?? names[0] ?? ''}]` });
      else {
        targets = [];
        for (const t of tv) {
          const known = names.find((x) => x === t);
          // With no target configured at all, the nodes carry the error.
          if (known === undefined) {
            if (tlist.length > 0) errors.push({ file: d.file, line: 1, message: `'targets' names unknown target '${t}' (expected ${names.join(', ')})` });
          } else if (!targets.includes(known)) targets.push(known);
        }
      }
    }
    const reqs = extractRequirements(d.lines, d.end, d.lines.length, d.file, d.id, 'constraint', errors, warnings);
    if (reqs.length === 0) warnings.push({ file: d.file, line: 1, message: 'constraint has no requirement bullets' });
    if (!d.dup) constraints.set(d.id, { id: d.id, file: d.file, hash: d.hash, fm: d.fm, sections: d.sections, requirements: reqs, scope, targets });
  }

  // Requirement IDs: unique across the whole spec.
  for (const doc of [...nodes.values(), ...constraints.values()]) {
    for (const r of doc.requirements) {
      const prev = requirements.get(r.id);
      if (prev) errors.push({ file: r.file, line: r.line, message: `duplicate requirement ID ${r.id} (also ${prev.file}:${prev.line})` });
      else requirements.set(r.id, r);
    }
    if (doc.fm.get('kind') === 'behaviour') {
      const fmPrefix = doc.fm.get('prefix');
      const prefix = (typeof fmPrefix === 'string' && fmPrefix !== '' ? fmPrefix : doc.id.toUpperCase()) + '-';
      for (const r of doc.requirements) {
        if (!r.id.startsWith(prefix)) warnings.push({ file: r.file, line: r.line, message: `${r.id} does not start with ${prefix}` });
      }
    }
  }

  // depends / scope references, and the targets' checks of their keys.
  const spec0 = { root, nodes, constraints, requirements, targetList: tlist, defaultTarget: project.defaultTarget } as unknown as Spec; // narrow: validateNode reads nodes, constraints and requirements only
  for (const n of nodes.values()) {
    for (const d of n.depends) {
      const dn = nodes.get(d);
      if (!dn) {
        const what = constraints.has(d) ? 'a constraint, not a behaviour node' : 'unknown';
        errors.push({ file: n.file, line: 1, message: `depends on '${d}', which is ${what}` });
      } else if (dn.target !== n.target) {
        // Across targets: the dependant's target decides, then the dependency's; neither says: refused.
        const asked = [named(n.target), named(dn.target)].filter((t): t is Target => t !== null && t.dependencyError !== undefined);
        const why = asked.length === 0
          ? `depends on '${d}', a ${dn.target} unit: a ${n.target} unit may depend on ${n.target} units only`
          : asked.map((t) => t.dependencyError?.(n, dn) ?? null).find((x) => x !== null) ?? null;
        if (why !== null) errors.push({ file: n.file, line: 1, message: why });
      }
    }
    for (const t of tlist) t.validateNode?.(n, spec0, (message) => errors.push({ file: n.file, line: 1, message }));
  }
  // In-place units: their paths, the capability of their target, no file in two units (tools/inplace.ts).
  resolveInPlace(root, nodes, (n) => (tlist.length > 0 ? named(n.target) : null), errors);
  strayLocks(root, nodes, warnings);
  for (const c of constraints.values()) {
    if (c.scope !== 'all') {
      for (const s of c.scope) if (!nodes.has(s)) errors.push({ file: c.file, line: 1, message: `scope names unknown node '${s}'` });
    }
  }

  // Authored records and holes.
  const notes: string[] = [];
  const decisions = new Map<string, DecisionRecord>();
  const upstream = new Map<string, UpstreamRecord>();
  const holes = new Map<string, HoleRecord>();
  const recordDocs = (dir: string, kind: string) =>
    listFiles(path.join(root, 'spec', dir))
      .filter((f) => f.endsWith('.md') && !isInside(f, path.join(root, 'spec', 'holes', 'evidence')))
      .map((abs) => {
        const d = parseDoc(abs, kind);
        const err = (message: string): void => {
          errors.push({ file: d.file, line: 1, message });
        };
        const str = (key: string, required: boolean): string => {
          const v = d.fm.get(key);
          if (v === undefined || v === '' || (Array.isArray(v) && v.length === 0)) {
            if (required) err(`frontmatter has no '${key}'`);
            return '';
          }
          if (typeof v !== 'string') {
            err(`'${key}' must be a single value, not a list`);
            return '';
          }
          return v;
        };
        const list = (key: string, required: boolean): string[] => {
          const v = d.fm.get(key);
          if (v === undefined) {
            if (required) err(`frontmatter has no '${key}'`);
            return [];
          }
          if (typeof v === 'string') {
            err(`'${key}' must be a list, e.g. [a, b]`);
            return [];
          }
          if (required && v.length === 0) err(`'${key}' is empty`);
          return v;
        };
        const oneOf = (key: string, allowed: string[]): string => {
          const v = str(key, true);
          if (v !== '' && !allowed.includes(v)) err(`'${key}' is '${v}'; must be one of ${allowed.join(' | ')}`);
          return v;
        };
        const sectionNames = new Set(d.sections.map((x) => x.name));
        const needSection = (name: string, why = ''): void => {
          if (!sectionNames.has(name)) err(`missing required section '## ${name}'${why}`);
        };
        let title = '';
        for (let i = d.end; i < d.lines.length; i++) {
          const m = /^#[ \t]+(.*\S)\s*$/.exec(d.lines[i] ?? '');
          if (m) {
            title = m[1] ?? '';
            break;
          }
        }
        if (title === '' && kind === 'upstream') {
          // The upstream format has a one-line summary instead of a title.
          title = d.lines.slice(d.end).find((l) => l.trim() !== '')?.trim() ?? '';
        } else if (title === '') err("no '# Title' heading");
        return { d, title, str, list, oneOf, needSection, err };
      });

  for (const r of recordDocs('decisions', 'decision')) {
    const status = r.oneOf('status', DECISION_STATUSES);
    const gone = status === 'superseded' || status === 'withdrawn';
    const rec: DecisionRecord = {
      id: r.d.id,
      file: r.d.file,
      title: r.title,
      status,
      // A record that no longer stands may have let go of its requirements.
      affects: r.list('affects', !gone),
      sources: r.list('sources', false),
      supersededBy: r.str('superseded-by', status === 'superseded'),
    };
    if (rec.supersededBy !== '' && status !== 'superseded') r.err(`'superseded-by' is set, but the status is '${status}' (only a superseded record names a successor)`);
    r.needSection('Decision');
    r.needSection('Alternatives');
    if (rec.status === 'needs-owner' || rec.status === 'open') {
      warnings.push({ file: rec.file, line: 1, message: `decision ${rec.id} is '${rec.status}': awaiting the owner` });
    }
    if (!r.d.dup) decisions.set(rec.id, rec);
  }

  for (const r of recordDocs('upstream', 'upstream')) {
    const source = r.str('source', true);
    if (source !== '' && !/^[^:\s/][^:]*:.+$/.test(source)) r.err(`'source' must be <repo>:<path> (got '${source}')`);
    const linesV = r.str('lines', true);
    let lines: UpstreamRecord['lines'] = null;
    const lm = /^(\d+)\s*-\s*(\d+)$/.exec(linesV);
    if (linesV !== '') {
      const from = Number(lm?.[1] ?? 0);
      const to = Number(lm?.[2] ?? 0);
      if (!lm || from < 1 || to < from) r.err(`'lines' must be <a>-<b> with 1 <= a <= b (got '${linesV}')`);
      else lines = { from, to };
    }
    const hash = r.str('sha256', true);
    if (hash !== '' && !/^[0-9a-f]{64}$/.test(hash)) r.err(`'sha256' must be 64 lowercase hex digits (run: specgraph upstream-hash ${source || '<repo>:<path>'} ${linesV || '<a>-<b>'})`);
    const rec: UpstreamRecord = {
      id: r.d.id,
      file: r.d.file,
      title: r.title,
      source,
      section: r.str('section', true),
      lines,
      sha256: hash,
      affects: [],
      withdrawn: r.d.fm.has('status') && r.oneOf('status', ['withdrawn']) === 'withdrawn',
      check: 'unchecked',
      actual: '',
      detail: '',
    };
    rec.affects = r.list('affects', !rec.withdrawn);
    if (!r.d.dup) upstream.set(rec.id, rec);
  }

  for (const r of recordDocs('holes', 'hole')) {
    const cls = r.oneOf('class', HOLE_CLASSES);
    const blocksDefault = HOLE_CLASSES_BLOCKING.includes(cls);
    const blocksV = r.d.fm.has('blocks') ? r.oneOf('blocks', ['true', 'false']) : '';
    const rec: HoleRecord = {
      id: r.d.id,
      file: r.d.file,
      title: r.title,
      about: r.list('about', true),
      foundBy: r.oneOf('found-by', HOLE_FOUND_BY),
      class: cls,
      status: r.oneOf('status', ['open', 'resolved']),
      blocks: blocksV === '' ? blocksDefault : blocksV === 'true',
      blocksDefault,
      blocksReason: r.str('blocks-reason', false),
      evidence: r.list('evidence', false),
      units: [],
      applied: r.list('applied', false),
      pending: [],
    };
    if (rec.status === 'resolved') r.needSection('Resolution', ' (the hole is resolved)');
    for (const e of rec.evidence) {
      if (!fs.existsSync(path.resolve(root, e))) r.err(`evidence '${e}' does not exist`);
    }
    if (rec.status === 'open' && blocksV !== '' && cls !== '' && rec.blocks !== blocksDefault && rec.blocksReason === '') {
      r.err(`hole ${rec.id} has blocks: ${blocksV}, but a ${rec.class} ${blocksDefault ? 'blocks' : 'does not block'} by default (the method's table); add 'blocks-reason: <one line>' or drop 'blocks'`);
    }
    if (!r.d.dup) holes.set(rec.id, rec);
  }

  // affects / about must name a requirement ID or a node / constraint id.
  const refOk = (x: string): boolean => requirements.has(x) || nodes.has(x) || constraints.has(x);
  for (const [key, recs] of [
    ['affects', [...decisions.values(), ...upstream.values()]],
    ['about', [...holes.values()]],
  ] as const) {
    for (const rec of recs) {
      const refs = 'about' in rec ? rec.about : rec.affects;
      for (const x of refs) {
        if (!refOk(x)) errors.push({ file: rec.file, line: 1, message: `'${key}' names '${x}', which is neither a requirement ID nor a node id` });
      }
      if (new Set(refs).size !== refs.length) errors.push({ file: rec.file, line: 1, message: `'${key}' lists an entry twice` });
    }
  }
  // Units a hole touches; `applied` must name only those.
  for (const h of holes.values()) {
    const touched = new Set<string>();
    for (const a of h.about) {
      if (nodes.has(a)) touched.add(a);
      const req = requirements.get(a);
      if (req?.ownerKind === 'behaviour') touched.add(req.owner);
    }
    h.units = [...touched].sort(cmp);
    for (const u of h.applied) {
      if (!touched.has(u)) errors.push({ file: h.file, line: 1, message: `'applied' names '${u}', which is not a unit this hole's 'about' touches (${h.units.join(', ') || 'none'})` });
    }
    if (new Set(h.applied).size !== h.applied.length) errors.push({ file: h.file, line: 1, message: "'applied' lists an entry twice" });
    h.pending = h.units.filter((u) => !h.applied.includes(u));
    if (h.status === 'open' && h.applied.length > 0 && h.units.length > 0 && h.pending.length === 0) {
      warnings.push({ file: h.file, line: 1, message: `hole ${h.id} is applied in every unit it touches (${h.units.join(', ')}); it can be resolved` });
    }
  }

  // Pinned upstream repositories, and the repositories upstream records name.
  const sources = loadSources(root, errors);
  if (sources !== null) {
    for (const u of upstream.values()) {
      const colon = u.source.indexOf(':');
      if (colon <= 0) continue;
      const repo = u.source.slice(0, colon);
      if (!sources.has(repo)) errors.push({ file: u.file, line: 1, message: `'source' names repository '${repo}', which is not listed in spec/sources.json` });
    }
  }
  // The project's targets: errors of loading them, after the config's own (loadSelective).
  const selective = loadSelective(root, errors, project);
  const limits = loadLimits(root, errors);
  errors.push(...project.errors);
  const targetConfig = loadTargetConfigs(root, errors, tlist);

  for (const dec of decisions.values()) {
    for (const src of dec.sources) {
      const m = /^upstream:(.+)$/.exec(src);
      if (m && !upstream.has(m[1] ?? '')) warnings.push({ file: dec.file, line: 1, message: `source '${src}' names no spec/upstream/ record` });
    }
  }

  // Upstream hashes, against the clones under .upstream/ when present.
  const noClone = new Set<string>();
  for (const u of upstream.values()) {
    if (u.withdrawn || u.lines === null || u.source === '' || !/^[0-9a-f]{64}$/.test(u.sha256)) continue;
    const colon = u.source.indexOf(':');
    const repo = u.source.slice(0, colon);
    const cloneDir = path.join(root, '.upstream', repo);
    if (!fs.existsSync(cloneDir)) {
      noClone.add(repo);
      continue;
    }
    const h = upstreamHash(root, u.source, u.lines.from, u.lines.to);
    if ('error' in h) {
      u.check = 'upstream-changed';
      u.detail = h.error;
    } else if (h.hash !== u.sha256) {
      u.check = 'upstream-changed';
      u.actual = h.hash;
      u.detail = `lines ${u.lines.from}-${u.lines.to} of ${u.source} no longer hash to the recorded sha256`;
    } else u.check = 'ok';
    if (u.check === 'upstream-changed') {
      warnings.push({ file: u.file, line: 1, message: `upstream-changed: ${u.id}: ${u.detail}; affects ${u.affects.join(', ')}` });
    }
  }
  if (noClone.size > 0) {
    notes.push(`upstream hashes not checked for ${[...noClone].sort(cmp).join(', ')}: no clone in .upstream/ (run fetch-upstream)`);
  }
  // A clone that is not at its pinned commit (the pin moved since it was fetched).
  for (const src of [...(sources?.values() ?? [])].sort((a, b) => cmp(a.name, b.name))) {
    const head = cloneHead(path.join(root, '.upstream', src.name));
    if (head !== null && head !== src.commit) {
      warnings.push({ file: 'spec/sources.json', line: 0, message: `.upstream/${src.name} is at ${head.slice(0, 12)}, but the pinned commit is ${src.commit.slice(0, 12)} (run fetch-upstream ${src.name})` });
    }
  }

  // Records that no longer stand: their successors resolve, and live links to them are reported.
  const standing = standingIssues({ root, nodes, decisions, upstream });
  errors.push(...standing.errors);
  warnings.push(...standing.warnings);

  // Coverage: every behaviour requirement should trace to a decision or an upstream record that stands.
  const covered = new Set<string>();
  for (const rec of [...decisions.values(), ...upstream.values()].filter(isStanding)) {
    for (const x of rec.affects) {
      const n = nodes.get(x) ?? constraints.get(x);
      if (n) for (const r of n.requirements) covered.add(r.id);
      else covered.add(x);
    }
  }
  const uncovered = new Map<string, string[]>();
  for (const n of [...nodes.values()].sort((a, b) => cmp(a.id, b.id))) {
    const ids = n.requirements.map((r) => r.id).filter((x) => !covered.has(x));
    uncovered.set(n.id, ids);
    if (ids.length > 0) {
      warnings.push({ file: n.file, line: 0, message: `${ids.length} of ${n.requirements.length} requirements have no decision or upstream record affecting them (--verbose lists them)` });
    }
  }

  // Cycles (DFS) and topological order (Kahn, ties broken by id).
  const color = new Map<string, number>();
  const stack: string[] = [];
  const cycles = new Set<string>();
  const dfs = (id: string): void => {
    color.set(id, 1);
    stack.push(id);
    for (const d of [...(nodes.get(id)?.depends ?? [])].sort(cmp)) {
      if (!nodes.has(d)) continue;
      const c = color.get(d) ?? 0;
      if (c === 1) {
        const cyc = stack.slice(stack.indexOf(d));
        const minAt = cyc.indexOf([...cyc].sort(cmp)[0] ?? d);
        const rot = [...cyc.slice(minAt), ...cyc.slice(0, minAt)];
        cycles.add([...rot, rot[0] ?? d].join(' -> '));
      } else if (c === 0) dfs(d);
    }
    stack.pop();
    color.set(id, 2);
  };
  for (const id of [...nodes.keys()].sort(cmp)) if ((color.get(id) ?? 0) === 0) dfs(id);
  for (const c of [...cycles].sort(cmp)) {
    const first = c.split(' -> ')[0] ?? '';
    errors.push({ file: nodes.get(first)?.file ?? 'spec/nodes', line: 1, message: `dependency cycle: ${c}` });
  }
  const indeg = new Map<string, number>();
  for (const n of nodes.values()) indeg.set(n.id, n.depends.filter((d) => nodes.has(d)).length);
  const order: string[] = [];
  let ready = [...indeg.entries()].filter(([, v]) => v === 0).map(([k]) => k).sort(cmp);
  while (ready.length > 0) {
    const id = ready.shift() ?? '';
    order.push(id);
    for (const n of nodes.values()) {
      if (n.depends.includes(id)) {
        const v = (indeg.get(n.id) ?? 0) - 1;
        indeg.set(n.id, v);
        if (v === 0) ready = [...ready, n.id].sort(cmp);
      }
    }
  }

  // Units on disk.
  const genDir = path.join(root, 'gen');
  const units: string[] = [];
  if (fs.existsSync(genDir)) {
    for (const e of fs.readdirSync(genDir, { withFileTypes: true }).sort((a, b) => cmp(a.name, b.name))) {
      if (e.isDirectory()) {
        units.push(e.name);
        if (!nodes.has(e.name)) warnings.push({ file: `gen/${e.name}`, line: 0, message: `orphan unit: no spec/nodes/${e.name}.md` });
      } else if (e.name !== '.gitkeep') {
        warnings.push({ file: `gen/${e.name}`, line: 0, message: 'stray file in gen/ (not inside a unit)' });
      }
    }
  }

  return { root, nodes, constraints, requirements, decisions, upstream, holes, sources, selective, limits, targetList: tlist, defaultTarget: project.defaultTarget, targetConfig, uncovered, errors, warnings, notes, order, units };
}

const SOURCE_NAME_RE = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;
const COMMIT_RE = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;

function readJsonFile(root: string, rel: string, errors: Issue[]): { value: unknown } | 'absent' | 'invalid' {
  const abs = path.join(root, rel);
  if (!fs.existsSync(abs)) return 'absent';
  try {
    return { value: JSON.parse(fs.readFileSync(abs, 'utf8')) };
  } catch (e) {
    errors.push({ file: rel, line: 0, message: `not valid JSON: ${e instanceof Error ? e.message : String(e)}` });
    return 'invalid';
  }
}

export const isPlainObject = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);

/** spec/sources.json: `{ "<name>": { "url", "commit", "use" } }`. null when the file does not exist or is not an object. */
export function loadSources(root: string, errors: Issue[]): Map<string, UpstreamSource> | null {
  const file = 'spec/sources.json';
  const r = readJsonFile(root, file, errors);
  if (r === 'absent' || r === 'invalid') return null;
  const v = r.value;
  const out = new Map<string, UpstreamSource>();
  if (!isPlainObject(v)) {
    errors.push({ file, line: 0, message: 'must be an object: { "<name>": { "url": ..., "commit": ..., "use": ... } }' });
    return null;
  }
  for (const [name, e] of Object.entries(v)) {
    const err = (message: string): void => {
      errors.push({ file, line: 0, message: `source '${name}': ${message}` });
    };
    if (!SOURCE_NAME_RE.test(name)) err('the name must be a directory name (letters, digits, . _ -)');
    if (!isPlainObject(e)) {
      err('must be an object with url, commit and use');
      continue;
    }
    const field = (k: string): string => {
      const x = e[k];
      if (typeof x !== 'string' || x.trim() === '') {
        err(`'${k}' must be a non-empty string`);
        return '';
      }
      return x;
    };
    const url = field('url');
    const commit = field('commit');
    const use = field('use');
    if (commit !== '' && !COMMIT_RE.test(commit)) err(`'commit' must be a full commit hash (40 lowercase hex digits), got '${commit}'`);
    if (/[\r\n]/.test(use)) err("'use' must be one line");
    for (const k of Object.keys(e)) if (!['url', 'commit', 'use'].includes(k)) err(`unknown key '${k}'`);
    out.set(name, { name, url, commit, use });
  }
  return out;
}

/** Thresholds from spec/config.json (`{ "selective": { ... } }`) over the defaults. */
export function loadSelective(root: string, errors: Issue[], project: ProjectTargets = loadProjectTargets(root)): SelectiveThresholds {
  const file = 'spec/config.json';
  const r = readJsonFile(root, file, errors);
  const out: SelectiveThresholds = { ...DEFAULT_SELECTIVE };
  if (r === 'absent' || r === 'invalid') return out;
  const v = r.value;
  if (!isPlainObject(v)) {
    errors.push({ file, line: 0, message: 'must be an object: { "selective": { ... } }' });
    return out;
  }
  // The keys: selective, targets, defaultTarget, and the name of each target with settings of its own.
  const keys = ['selective', 'limits', 'targets', 'defaultTarget', ...project.list.filter((t) => t.loadConfig !== undefined).map((t) => t.name)];
  for (const k of Object.keys(v)) if (!keys.includes(k)) errors.push({ file, line: 0, message: `unknown key '${k}' (expected ${keys.join(', ')})` });
  const sel = v['selective'];
  if (sel === undefined) return out;
  if (!isPlainObject(sel)) {
    errors.push({ file, line: 0, message: "'selective' must be an object" });
    return out;
  }
  for (const [k, x] of Object.entries(sel)) {
    const err = (message: string): void => {
      errors.push({ file, line: 0, message: `selective.${k}: ${message}` });
    };
    if (k === 'warnPatches' || k === 'maxPatches') {
      if (typeof x !== 'number' || !Number.isInteger(x) || x < 0) err(`must be an integer >= 0 (got ${JSON.stringify(x)})`);
      else out[k] = x;
    } else if (k === 'warnChanged' || k === 'maxChanged') {
      if (typeof x !== 'number' || !Number.isFinite(x) || x <= 0 || x > 1) err(`must be a fraction in (0, 1] (got ${JSON.stringify(x)})`);
      else out[k] = x;
    } else err(`unknown key (expected warnPatches, maxPatches, warnChanged, maxChanged)`);
  }
  if (out.warnPatches > out.maxPatches) errors.push({ file, line: 0, message: `selective.warnPatches (${out.warnPatches}) is above selective.maxPatches (${out.maxPatches})` });
  if (out.warnChanged > out.maxChanged) errors.push({ file, line: 0, message: `selective.warnChanged (${out.warnChanged}) is above selective.maxChanged (${out.maxChanged})` });
  return out;
}

/** Each target's settings: its loadConfig of spec/config.json under its name (JSON errors are loadSelective's to report). */
function loadTargetConfigs(root: string, errors: Issue[], tlist: readonly Target[]): Map<string, unknown> {
  const file = 'spec/config.json';
  let v: unknown;
  try {
    v = fs.existsSync(path.join(root, file)) ? JSON.parse(fs.readFileSync(path.join(root, file), 'utf8')) : undefined;
  } catch {
    v = undefined;
  }
  const out = new Map<string, unknown>();
  for (const t of tlist) {
    if (t.loadConfig === undefined) continue;
    const r = t.loadConfig(isPlainObject(v) ? v[t.name] : undefined, root);
    for (const message of r.errors) errors.push({ file, line: 0, message });
    out.set(t.name, r.config);
  }
  return out;
}

/** The commit a clone's HEAD is at, read from .git without running git; null if it is not a clone. */
function cloneHead(dir: string): string | null {
  const gitDir = path.join(dir, '.git');
  try {
    let head = fs.readFileSync(path.join(gitDir, 'HEAD'), 'utf8').trim();
    const ref = /^ref:\s*(.+)$/.exec(head);
    if (ref) head = fs.readFileSync(path.join(gitDir, ref[1] ?? ''), 'utf8').trim();
    return COMMIT_RE.test(head) ? head : null;
  } catch {
    return null;
  }
}

/**
 * sha256 of lines from..to (1-based, inclusive) of `<root>/.upstream/<repo>/<path>`,
 * the lines joined with "\n" (line terminators, \n or \r\n, not included).
 */
export function upstreamHash(root: string, source: string, from: number, to: number): { hash: string; text: string } | { error: string } {
  const colon = source.indexOf(':');
  if (colon <= 0) return { error: `source must be <repo>:<path> (got '${source}')` };
  const repo = source.slice(0, colon);
  const rel = source.slice(colon + 1);
  const cloneDir = path.join(root, '.upstream', repo);
  if (!fs.existsSync(cloneDir)) return { error: `no clone of ${repo} in .upstream/ (run fetch-upstream)` };
  const abs = path.resolve(cloneDir, rel);
  if (!isInside(abs, cloneDir)) return { error: `path '${rel}' leaves .upstream/${repo}/` };
  if (!fs.existsSync(abs) || !fs.statSync(abs).isFile()) return { error: `${rel} does not exist in .upstream/${repo}/` };
  const lines = splitLines(fs.readFileSync(abs, 'utf8'));
  if (lines.length > 0 && lines[lines.length - 1] === '') lines.pop();
  if (from < 1 || to < from) return { error: `bad line range ${from}-${to}` };
  if (to > lines.length) return { error: `${rel} has only ${lines.length} lines (cited ${from}-${to})` };
  const text = lines.slice(from - 1, to).join('\n');
  return { hash: sha256(text), text };
}

/** Open holes that block (effective `blocks`) and touch the node without having been applied there. */
export function blockingHoles(spec: Spec, nodeId: string): HoleRecord[] {
  return [...spec.holes.values()]
    .filter((h) => h.status === 'open' && h.blocks && h.pending.includes(nodeId))
    .sort((a, b) => cmp(a.id, b.id));
}

// ---------------------------------------------------------------------------
// Locks and status

export function unitDirOf(root: string, id: string): string {
  return path.join(root, 'gen', id);
}

/** Evidence written by `mutate` and `compare` into gen/<id>/: records, like lock.json and redfirst.json. */
export const EVIDENCE_FILES = ['mutation.json', 'compare.json'];

/** Files of gen/<id>/ that are records written by the tool, not code: never hashed into a lock (provenance.json: written by collect, tools/workspace.ts). */
export const UNIT_RECORDS = ['lock.json', 'redfirst.json', 'recheck.json', 'provenance.json', ...EVIDENCE_FILES];

/** A unit-relative path that is a record or evidence written by the tool (a target's evidence directory), not code: never hashed into a lock. */
export const isUnitRecord = (root: string, rel: string): boolean => UNIT_RECORDS.includes(rel) || evidenceDirsOf(root).some((d) => rel.startsWith(`${d}/`));

/** Unit files (absolute) keyed by unit-relative posix path, the records (lock.json, redfirst.json, recheck.json, mutation.json, compare.json, the project's targets' evidence directories) excluded. */
export function unitFiles(root: string, id: string): Map<string, string> {
  const dir = unitDirOf(root, id);
  const out = new Map<string, string>();
  for (const abs of listFiles(dir)) {
    const rel = relTo(dir, abs);
    if (!isUnitRecord(root, rel)) out.set(rel, abs);
  }
  return out;
}

/** An implementation file: a unit file outside check/. */
export const isImplFile = (rel: string): boolean => !rel.startsWith('check/');

/**
 * One hash over a unit's implementation files (outside check/) or its check files: sha256 of
 * the sorted lines `<unit-relative path> NUL <sha256 of the file>`. Records are excluded.
 */
export function filesHash(root: string, id: string, which: 'impl' | 'check'): string {
  const lines = [...unitFiles(root, id)]
    .filter(([rel]) => isImplFile(rel) === (which === 'impl'))
    .sort((a, b) => cmp(a[0], b[0]))
    .map(([rel, abs]) => `${rel}\0${sha256(fs.readFileSync(abs))}`);
  return sha256(lines.join('\n'));
}

/** Read gen/<id>/<name> as JSON: null when absent, 'invalid' when unreadable or not an object. */
export function readUnitRecord(root: string, id: string, name: string): Record<string, unknown> | null | 'invalid' {
  const p = path.join(unitDirOf(root, id), name);
  if (!fs.existsSync(p)) return null;
  try {
    const v: unknown = JSON.parse(fs.readFileSync(p, 'utf8'));
    return isPlainObject(v) ? v : 'invalid';
  } catch {
    return 'invalid';
  }
}

/** The git object id of a blob with this content (what `git hash-object` prints). */
const gitBlobId = (data: Buffer): string => createHash('sha1').update(`blob ${data.length}\0`).update(data).digest('hex');

/**
 * Whether the unit's implementation files as committed at `ref` exist and differ from the
 * working tree's: the unit had a committed previous generation that the current one replaces.
 * false when the project is not in a git repository or git is missing.
 */
export function committedGenerationDiffers(root: string, id: string, ref = 'HEAD'): boolean {
  const top = git(['rev-parse', '--show-toplevel'], root);
  if (!top.ok) return false;
  const dir = unitDirOf(root, id);
  if (!fs.existsSync(dir)) return false;
  const rel = relTo(fs.realpathSync(top.out), fs.realpathSync(dir));
  const ls = git(['ls-tree', '-r', '--full-tree', ref, '--', `${rel}/`], root);
  if (!ls.ok) return false;
  const old = new Map<string, string>();
  for (const line of ls.out.split('\n')) {
    const m = /^\d+ blob ([0-9a-f]+)\t(.*)$/.exec(line);
    if (!m) continue;
    const f = (m[2] ?? '').slice(rel.length + 1);
    if (isImplFile(f) && !isUnitRecord(root, f)) old.set(f, m[1] ?? '');
  }
  if (old.size === 0) return false;
  const now = new Map<string, string>();
  for (const [f, abs] of unitFiles(root, id)) if (isImplFile(f)) now.set(f, gitBlobId(fs.readFileSync(abs)));
  if (now.size !== old.size) return true;
  for (const [f, h] of now) if (old.get(f) !== h) return true;
  return false;
}

/**
 * Warnings `lock` prints, without refusing, about the unit's evidence files: mutation.json
 * missing, stale, or with unclassified or `gap` survivors (every lock form); and, for the full
 * form, no compare.json for the node and implementation as they stand when the unit replaces a
 * committed previous generation.
 */
export function evidenceWarnings(spec: Spec, id: string, full: boolean): string[] {
  const { root } = spec;
  const out: string[] = [];
  const m = readUnitRecord(root, id, 'mutation.json');
  if (m === null) out.push(`no gen/${id}/mutation.json: the checks have not been mutation-tested (mutate ${id})`);
  else if (m === 'invalid') out.push(`gen/${id}/mutation.json is unreadable (mutate ${id} --rerun)`);
  else {
    const stale = [m['implHash'] !== filesHash(root, id, 'impl') ? 'implementation' : '', m['checkHash'] !== filesHash(root, id, 'check') ? 'checks' : ''].filter((x) => x !== '');
    if (stale.length > 0) out.push(`gen/${id}/mutation.json is stale: the ${stale.join(' and ')} changed since it was recorded (mutate ${id})`);
    else {
      const muts = Array.isArray(m['mutants']) ? m['mutants'].filter(isPlainObject) : [];
      const surv = muts.filter((x) => x['outcome'] === 'survived');
      const uncl = surv.filter((x) => x['class'] === null || x['class'] === undefined).length;
      const gaps = surv.filter((x) => x['class'] === 'gap').length;
      if (uncl > 0) out.push(`gen/${id}/mutation.json has ${plural(uncl, 'unclassified survivor')} (mutate ${id} --classify <mutant>=equivalent|unpromised|gap)`);
      if (gaps > 0) out.push(`gen/${id}/mutation.json has ${plural(gaps, 'survivor')} classed gap: each needs a killing test and a check-gap hole`);
    }
  }
  if (full && committedGenerationDiffers(root, id)) {
    const c = readUnitRecord(root, id, 'compare.json');
    const node = spec.nodes.get(id);
    const current = c !== null && c !== 'invalid' && c['nodeHash'] === node?.hash && c['implHash'] === filesHash(root, id, 'impl');
    if (!current) out.push(`gen/${id}/ replaces the generation committed at HEAD, and there is no compare.json for the node and implementation as they stand (compare ${id})`);
    else if (c['verdict'] !== 'clean') out.push(`gen/${id}/ replaces the generation committed at HEAD, and its compare.json verdict is '${String(c['verdict'])}', not 'clean': each difference is ruled on as a hole before the lock`);
  }
  return out;
}

/**
 * The gate `lock --selective` adds: gen/<id>/mutation.json, current for the implementation and
 * the checks as they stand, with a `changed` record (written by `mutate <id> --changed`) made
 * against a commit that holds the generation `prev` (lock.json) records, every mutant of that
 * changed set with an outcome, and none a survivor unclassified or classed gap. `refusal` says
 * which of these fails; otherwise `lines` are printed before the lock is written: the classified
 * survivors of the changed set, or that every changed-line mutant was killed.
 */
export function changedMutationGate(spec: Spec, id: string, prev: Lock): { refusal: string } | { lines: string[]; warnings: string[] } {
  const { root } = spec;
  const again = `mutate ${id} --changed`;
  const m = readUnitRecord(root, id, 'mutation.json');
  if (m === null) return { refusal: `no gen/${id}/mutation.json: the changed lines have not been mutation-tested (${again})` };
  if (m === 'invalid') return { refusal: `gen/${id}/mutation.json is unreadable (${again} --rerun)` };
  const stale = [m['implHash'] !== filesHash(root, id, 'impl') ? 'implementation' : '', m['checkHash'] !== filesHash(root, id, 'check') ? 'checks' : ''].filter((x) => x !== '');
  if (stale.length > 0) return { refusal: `gen/${id}/mutation.json is stale: the ${stale.join(' and ')} changed since it was recorded (${again})` };
  const ch = m['changed'];
  const ids = isPlainObject(ch) && Array.isArray(ch['ids']) && ch['ids'].every((x) => typeof x === 'string') ? (ch['ids'] as string[]) : null;
  if (!isPlainObject(ch) || ids === null || typeof ch['ref'] !== 'string' || typeof ch['commit'] !== 'string' || !isPlainObject(ch['lines'])) {
    return { refusal: `gen/${id}/mutation.json has no changed-line record: the mutants on the lines this patch changed have not been run (${again})` };
  }
  const ref = ch['ref'];
  const commit = ch['commit'];
  const against = `${ref} (${commit.slice(0, 12)})`;
  const drift = implDriftAt(root, id, commit, prev);
  if ('error' in drift) return { refusal: `the changed set was taken against ${against}, which cannot be read: ${drift.error} (${again} --ref <the commit that holds the locked generation>)` };
  if (drift.length > 0) {
    return {
      refusal: `the changed set was taken against ${against}, which does not hold the generation gen/${id}/lock.json records (${drift.join(', ')} differ${drift.length === 1 ? 's' : ''}), so it is not the patch's changed lines: ${again} --ref <the commit that holds the locked generation>`,
    };
  }
  const recs = new Map<string, Record<string, unknown>>();
  for (const r of Array.isArray(m['mutants']) ? m['mutants'] : []) if (isPlainObject(r) && typeof r['id'] === 'string') recs.set(r['id'], r);
  const missing = ids.filter((x) => !recs.has(x));
  if (missing.length > 0) {
    return { refusal: `${missing.length} of ${plural(ids.length, 'changed-line mutant')} ${missing.length === 1 ? 'has' : 'have'} no outcome in gen/${id}/mutation.json (${missing.slice(0, 5).join(', ')}${missing.length > 5 ? ', …' : ''}): ${again}` };
  }
  const inSet = ids.map((x) => recs.get(x) ?? {});
  const surv = inSet.filter((r) => r['outcome'] === 'survived');
  const uncl = surv.filter((r) => r['class'] === null || r['class'] === undefined);
  const gaps = surv.filter((r) => r['class'] === 'gap');
  if (uncl.length > 0 || gaps.length > 0) {
    const parts: string[] = [];
    if (uncl.length > 0) parts.push(`${plural(uncl.length, 'survivor')} on the changed lines ${uncl.length === 1 ? 'is' : 'are'} unclassified (${uncl.map((r) => String(r['id'])).join(', ')}): classify each (mutate ${id} --classify <mutant>=equivalent|unpromised|gap --note "...")`);
    if (gaps.length > 0) parts.push(`${plural(gaps.length, 'survivor')} on the changed lines ${gaps.length === 1 ? 'is' : 'are'} classed gap (${gaps.map((r) => String(r['id'])).join(', ')}): write a killing test for each, record a check-gap hole, then ${again}`);
    return { refusal: parts.join('; ') };
  }
  const invalid = inSet.filter((r) => r['outcome'] === 'invalid').length;
  const head = `mutation of the changed lines (against ${against})`;
  if (ids.length === 0) {
    const changedLines = Object.values(ch['lines']).reduce<number>((n, rs) => n + (Array.isArray(rs) ? rs.reduce<number>((k, r) => k + (Array.isArray(r) && typeof r[0] === 'number' && typeof r[1] === 'number' ? r[1] - r[0] + 1 : 0), 0) : 0), 0);
    if (changedLines === 0) return { lines: [`${head}: no implementation line was added or modified (only deletions), so no changed-line mutant`], warnings: [] };
    const files = Object.keys(ch['lines']).sort(cmp).join(', ');
    return {
      lines: [`${head}: ${plural(changedLines, 'implementation line')} changed (${files}), but no mutation operator touches them, so no changed-line mutant`],
      warnings: [`no mechanical mutant touches the ${plural(changedLines, 'changed line')} of ${files}: nothing tested that the checks reject near-misses of the new code; semantic mutants (mutate ${id} --changed --extra <file.json>) and the narrow adversarial pass carry that`],
    };
  }
  const valid = ids.length - invalid;
  const inv = invalid > 0 ? `; ${invalid} invalid, not counted` : '';
  if (valid === 0) {
    return { refusal: `every one of the ${plural(invalid, 'changed-line mutant')} is invalid (does not parse or load), so none tested that the checks reject near-misses of the new code; see why (mutate ${id} --list, --show <mutant>); a change whose every mutant fails to load cannot be patched selectively: regenerate the unit fully` };
  }
  if (surv.length === 0) return { lines: [`${head}: ${valid === 1 ? 'the one changed-line mutant was killed' : `all ${valid} changed-line mutants were killed`}${inv}`], warnings: [] };
  const one = (v: unknown): string => firstLine(String(v ?? '').replace(/\s+/g, ' ').trim(), 60);
  const lines = [`${head}: ${valid} mutants, ${valid - surv.length} killed; the ${plural(surv.length, 'survivor')}, as classified${inv}:`];
  for (const r of surv) {
    const note = typeof r['note'] === 'string' && r['note'] !== '' ? `  — ${r['note']}` : '';
    lines.push(`  ${String(r['id'])}  ${String(r['file'])}:${String(r['line'])}  ${one(r['original']) || '(nothing)'} → ${one(r['replacement']) || '(deleted)'}  ${String(r['class'])}${note}`);
  }
  return { lines, warnings: [] };
}

/** The unit and the units it depends on, transitively (build order of the project). */
export function unitClosure(spec: Spec, id: string): string[] {
  const need = new Set<string>([id]);
  const walk = (u: string): void => {
    for (const d of spec.nodes.get(u)?.depends ?? []) {
      if (!need.has(d)) {
        need.add(d);
        walk(d);
      }
    }
  };
  walk(id);
  return [...spec.order.filter((u) => need.has(u)), ...[...need].filter((u) => !spec.order.includes(u)).sort(cmp)];
}

/**
 * Copy what a unit's tests need into `dest` (a directory outside the project): gen/<u>/ of the
 * unit and of the units it depends on transitively (records excluded), and what the unit's
 * target lays out besides (its tree capability: configuration files, links to installed
 * packages, never copied). `override`
 * replaces the unit's implementation files or its check files (unit-relative path → content)
 * wholesale: used to pair one generation's code with another generation's checks.
 */
export function copyUnitTree(spec: Spec, id: string, dest: string, override: { impl?: Map<string, Buffer>; check?: Map<string, Buffer> } = {}): void {
  const { root } = spec;
  fs.mkdirSync(dest, { recursive: true });
  for (const u of unitClosure(spec, id)) {
    const files = new Map<string, Buffer>();
    for (const [rel, abs] of unitFiles(root, u)) {
      if (u === id && isImplFile(rel) && override.impl !== undefined) continue;
      if (u === id && !isImplFile(rel) && override.check !== undefined) continue;
      files.set(rel, fs.readFileSync(abs));
    }
    if (u === id) for (const m of [override.impl, override.check]) for (const [rel, data] of m ?? []) files.set(rel, data);
    for (const [rel, data] of files) {
      const p = path.join(dest, 'gen', u, rel);
      fs.mkdirSync(path.dirname(p), { recursive: true });
      fs.writeFileSync(p, data);
    }
  }
  ownTarget(spec, id).tree?.prepare(root, dest);
}

function isStringRecord(v: unknown): v is Record<string, string> {
  return typeof v === 'object' && v !== null && !Array.isArray(v) && Object.values(v).every((x) => typeof x === 'string');
}

/** gen/<id>/lock.json, or an in-place unit's spec/locks/<id>.json (tools/inplace.ts, lockFileOf). */
export function readLock(root: string, id: string): Lock | null | 'invalid' {
  const p = lockFileOf(root, id);
  if (!fs.existsSync(p)) return null;
  let v: unknown;
  try {
    v = JSON.parse(fs.readFileSync(p, 'utf8'));
  } catch {
    return 'invalid';
  }
  if (typeof v !== 'object' || v === null) return 'invalid';
  const o: Record<string, unknown> = { ...v };
  const { id: lid, nodeHash, requirements, sections, deps, constraints, files, generation, regenerated, inPlace } = o;
  if (typeof lid !== 'string' || typeof nodeHash !== 'string') return 'invalid';
  if (!isPlainObject(deps) || !isStringRecord(constraints) || !isStringRecord(files)) return 'invalid';
  const depRecs: Record<string, LockDep> = {};
  for (const [d, v] of Object.entries(deps)) {
    if (typeof v === 'string') depRecs[d] = { contract: v, node: null };
    else if (isPlainObject(v) && typeof v['contract'] === 'string' && typeof v['node'] === 'string' && Object.keys(v).length === 2) depRecs[d] = { contract: v['contract'], node: v['node'] };
    else return 'invalid';
  }
  // An old lock has neither `requirements` nor `sections`; a lock with one has both.
  if ((requirements === undefined) !== (sections === undefined)) return 'invalid';
  if (requirements !== undefined && !isStringRecord(requirements)) return 'invalid';
  let sec: SectionHashes | null = null;
  if (sections !== undefined) {
    if (!isStringRecord(sections)) return 'invalid';
    const { contract, vectors, other } = sections;
    if (contract === undefined || vectors === undefined || other === undefined || Object.keys(sections).length !== 3) return 'invalid';
    sec = { contract, vectors, other };
  }
  let patches = 0;
  let changed: string[] = [];
  if (generation !== undefined) {
    if (!isPlainObject(generation)) return 'invalid';
    const p = generation['patches'];
    if (typeof p !== 'number' || !Number.isInteger(p) || p < 0) return 'invalid';
    patches = p;
    const c = generation['changed'];
    if (c !== undefined) {
      if (!Array.isArray(c) || !c.every((x) => typeof x === 'string')) return 'invalid';
      changed = [...new Set(c.map(String))].sort(cmp);
    }
  }
  if (regenerated !== undefined && (typeof regenerated !== 'string' || regenerated.trim() === '')) return 'invalid';
  if (inPlace !== undefined && typeof inPlace !== 'boolean') return 'invalid';
  return { id: lid, nodeHash, requirements: requirements ?? null, sections: sec, deps: depRecs, constraints, files, generation: { patches, changed }, regenerated: regenerated ?? null, inPlace: inPlace === true };
}

/** The changed, added and removed requirement IDs and the changed sections of a node since its lock. */
export function nodeChanges(node: BehaviourNode, lock: Lock): NodeChanges {
  const total = node.requirements.length;
  const prior = lock.generation.changed;
  const res: NodeChanges = { available: false, changed: [], added: [], removed: [], sections: [], ids: [], cumulative: [...prior], total, fraction: 0 };
  if (lock.requirements !== null && lock.sections !== null) {
    res.available = true;
    const was = lock.requirements;
    const now = node.requirementHashes;
    for (const id of Object.keys(now).sort(cmp)) {
      const h = was[id];
      if (h === undefined) res.added.push(id);
      else if (h !== now[id]) res.changed.push(id);
    }
    for (const id of Object.keys(was).sort(cmp)) if (now[id] === undefined) res.removed.push(id);
    const sec = lock.sections;
    res.sections = SECTION_NAMES.filter((k) => sec[k] !== node.sectionHashes[k]);
    res.ids = [...res.changed, ...res.added, ...res.removed].sort(cmp);
    res.cumulative = [...new Set([...prior, ...res.ids])].sort(cmp);
  }
  res.fraction = res.cumulative.length / Math.max(total, 1);
  return res;
}

const pct = (x: number): string => `${Math.round(x * 100)}%`;

/** One line: what changed in a stale-body node since its lock. */
export function describeChanges(c: NodeChanges): string {
  if (!c.available) return 'node changed since lock; the lock predates per-requirement hashes, so what changed is unknown: regenerate fully';
  const parts: string[] = [];
  if (c.changed.length > 0) parts.push(`changed ${c.changed.join(', ')}`);
  if (c.added.length > 0) parts.push(`added ${c.added.join(', ')}`);
  if (c.removed.length > 0) parts.push(`removed ${c.removed.join(', ')}`);
  const reqs = parts.length > 0 ? `requirements ${parts.join('; ')}` : 'no requirement changed';
  const secs = c.sections.length > 0 ? `; sections changed: ${c.sections.join(', ')}` : '';
  const ws = parts.length === 0 && c.sections.length === 0 ? ' (whitespace only)' : '';
  return `node changed since lock: ${reqs}${secs}${ws}`;
}

/** In-scope constraints whose hash differs from the one the lock recorded. */
export function constraintChanges(spec: Spec, id: string, lock: Lock): UnitStatus['constraintChanges'] {
  const out: UnitStatus['constraintChanges'] = [];
  const now = new Map<string, string>();
  const target = unitTarget(spec, id);
  const ip = isInPlace(spec, id);
  for (const c of spec.constraints.values()) if (inScope(c, id, target, ip)) now.set(c.id, c.hash);
  for (const cid of [...new Set([...now.keys(), ...Object.keys(lock.constraints)])].sort(cmp)) {
    const rec = lock.constraints[cid];
    const cur = now.get(cid);
    if (cur === undefined) out.push({ id: cid, change: 'removed' });
    else if (rec === undefined) out.push({ id: cid, change: 'added' });
    else if (rec !== cur) out.push({ id: cid, change: 'changed' });
  }
  return out;
}

/** The constraint hashes a lock of `id` records now. */
function currentConstraintHashes(spec: Spec, id: string): Record<string, string> {
  const constraints: Record<string, string> = {};
  const target = unitTarget(spec, id);
  const ip = isInPlace(spec, id);
  for (const c of [...spec.constraints.values()].sort((a, b) => cmp(a.id, b.id))) if (inScope(c, id, target, ip)) constraints[c.id] = c.hash;
  return constraints;
}

/**
 * What a lock of `node` records of each dependency: its contract hash now, and the node hash its
 * code was built from, which is the one its own lock records (its current node hash when it has
 * no readable lock). So a unit locked while a dependency's edit is not yet locked comes back to
 * `recheck` once the dependency is locked.
 */
export function lockDeps(spec: Spec, node: BehaviourNode): Record<string, LockDep> {
  const deps: Record<string, LockDep> = {};
  for (const d of [...node.depends].sort(cmp)) {
    const dn = spec.nodes.get(d);
    const dl = readLock(spec.root, d);
    deps[d] = { contract: dn?.contractHash ?? '', node: dl !== null && dl !== 'invalid' ? dl.nodeHash : (dn?.hash ?? '') };
  }
  return deps;
}

/**
 * Unit files whose content differs from what the lock recorded (unit-relative paths, sorted).
 * `files`: the files to compare (an in-place unit's, placedFiles; default gen/<id>/'s).
 */
export function lockDrift(root: string, id: string, lock: Lock, files: Map<string, string> = unitFiles(root, id)): { file: string; change: 'added' | 'modified' | 'removed' }[] {
  const drift: { file: string; change: 'added' | 'modified' | 'removed' }[] = [];
  for (const [rel, abs] of files) {
    const h = lock.files[rel];
    if (h === undefined) drift.push({ file: rel, change: 'added' });
    else if (h !== sha256(fs.readFileSync(abs))) drift.push({ file: rel, change: 'modified' });
  }
  for (const rel of Object.keys(lock.files)) if (!files.has(rel)) drift.push({ file: rel, change: 'removed' });
  return drift.sort((a, b) => cmp(a.file, b.file));
}

export function unitStatus(spec: Spec, node: BehaviourNode): UnitStatus {
  const { root } = spec;
  const res: UnitStatus = { id: node.id, status: 'fresh', reasons: [], staleDeps: [], recheckDeps: [], constraintChanges: [], patches: 0, changes: null, notes: [] };
  const blocking = blockingHoles(spec, node.id);
  if (blocking.length > 0) res.notes.push(`cannot be locked while blocking hole(s) are open: ${blocking.map((h) => h.id).join(', ')}`);
  const dir = unitDirOf(root, node.id);
  const ip = node.inPlace !== null;
  if (!ip && !fs.existsSync(dir)) return { ...res, status: 'missing', reasons: [`no gen/${node.id}/`] };
  const lock = readLock(root, node.id);
  if (lock === null) return { ...res, status: 'missing', reasons: [ip ? `no ${inPlaceLockRel(node.id)}: not reviewed and locked yet` : 'no lock.json'] };
  if (lock === 'invalid') return { ...res, status: 'missing', reasons: [`${ip ? inPlaceLockRel(node.id) : 'lock.json'} is unreadable`] };
  const bodyChanged = lock.nodeHash !== node.hash;
  if (bodyChanged) res.reasons.push('node changed since lock');
  // An in-place unit whose node changed is flagged for a review of its code, or a regeneration.
  if (bodyChanged && ip) res.reasons.push('needs review or regeneration');
  for (const d of node.depends) {
    const dn = spec.nodes.get(d);
    if (!dn) continue;
    const rec = lock.deps[d];
    if (rec === undefined) {
      res.staleDeps.push(d);
      res.reasons.push(`${d}: not recorded in lock`);
    } else if (rec.contract !== dn.contractHash) {
      res.staleDeps.push(d);
      res.reasons.push(`${d}: contract changed`);
    } else if (rec.node !== null && rec.node !== dn.hash) {
      // An old lock (no node hash recorded) is treated as matching.
      res.recheckDeps.push(d);
    }
  }
  res.patches = lock.generation.patches;
  res.changes = nodeChanges(node, lock);
  res.constraintChanges = constraintChanges(spec, node.id, lock);
  const changes = [
    ...res.recheckDeps.map((d) => `dependency ${d} changed without changing its contract: re-run this unit's checks`),
    ...res.constraintChanges.map((c) => `constraint ${c.id} ${c.change} since lock`),
  ];
  res.status = bodyChanged ? 'stale-body' : res.staleDeps.length > 0 ? 'stale-dep' : changes.length > 0 ? 'recheck' : 'fresh';
  if (res.status === 'recheck') res.reasons.push(...changes);
  else res.notes.push(...changes);
  // Files that differ from the lock: the status when nothing else changed (a hand edit, or code
  // regenerated under the unchanged node and not locked yet; for an in-place unit, an edit of its
  // code or checks, which waits for a review), a note otherwise.
  const drift = lockDrift(root, node.id, lock, placedFiles(spec, node.id));
  if (drift.length > 0) {
    const what = `${ip ? 'code changed since review' : 'files differ from lock'}: ${drift.map((d) => `${d.file} (${d.change})`).join(', ')}`;
    if (res.status === 'fresh') {
      res.status = ip ? 'changed' : 'drift';
      res.reasons.push(what);
    } else res.notes.push(what);
  }
  return res;
}

/** The citations (and, with detScan, the findings) of a unit's files, read the way its target reads them. */
export function analyzeUnit(spec: Spec, id: string, detScan: boolean): FileAnalysis[] {
  return ownTarget(spec, id).analyze(unitView(spec, id), { scan: detScan });
}

/** A failing check of a run: its name, file (root-relative) and the IDs it and its failing parts cite. */
export interface FailingTest {
  name: string;
  file: string;
  ids: string[];
}

/**
 * A failing check, classified: an ASSERTION failure (the check reached its verdict and it was
 * false) or ERRORED (anything else: a helper threw, a timeout, a cancellation, a file that does
 * not load). `error` is the first line of what an errored check threw, at most 200 characters
 * ('' for an assertion failure).
 */
export interface ClassifiedFailure extends FailingTest {
  assertion: boolean;
  error: string;
}

/** The first line of a message, at most `n` characters. */
const messageLine = (s: string, n = 200): string => firstLine((s.split('\n')[0] ?? '').trim(), n);

// ---------------------------------------------------------------------------
// Check

/** How long a unit's tests may run before their whole process group is killed. */
export const TEST_TIMEOUT_MS = 10 * 60 * 1000;

/**
 * The supervisor every test run goes through (node -e <this> <timeout-ms> <args...>). It
 * starts the runner in a process group of its own and, when the runner exits, times out,
 * is signalled, or the tool that started it goes away, kills that whole group, so nothing
 * a test started outlives the run.
 */
const SUPERVISOR = `
const { spawn } = require('node:child_process');
const [ms, ...args] = process.argv.slice(1);
const parent = process.ppid;
const child = spawn(process.execPath, args, { stdio: 'inherit', detached: process.platform !== 'win32' });
const killGroup = () => {
  try { if (process.platform === 'win32') child.kill('SIGKILL'); else process.kill(-child.pid, 'SIGKILL'); } catch {}
};
// Exit only once the message is written: process.exit right after a write to a full pipe drops
// what is still queued. The first reason to end wins.
let ending = false;
const finish = (code, msg) => {
  killGroup();
  if (ending) return;
  ending = true;
  process.stderr.write(msg || '', () => process.exit(code));
};
const timer = setTimeout(() => {
  finish(124, '# specgraph: tests timed out after ' + Math.round(Number(ms) / 1000) + ' s; their process group was killed\\n');
}, Number(ms));
// The tool went away: nobody reads the output any more.
const watch = setInterval(() => { if (process.ppid !== parent) { killGroup(); process.exit(129); } }, 500);
watch.unref();
for (const [sig, n] of [['SIGTERM', 143], ['SIGINT', 130], ['SIGHUP', 129]]) process.on(sig, () => finish(n));
child.on('error', (e) => finish(127, '# specgraph: ' + e.message + '\\n'));
child.on('exit', (code, signal) => { clearTimeout(timer); finish(code ?? (signal ? 128 : 1)); });
`;

/** Run a node process under SUPERVISOR; returns its exit status and combined output. */
export function runSupervised(cwd: string, args: string[], timeoutMs = TEST_TIMEOUT_MS): { status: number | null; output: string; error: string } {
  const env: NodeJS.ProcessEnv = { ...process.env };
  delete env['NODE_TEST_CONTEXT'];
  const r = spawnSync(process.execPath, ['-e', SUPERVISOR, String(timeoutMs), ...args], {
    cwd,
    env,
    encoding: 'utf8',
    // A backstop only: the supervisor's own timeout fires first and cleans up.
    timeout: timeoutMs + 30 * 1000,
    killSignal: 'SIGTERM',
    maxBuffer: 64 * 1024 * 1024,
  });
  return { status: r.status, output: `${r.stdout ?? ''}${r.stderr ?? ''}`, error: r.error ? r.error.message : '' };
}

/**
 * runSupervised without blocking: the same supervisor (own process group, killed whole on
 * exit, timeout or signal), so several runs can proceed in parallel. `ms` is the wall time.
 */
export function runSupervisedAsync(cwd: string, args: string[], timeoutMs = TEST_TIMEOUT_MS): Promise<{ status: number | null; output: string; error: string; ms: number }> {
  const env: NodeJS.ProcessEnv = { ...process.env };
  delete env['NODE_TEST_CONTEXT'];
  const t0 = Date.now();
  return new Promise((resolve) => {
    const chunks: Buffer[] = [];
    let error = '';
    const child = spawn(process.execPath, ['-e', SUPERVISOR, String(timeoutMs), ...args], { cwd, env, stdio: ['ignore', 'pipe', 'pipe'] });
    child.stdout.on('data', (d: Buffer) => chunks.push(d));
    child.stderr.on('data', (d: Buffer) => chunks.push(d));
    // A backstop only: the supervisor's own timeout fires first and cleans up.
    const backstop = setTimeout(() => child.kill('SIGTERM'), timeoutMs + 30 * 1000);
    child.on('error', (e) => {
      error = e.message;
    });
    child.on('close', (code) => {
      clearTimeout(backstop);
      resolve({ status: code, output: Buffer.concat(chunks).toString('utf8'), error, ms: Date.now() - t0 });
    });
  });
}

/** One process of a supervised batch: any executable, its arguments, working directory and timeout. */
export interface BatchJob {
  cwd: string;
  command: string;
  args: string[];
  timeoutMs: number;
}

/** What a job of a supervised batch did: exit status (null when killed), whether it timed out, its output, wall time. */
export interface BatchResult {
  status: number | null;
  timedOut: boolean;
  output: string;
  /** Why it could not be started ('' when it was). */
  error: string;
  ms: number;
}

/**
 * The supervisor of a batch (node -e <this> <concurrency>, the jobs as JSON on stdin): runs the
 * jobs, at most <concurrency> at once, each in a process group of its own that is killed whole
 * when the job exits or times out; when the batch ends, is signalled, or the tool that started it
 * goes away, every group still running is killed. Prints the results as JSON on stdout.
 */
const BATCH_SUPERVISOR = `
const { spawn } = require('node:child_process');
const fs = require('node:fs');
const jobs = JSON.parse(fs.readFileSync(0, 'utf8'));
const conc = Math.max(1, Number(process.argv[1]) || 1);
const parent = process.ppid;
const running = new Map();
const results = new Array(jobs.length);
const killGroup = (pid) => { try { if (process.platform === 'win32') process.kill(pid, 'SIGKILL'); else process.kill(-pid, 'SIGKILL'); } catch {} };
const finish = (code) => { for (const pid of running.keys()) killGroup(pid); process.exit(code); };
// The results can be far larger than a pipe buffer: exit only once they are written (process.exit
// right after the write would drop what is still queued).
const emit = (text) => process.stdout.write(text, () => process.exit(0));
const watch = setInterval(() => { if (process.ppid !== parent) finish(129); }, 500);
watch.unref();
for (const [sig, n] of [['SIGTERM', 143], ['SIGINT', 130], ['SIGHUP', 129]]) process.on(sig, () => finish(n));
let next = 0;
let done = 0;
const start = () => {
  while (running.size < conc && next < jobs.length) {
    const i = next++;
    const j = jobs[i];
    const t0 = Date.now();
    const chunks = [];
    let timedOut = false;
    let settled = false;
    let child;
    const settle = (status, error) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (child && child.pid !== undefined) { killGroup(child.pid); running.delete(child.pid); }
      results[i] = { status, timedOut, output: Buffer.concat(chunks).toString('utf8'), error, ms: Date.now() - t0 };
      done++;
      if (done === jobs.length) emit(JSON.stringify(results));
      start();
    };
    const timer = setTimeout(() => { timedOut = true; if (child && child.pid !== undefined) killGroup(child.pid); }, j.timeoutMs);
    try {
      child = spawn(j.command, j.args, { cwd: j.cwd, detached: process.platform !== 'win32', stdio: ['ignore', 'pipe', 'pipe'] });
    } catch (e) { settle(null, String(e && e.message || e)); continue; }
    if (child.pid !== undefined) running.set(child.pid, child);
    child.stdout.on('data', (d) => chunks.push(d));
    child.stderr.on('data', (d) => chunks.push(d));
    child.on('error', (e) => settle(null, e.message));
    child.on('close', (code) => settle(code, ''));
  }
};
if (jobs.length === 0) emit('[]');
else start();
`;

/**
 * Run a batch of processes (any executable, e.g. java) under BATCH_SUPERVISOR, `concurrency` at a
 * time, each in its own process group killed whole when it ends or times out; nothing a job
 * started outlives the batch. Synchronous: returns when every job has finished.
 */
export function runSupervisedBatch(jobs: BatchJob[], concurrency: number): BatchResult[] {
  if (jobs.length === 0) return [];
  const env: NodeJS.ProcessEnv = { ...process.env };
  delete env['NODE_TEST_CONTEXT'];
  const longest = Math.max(...jobs.map((j) => j.timeoutMs));
  const backstop = Math.ceil(jobs.length / Math.max(1, concurrency)) * longest + 60 * 1000;
  const r = spawnSync(process.execPath, ['-e', BATCH_SUPERVISOR, String(concurrency)], {
    input: JSON.stringify(jobs),
    env,
    encoding: 'utf8',
    // A backstop only: each job's own timeout fires first and the supervisor cleans up.
    timeout: backstop,
    killSignal: 'SIGTERM',
    maxBuffer: 512 * 1024 * 1024,
  });
  try {
    const v: unknown = JSON.parse(r.stdout);
    if (Array.isArray(v) && v.length === jobs.length) {
      return v.map((x): BatchResult => {
        const o = isPlainObject(x) ? x : {};
        return {
          status: typeof o['status'] === 'number' ? o['status'] : null,
          timedOut: o['timedOut'] === true,
          output: typeof o['output'] === 'string' ? o['output'] : '',
          error: typeof o['error'] === 'string' ? o['error'] : '',
          ms: typeof o['ms'] === 'number' ? o['ms'] : 0,
        };
      });
    }
  } catch {
    // fall through: the supervisor itself failed
  }
  const why = r.error ? r.error.message : `the batch supervisor exited with ${String(r.status)}: ${firstLine((r.stderr ?? '').trim(), 200)}`;
  return jobs.map(() => ({ status: null, timedOut: false, output: '', error: why, ms: 0 }));
}

/** What the core keeps of a run beside its record (never printed in --json): the per-check results, the runner's failing lines, the runner's name. */
interface RunInfo {
  results: CheckResult[];
  failed: string[];
  runner: string;
}
const runInfo = new WeakMap<TestRun, RunInfo>();

/** The run record of a unit's checks, derived from the target's results: ok when the runner exited normally and every check passed or was skipped. */
function runUnit(target: Target, spec: Spec, id: string): TestRun {
  const r = target.runChecks(unitView(spec, id));
  const ok = r.ok && r.results.every((x) => x.outcome === 'pass' || x.outcome === 'skipped');
  const run: TestRun = {
    ok,
    files: r.files,
    tests: r.counts.tests,
    pass: r.counts.pass,
    fail: r.counts.fail,
    output: r.output,
    message: r.message,
    ...(target.runnerInRecords === true ? { runner: target.runner } : {}),
    ...(r.report !== undefined ? { report: r.report } : {}),
    ...(r.details !== undefined ? { details: r.details } : {}),
  };
  runInfo.set(run, { results: r.results, failed: r.failed, runner: target.runner });
  return run;
}

/** The failing checks of a run (assertion failures and errored ones; not those that never ran), classified, sorted by file and name. */
function failuresOf(results: readonly CheckResult[]): ClassifiedFailure[] {
  return results
    .filter((x) => x.outcome === 'assertion' || x.outcome === 'errored')
    .map((x) => ({ name: x.name, file: x.file, ids: x.ids, assertion: x.outcome === 'assertion', error: x.error }))
    .sort((a, b) => cmp(a.file, b.file) || cmp(a.name, b.name));
}

/** How a unit is shown to its target. */
export function unitView(spec: Spec, id: string): UnitView {
  return { id, root: spec.root, dir: unitDirOf(spec.root, id), node: spec.nodes.get(id) ?? null, spec };
}

/** The run record of an in-place unit without `checks:`: nothing runs, and that is not a failure. */
const NO_CHECKS = "none: an in-place unit without 'checks' has no checks to run";

/** A run record with no checks run: `message` says why. A target whose records name their runner gets it named. */
function emptyRun(target: Target, ok: boolean, message: string): TestRun {
  const run: TestRun = { ok, files: [], tests: 0, pass: 0, fail: 0, output: '', message, ...(target.runnerInRecords === true ? { runner: target.runner } : {}) };
  runInfo.set(run, { results: [], failed: [], runner: target.runner });
  return run;
}

/**
 * TRACE-1..3 of a unit, from its target's citations: every node requirement is cited by a
 * check (TRACE-1) and by the implementation or a none-citation (TRACE-2); every cited ID exists
 * (TRACE-3). The words are the target's (`citationForms`).
 */
function traceFindings(spec: Spec, target: Target, id: string, node: BehaviourNode, analyses: FileAnalysis[], add: (req: string, file: string, line: number, message: string) => void): void {
  const forms = target.citationForms;
  const ip = node.inPlace;
  // An in-place unit: its code and checks are where its node says; a none-citation counts in any
  // of its code files; only its check files cite checks, and with no checks TRACE-1 does not apply.
  const fill = (tpl: string, rid: string): string => tpl.replaceAll('{unit}', id).replaceAll('{id}', rid);
  const checkFiles = new Set(ip?.checks ?? []);
  const implIds = new Set<string>();
  const checkIds = new Set<string>();
  for (const fa of analyses) {
    for (const c of fa.citations) {
      for (const cid of c.ids) {
        if (!spec.requirements.has(cid)) add('TRACE-3', fa.rel, c.line, `${forms.cites[c.kind]} cites ${cid}, which does not exist in the spec`);
        if (c.kind === 'req' && !fa.inCheck) implIds.add(cid);
        if (c.kind === 'req-none' && (c.counts !== false || ip !== null)) implIds.add(cid);
        if (c.kind === 'test' && (ip === null || checkFiles.has(fa.rel))) checkIds.add(cid);
      }
    }
  }
  for (const r of node.requirements) {
    if (ip === null) {
      if (!checkIds.has(r.id)) add('TRACE-1', r.file, r.line, fill(forms.missingCheck, r.id));
      if (!implIds.has(r.id)) add('TRACE-2', r.file, r.line, fill(forms.missingImpl, r.id));
      continue;
    }
    if (!checkIds.has(r.id) && ip.checks.length > 0) add('TRACE-1', r.file, r.line, `no ${forms.cites.test} in the in-place unit's checks (${pathList(node.checks)}) cites ${r.id}`);
    if (!implIds.has(r.id)) add('TRACE-2', r.file, r.line, `no ${forms.cites.req} ${r.id} and no ${forms.cites['req-none']} ${r.id} in the in-place unit's code (${pathList(node.code)})`);
  }
}

/** The paths an in-place unit names under `code:` or `checks:`, for a message: three at most. */
const pathList = (xs: string[]): string => (xs.length > 3 ? `${xs.slice(0, 3).join(', ')}, …` : xs.join(', '));

/**
 * The constraint checks of the units and, unless runUnitTests is false, their checks. Per unit:
 * HAND-EDIT (`handEdits`: a unit with a lock.json whose files differ from it fails; off for
 * `lock` and while regenerating), LAYOUT (an evidence directory of another target), one row
 * per requirement of each constraint in scope (mechanised by the unit's target: pass or fail on
 * its findings and, for TRACE-1..3, the core's; otherwise manual), the run, and SYMLINK.
 */
export function checkUnits(spec: Spec, ids: string[], runUnitTests = true, opts: { handEdits?: boolean } = {}): UnitCheck[] {
  const { root } = spec;
  const byTarget = new Map<string, string[]>();
  for (const id of ids) {
    const t = unitTarget(spec, id);
    byTarget.set(t, [...(byTarget.get(t) ?? []), id]);
  }
  const done = new Map<string, UnitCheck>();
  for (const [t, tids] of byTarget) {
    const target = targetCalled(spec, t);
    const traced = TRACE_IDS.some((x) => target.mechanised[x] !== undefined);
    const views = tids.map((id) => unitView(spec, id));
    // The core reads the citations once and lends them to the target's findings.
    if (traced) for (const v of views) if (v.node !== null) v.analyses = target.analyze(v, { scan: true });
    const found = target.findings(views, { implOnly: false });
    for (const v of views) {
      const { id, node } = v;
      if (node === null) {
        done.set(id, {
          id,
          ok: false,
          results: [{ id: 'graph', constraint: '-', status: 'fail', how: '', findings: [{ file: `gen/${id}`, line: 0, message: `no spec/nodes/${id}.md` }] }],
          tests: emptyRun(target, false, 'not run'),
          warnings: [],
        });
        continue;
      }
      const tf = found.get(id);
      const findings = new Map<string, Finding[]>();
      for (const [req, list] of tf?.byRequirement ?? []) findings.set(req, [...list]);
      const add = (req: string, file: string, line: number, message: string): void => {
        findings.set(req, [...(findings.get(req) ?? []), { file, line, message }]);
      };
      if (traced) traceFindings(spec, target, id, node, v.analyses ?? [], add);
      const results: ReqResult[] = [];
      const ip = node.inPlace;
      const notes: string[] = [];
      if (opts.handEdits === true && ip === null) {
        const he = handEditResult(root, id);
        if (he !== null) results.push(he);
      }
      if (ip !== null) {
        // An in-place unit's code may be edited: a change since its lock is reported, not failed.
        const lock = readLock(root, id);
        const drift = lock === null || lock === 'invalid' ? [] : lockDrift(root, id, lock, placedFiles(spec, id));
        if (drift.length > 0) notes.push(`code changed since review (${inPlaceLockRel(id)}): ${drift.map((d) => `${d.file} (${d.change})`).join(', ')}; review it, then lock ${id}`);
      }
      // Another target's evidence directory in this unit would be files outside every check.
      const foreign = [...new Set(spec.targetList.flatMap((x) => x.evidenceDirs))].filter((d) => !target.evidenceDirs.includes(d) && fs.existsSync(path.join(v.dir, d)));
      if (foreign.length > 0) {
        const owners = (d: string): string => spec.targetList.filter((x) => x.evidenceDirs.includes(d)).map((x) => x.name).join(' or ');
        results.push({ id: 'LAYOUT', constraint: '-', status: 'fail', how: 'evidence directories belong to other targets', findings: foreign.map((d) => ({ file: `gen/${id}/${d}/`, line: 0, message: `${d}/ is the evidence of a ${owners(d)} unit; a ${target.name} unit has none (its files would be outside every check)` })) });
      }
      for (const c of [...spec.constraints.values()].sort((a, b) => cmp(a.id, b.id))) {
        if (!inScope(c, id, target.name, ip !== null)) continue;
        for (const r of c.requirements) {
          // An in-place unit without checks has none to cite requirements: TRACE-1 does not apply.
          if (ip !== null && ip.checks.length === 0 && r.id === 'TRACE-1') continue;
          const how = target.mechanised[r.id];
          const f = (findings.get(r.id) ?? []).sort((a, b) => cmp(a.file, b.file) || a.line - b.line);
          results.push(how === undefined
            ? { id: r.id, constraint: c.id, status: 'manual', how: 'not mechanised', findings: [] }
            : { id: r.id, constraint: c.id, status: f.length > 0 ? 'fail' : 'pass', how, findings: f });
        }
      }
      const tests = ip !== null && ip.checks.length === 0 ? emptyRun(target, true, NO_CHECKS) : runUnitTests ? runUnit(target, spec, id) : emptyRun(target, true, 'skipped');
      done.set(id, { id, ok: results.every((r) => r.status !== 'fail') && tests.ok, results, tests, warnings: tf?.warnings ?? [], ...(ip !== null ? { placement: 'in-place' as const } : {}), ...(notes.length > 0 ? { notes } : {}) });
    }
  }
  return ids.flatMap((id) => {
    const u = done.get(id);
    if (!u) return [];
    // A symlink is neither hashed into a lock nor read by any check: none is allowed, in any target.
    const links = unitSymlinks(spec.root, id);
    if (links.length > 0) {
      u.results.unshift({ id: 'SYMLINK', constraint: '-', status: 'fail', how: 'a unit holds no symlinks (they are neither hashed nor checked)', findings: links.map((l) => ({ file: l, line: 0, message: 'symlink' })) });
      u.ok = false;
    }
    return [u];
  });
}

/** Symlinks at or under gen/<id>/ (root-relative posix paths, sorted): gen/<id> itself when it is one. */
export function unitSymlinks(root: string, id: string): string[] {
  const dir = unitDirOf(root, id);
  const out: string[] = [];
  try {
    if (fs.lstatSync(dir).isSymbolicLink()) return [relTo(root, dir)];
  } catch {
    return [];
  }
  const walk = (d: string): void => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isSymbolicLink()) out.push(relTo(root, p));
      else if (e.isDirectory()) walk(p);
    }
  };
  walk(dir);
  return out.sort(cmp);
}

/** The HAND-EDIT row of a check: a unit with a lock.json whose files differ from it (code is never fixed by hand). */
export function handEditResult(root: string, id: string): ReqResult | null {
  const lock = readLock(root, id);
  if (lock === 'invalid') return { id: 'HAND-EDIT', constraint: '-', status: 'fail', how: 'lock.json is unreadable', findings: [{ file: `gen/${id}/lock.json`, line: 0, message: 'not a lock written by specgraph lock' }] };
  if (lock === null) return null;
  const drift = lockDrift(root, id, lock);
  if (drift.length === 0) return null;
  return {
    id: 'HAND-EDIT',
    constraint: '-',
    status: 'fail',
    how: 'files differ from lock.json (code is never fixed by hand; --allow-unlocked-changes while regenerating)',
    findings: drift.map((d) => ({ file: `gen/${id}/${d.file}`, line: 0, message: d.change })),
  };
}

// ---------------------------------------------------------------------------
// Trace

interface TraceHit {
  file: string;
  line: number;
  kind: Citation['kind'];
  name: string;
  note: string;
  inCheck: boolean;
}

/** The units whose files are read: those in gen/, and the in-place units. */
export const placedUnits = (spec: Spec): string[] => [...new Set([...spec.units, ...inPlaceIds(spec)])].sort(cmp);

function allCitations(spec: Spec): { fa: FileAnalysis; c: Citation }[] {
  const out: { fa: FileAnalysis; c: Citation }[] = [];
  for (const id of placedUnits(spec)) for (const fa of analyzeUnit(spec, id, false)) for (const c of fa.citations) out.push({ fa, c });
  return out;
}

function traceId(spec: Spec, id: string) {
  const req = spec.requirements.get(id) ?? null;
  const impl: TraceHit[] = [];
  const tests: TraceHit[] = [];
  for (const { fa, c } of allCitations(spec)) {
    if (!c.ids.includes(id)) continue;
    const hit: TraceHit = { file: fa.rel, line: c.line, kind: c.kind, name: c.name, note: c.note, inCheck: fa.inCheck };
    if (c.kind === 'req' || c.kind === 'req-none') impl.push(hit);
    else tests.push(hit);
  }
  return { id, known: req !== null, requirement: req, impl, tests };
}

function tracePath(spec: Spec, arg: string, cwd: string) {
  const m = /^(.*):(\d+)$/.exec(arg);
  const p = m ? (m[1] ?? arg) : arg;
  const line = m ? Number(m[2]) : null;
  const candidates = [path.resolve(cwd, p), path.resolve(spec.root, p)];
  const abs = candidates.find((c) => fs.existsSync(c) && fs.statSync(c).isFile());
  if (abs === undefined) return null;
  const rel = relTo(spec.root, abs);
  type Cited = { id: string; lines: number[] };
  const cited: Cited[] = [];
  const cite = (id: string, l: number): void => {
    const e = cited.find((x) => x.id === id);
    if (e) e.lines.push(l);
    else cited.push({ id, lines: [l] });
  };
  if (abs.endsWith('.md')) {
    let reqs = [...spec.requirements.values()].filter((r) => r.file === rel);
    if (line !== null) {
      const before = reqs.filter((r) => r.line <= line);
      const last = before[before.length - 1];
      reqs = last ? [last] : [];
    }
    for (const r of reqs) cite(r.id, r.line);
  } else {
    const genDir = path.join(spec.root, 'gen');
    // A file of an in-place unit is read as that unit reads it.
    const placed = inPlaceIds(spec).find((u) => [...(spec.nodes.get(u)?.inPlace?.code ?? []), ...(spec.nodes.get(u)?.inPlace?.checks ?? [])].includes(rel));
    const unit = placed ?? (isInside(abs, genDir) ? (path.relative(genDir, abs).split(path.sep)[0] ?? '') : '');
    const inCheck = placed !== undefined ? (spec.nodes.get(placed)?.inPlace?.checks.includes(rel) ?? false) : unit !== '' && isInside(abs, path.join(genDir, unit, 'check'));
    // A file of a unit whose target reads no single file (or of an in-place unit) is found in the
    // unit's analysis; any other file, by the first target that reads it on its own.
    const own = unit !== '' && (placed !== undefined || ownTarget(spec, unit).traceFile === undefined) ? analyzeUnit(spec, unit, false).find((x) => x.abs === abs) : undefined;
    const alone = (): FileAnalysis | undefined => {
      for (const t of spec.targetList) {
        const r = t.traceFile?.(abs, rel, inCheck);
        if (r) return r;
      }
      return undefined;
    };
    const fa = own ?? alone() ?? { citations: [] as Citation[] };
    let cs = fa.citations;
    if (line !== null) {
      const before = cs.filter((c) => c.line <= line);
      const last = before[before.length - 1];
      if (!last) cs = [];
      else if (last.kind === 'req' || last.kind === 'req-none') {
        // the contiguous run of req comments ending at `last`
        const run: Citation[] = [last];
        let l = last.line - 1;
        for (;;) {
          const prev = before.find((c) => c.line === l && (c.kind === 'req' || c.kind === 'req-none'));
          if (!prev) break;
          run.unshift(prev);
          l--;
        }
        cs = run;
      } else cs = [last];
    }
    for (const c of cs) for (const id of c.ids) cite(id, c.line);
  }
  return {
    file: rel,
    line,
    ids: cited.map((c) => {
      const r = spec.requirements.get(c.id);
      return { id: c.id, known: r !== undefined, text: r?.text ?? '', owner: r?.owner ?? '', where: r ? `${r.file}:${r.line}` : '', lines: c.lines };
    }),
  };
}

// ---------------------------------------------------------------------------
// Impact

export interface ImpactUnit {
  id: string;
  kind: 'behaviour' | 'constraint';
  total: number;
  fraction: number;
  requirements: { id: string; text: string; where: string }[];
  tests: TraceHit[];
  code: TraceHit[];
}

export interface Impact {
  inputs: { arg: string; kind: string; requirements: string[] }[];
  unknown: string[];
  units: ImpactUnit[];
  dependents: { id: string; via: string[] }[];
  totals: { units: number; requirements: number; tests: number; code: number; dependents: number };
}

/** Requirement IDs named by an `affects` / `about` entry (a requirement ID, or a node / constraint id = all of its requirements). */
function expandRef(spec: Spec, x: string): string[] {
  if (spec.requirements.has(x)) return [x];
  const doc = spec.nodes.get(x) ?? spec.constraints.get(x);
  return doc ? doc.requirements.map((r) => r.id) : [];
}

export function impact(spec: Spec, args: string[]): Impact {
  const inputs: Impact['inputs'] = [];
  const unknown: string[] = [];
  for (const arg of args) {
    let kind = '';
    let refs: string[] = [];
    const dec = spec.decisions.get(arg);
    const up = spec.upstream.get(arg);
    const hole = spec.holes.get(arg);
    // A record that no longer stands drives nothing: it is named, with no requirements.
    if (dec) [kind, refs] = isStanding(dec) ? ['decision', dec.affects] : [`decision, ${dec.status}${dec.supersededBy !== '' ? ` by ${dec.supersededBy}` : ''}`, []];
    else if (up) [kind, refs] = isStanding(up) ? ['upstream', up.affects] : ['upstream, withdrawn', []];
    else if (hole) [kind, refs] = ['hole', hole.about];
    else if (spec.requirements.has(arg)) [kind, refs] = ['requirement', [arg]];
    else if (spec.nodes.has(arg)) [kind, refs] = ['node', [arg]];
    else if (spec.constraints.has(arg)) [kind, refs] = ['constraint', [arg]];
    else {
      unknown.push(arg);
      continue;
    }
    inputs.push({ arg, kind, requirements: [...new Set(refs.flatMap((x) => expandRef(spec, x)))].sort(cmp) });
  }
  const touched = new Set(inputs.flatMap((i) => i.requirements));
  const groups = new Map<string, ImpactUnit>();
  const groupOf = (r: Requirement): ImpactUnit => {
    let g = groups.get(r.owner);
    if (!g) {
      const doc = r.ownerKind === 'behaviour' ? spec.nodes.get(r.owner) : spec.constraints.get(r.owner);
      g = { id: r.owner, kind: r.ownerKind, total: doc?.requirements.length ?? 0, fraction: 0, requirements: [], tests: [], code: [] };
      groups.set(r.owner, g);
    }
    return g;
  };
  for (const id of [...touched].sort(cmp)) {
    const r = spec.requirements.get(id);
    if (r) groupOf(r).requirements.push({ id, text: r.text, where: `${r.file}:${r.line}` });
  }
  const allTests = new Set<string>();
  const allCode = new Set<string>();
  for (const { fa, c } of allCitations(spec)) {
    const owners = new Set<ImpactUnit>();
    for (const cid of c.ids) {
      const r = touched.has(cid) ? spec.requirements.get(cid) : undefined;
      if (r) owners.add(groupOf(r));
    }
    if (owners.size === 0) continue;
    const isCode = c.kind === 'req' || c.kind === 'req-none';
    if (isCode && fa.inCheck) continue;
    const hit: TraceHit = { file: fa.rel, line: c.line, kind: c.kind, name: c.name, note: c.note, inCheck: fa.inCheck };
    (isCode ? allCode : allTests).add(`${hit.file}:${hit.line}`);
    for (const g of owners) (isCode ? g.code : g.tests).push(hit);
  }
  const units = [...groups.values()].sort((a, b) => cmp(a.kind, b.kind) || cmp(a.id, b.id));
  for (const g of units) g.fraction = g.total === 0 ? 0 : g.requirements.length / g.total;
  const touchedUnits = new Set(units.filter((g) => g.kind === 'behaviour').map((g) => g.id));
  const dependents: Impact['dependents'] = [];
  for (const n of [...spec.nodes.values()].sort((a, b) => cmp(a.id, b.id))) {
    if (touchedUnits.has(n.id)) continue;
    const via = n.depends.filter((d) => touchedUnits.has(d)).sort(cmp);
    if (via.length > 0) dependents.push({ id: n.id, via });
  }
  return {
    inputs,
    unknown,
    units,
    dependents,
    totals: { units: units.length, requirements: touched.size, tests: allTests.size, code: allCode.size, dependents: dependents.length },
  };
}

// ---------------------------------------------------------------------------
// Plan, red-first evidence

/** `review`: an in-place unit's verdict: review the code citing the changed requirements, then lock. */
export type PlanVerdict = 'selective' | 'full' | 'review';

export interface Plan {
  unit: string;
  /** An in-place unit's plan is a review, not a choice of tier. */
  placement: 'in-place' | 'generated';
  status: StatusKind;
  reasons: string[];
  /** null unless the unit is stale-body. */
  changes: NodeChanges | null;
  /** Tests (in check/) whose names cite a changed, added or removed ID: the checks to regenerate. */
  checks: { file: string; line: number; name: string; kind: Citation['kind']; ids: string[] }[];
  /** `// req:` / `// req-none:` locations (outside check/) citing them: the code to re-check. */
  code: { file: string; line: number; kind: Citation['kind']; ids: string[] }[];
  vectorsChanged: boolean;
  /** null unless the unit is stale-body. */
  verdict: PlanVerdict | null;
  /** Why a full regeneration is required (empty for the selective path). */
  fullReasons: string[];
  /** Units that depend on this one: rechecked after its lock when its contract changed. */
  dependants: string[];
  /** An in-place unit's files changed since its lock (`file (change)`); [] otherwise. */
  changedFiles: string[];
  warnings: string[];
}

/** Units whose `depends` names `id`, in build order. */
function dependantsOf(spec: Spec, id: string): string[] {
  return spec.order.filter((n) => spec.nodes.get(n)?.depends.includes(id) === true);
}

/**
 * The closing lines of every lock form of `id`: the dependants now in `recheck` (or `stale-dep`)
 * because of it, and the command to run; nothing when there are none.
 */
export function dependantsToRecheck(spec: Spec, id: string): string[] {
  const hit: { id: string; why: string }[] = [];
  for (const d of dependantsOf(spec, id)) {
    const n = spec.nodes.get(d);
    if (!n) continue;
    const st = unitStatus(spec, n);
    if (st.status === 'recheck' && st.recheckDeps.includes(id)) hit.push({ id: d, why: `recheck: ${id} changed without changing its contract` });
    else if (st.status === 'stale-dep' && st.staleDeps.includes(id)) hit.push({ id: d, why: `stale-dep: ${id}'s contract changed` });
  }
  if (hit.length === 0) return [];
  const w = Math.max(...hit.map((h) => h.id.length)) + 2;
  return [
    `dependants to recheck because ${id} changed (${hit.length}):`,
    ...hit.map((h) => `  ${pad(h.id, w)}${h.why}`),
    `next: recheck ${hit.map((h) => h.id).join(' ')}`,
  ];
}

/** Every unit that depends on `id`, directly or transitively, in build order. */
export function transitiveDependants(spec: Spec, id: string): string[] {
  const hit = new Set<string>();
  const walk = (u: string): void => {
    for (const d of dependantsOf(spec, u)) {
      if (!hit.has(d)) {
        hit.add(d);
        walk(d);
      }
    }
  };
  walk(id);
  return spec.order.filter((u) => hit.has(u));
}

/**
 * Run the checks of every unit that depends on `id` (transitively) and has a lock, after a lock
 * of `id`: its code as now locked is what they run against. Files that differ from a dependant's
 * own lock are not what is asked here (hand edits stay check's business). `lines` report them;
 * `failed` names the dependants whose check failed.
 */
export function dependantChecks(spec: Spec, id: string): { lines: string[]; failed: string[] } {
  const ids = transitiveDependants(spec, id).filter((d) => (isInPlace(spec, d) || fs.existsSync(unitDirOf(spec.root, d))) && readLock(spec.root, d) !== null);
  if (ids.length === 0) return { lines: [], failed: [] };
  const results = checkUnits(spec, ids, true, { handEdits: false });
  const failed = results.filter((u) => !u.ok).map((u) => u.id);
  const w = Math.max(...ids.map((x) => x.length)) + 2;
  const lines = [`checks of the locked units that depend on ${id} (${ids.length}):`];
  for (const u of results) {
    lines.push(`  ${pad(u.id, w)}${u.ok ? 'pass' : 'FAILED'}  (${u.tests.message})`);
    if (!u.ok) lines.push(...failureLines(u).map((l) => `  ${l}`));
  }
  return { lines, failed };
}

/** What `plan` reports for a unit; also the gate of `redfirst` and `lock --selective`. */
export function planUnit(spec: Spec, node: BehaviourNode): Plan {
  const st = unitStatus(spec, node);
  const ip = node.inPlace !== null;
  const plan: Plan = { unit: node.id, placement: ip ? 'in-place' : 'generated', status: st.status, reasons: st.reasons, changes: null, checks: [], code: [], vectorsChanged: false, verdict: null, fullReasons: [], dependants: [], changedFiles: [], warnings: [] };
  if (ip) {
    const lock = readLock(spec.root, node.id);
    if (lock !== null && lock !== 'invalid') plan.changedFiles = lockDrift(spec.root, node.id, lock, placedFiles(spec, node.id)).map((d) => `${d.file} (${d.change})`);
  }
  if (st.status !== 'stale-body' || st.changes === null) return plan;
  const c = st.changes;
  const t = spec.selective;
  plan.changes = c;
  plan.vectorsChanged = c.sections.includes('vectors');
  const ids = new Set(c.ids);
  for (const fa of analyzeUnit(spec, node.id, false)) {
    for (const cit of fa.citations) {
      const cited = cit.ids.filter((x) => ids.has(x));
      if (cited.length === 0) continue;
      if (cit.kind === 'req' || cit.kind === 'req-none') {
        if (!fa.inCheck) plan.code.push({ file: fa.rel, line: cit.line, kind: cit.kind, ids: cited });
      } else if (fa.isTest) plan.checks.push({ file: fa.rel, line: cit.line, name: cit.name, kind: cit.kind, ids: cited });
    }
  }
  if (ip) {
    // No tier to choose: the code and checks citing the change are reviewed, then locked.
    if (c.sections.includes('contract')) plan.dependants = dependantsOf(spec, node.id);
    if (plan.vectorsChanged && c.ids.length === 0) plan.warnings.push('the ## Vectors section changed but no requirement did: review the checks that use the vectors');
    plan.verdict = 'review';
    return plan;
  }
  if (c.sections.includes('contract')) {
    plan.dependants = dependantsOf(spec, node.id);
    plan.fullReasons.push(`the ## Contract section changed${plan.dependants.length > 0 ? `; after the lock, recheck the dependants: ${plan.dependants.join(', ')}` : ' (no unit depends on it)'}`);
  }
  if (!c.available) plan.fullReasons.push('the lock predates per-requirement hashes (an old lock): what changed is unknown');
  if (st.patches >= t.maxPatches) plan.fullReasons.push(`the patch counter is at maxPatches (${st.patches} of ${t.maxPatches})`);
  if (c.fraction > t.maxChanged) plan.fullReasons.push(`${changedFraction(c)} exceeds maxChanged (${pct(t.maxChanged)})`);
  else if (c.available && c.cumulative.length > 0 && c.fraction >= t.warnChanged) plan.warnings.push(`${changedFraction(c)} is at or above warnChanged (${pct(t.warnChanged)}): a full regeneration is advised`);
  if (c.available && plan.vectorsChanged && c.ids.length === 0) {
    plan.warnings.push('the ## Vectors section changed but no requirement did: a red-first run captures only changed requirement IDs, so if behaviour changed, edit the requirement it belongs to');
  }
  plan.verdict = plan.fullReasons.length > 0 ? 'full' : 'selective';
  return plan;
}

/** "2 of 5 requirements changed since the last full lock (40%)" */
function changedFraction(c: NodeChanges): string {
  return `${c.cumulative.length} of ${c.total} requirements changed since the last full lock, counting this change (${pct(c.fraction)})`;
}

/** A failing test of a red-first run that did not reach an assertion: the check itself may be broken. */
export interface ErroredTest extends FailingTest {
  /** The first line of the error's message, at most 200 characters. */
  error: string;
}

/** gen/<id>/redfirst.json: the red-first run of regenerated checks against the old code. */
export interface RedFirst {
  nodeHash: string;
  changed: string[];
  /** The failing tests the verdict counts: the assertion failures, and the errored tests too once accepted. */
  failing: FailingTest[];
  /** Every failing test that did not reach an assertion (another error, a timeout, a load failure). */
  errored: ErroredTest[];
  /** The reason given with --accept-errored, or null: then any errored test makes the verdict 'errored checks'. */
  acceptedErrored: string | null;
  captured: string[];
  unrelatedFailures: string[];
  /** Changed IDs no failing test captures, each with the reason given for it (`--uncaptured <ID>=<reason>`). */
  uncapturedReasons: Record<string, string>;
  /** The check files the run ran (unit-relative path → sha256), and their filesHash; null in a record written before they were. */
  checkFiles: Record<string, string> | null;
  checkHash: string | null;
}

export type RedFirstVerdict = 'captured' | 'partly captured' | 'not captured' | 'unrelated failures' | 'errored checks';

/** Changed IDs that no failing test captures and no reason explains. */
export function unexplainedUncaptured(r: RedFirst): string[] {
  return r.changed.filter((x) => !r.captured.includes(x) && r.uncapturedReasons[x] === undefined);
}

/**
 * Errored checks first (nothing else can be read while a check may be broken), then unrelated
 * failures; then captured when every changed ID is captured (or has a recorded reason), partly
 * captured when some are and others are neither, not captured when none is.
 */
export function redFirstVerdict(r: RedFirst): RedFirstVerdict {
  if (r.errored.length > 0 && r.acceptedErrored === null) return 'errored checks';
  if (r.unrelatedFailures.length > 0) return 'unrelated failures';
  if (r.captured.length === 0) return 'not captured';
  return unexplainedUncaptured(r).length > 0 ? 'partly captured' : 'captured';
}

/** The unit's check files (unit-relative path → sha256 of the content), records excluded. */
export function checkFileHashes(root: string, id: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [rel, abs] of [...unitFiles(root, id)].sort((a, b) => cmp(a[0], b[0]))) if (!isImplFile(rel)) out[rel] = sha256(fs.readFileSync(abs));
  return out;
}

/**
 * How the check files now differ from the ones a red-first run ran: recorded files modified or
 * removed, and files added since. Added files the unit's target allows (`addedChecks`: the killing
 * tests of mutation gaps, README, "Changing a requirement", step 6) are not listed.
 */
export function checkFilesSince(root: string, id: string, recorded: Record<string, string>, allows: (rel: string) => boolean = () => false): string[] {
  const now = checkFileHashes(root, id);
  const out: string[] = [];
  for (const [rel, h] of Object.entries(recorded)) {
    if (now[rel] === undefined) out.push(`${rel} (removed)`);
    else if (now[rel] !== h) out.push(`${rel} (modified)`);
  }
  for (const rel of Object.keys(now)) if (recorded[rel] === undefined && !allows(rel)) out.push(`${rel} (added)`);
  return out.sort(cmp);
}

const redFirstPath = (root: string, id: string): string => path.join(unitDirOf(root, id), 'redfirst.json');

/** gen/<id>/redfirst.json, or null when absent, or 'invalid' (also one written before errored tests were told apart). */
export function readRedFirst(root: string, id: string): RedFirst | null | 'invalid' {
  const p = redFirstPath(root, id);
  if (!fs.existsSync(p)) return null;
  let v: unknown;
  try {
    v = JSON.parse(fs.readFileSync(p, 'utf8'));
  } catch {
    return 'invalid';
  }
  if (!isPlainObject(v)) return 'invalid';
  const strs = (x: unknown): x is string[] => Array.isArray(x) && x.every((e) => typeof e === 'string');
  const { nodeHash, changed, failing, errored, acceptedErrored, captured, unrelatedFailures, uncapturedReasons, checkFiles, checkHash } = v;
  if (typeof nodeHash !== 'string' || !strs(changed) || !strs(captured) || !strs(unrelatedFailures) || !Array.isArray(failing) || !Array.isArray(errored)) return 'invalid';
  if (uncapturedReasons !== undefined && !isStringRecord(uncapturedReasons)) return 'invalid';
  if (checkFiles !== undefined && !isStringRecord(checkFiles)) return 'invalid';
  if (checkHash !== undefined && typeof checkHash !== 'string') return 'invalid';
  if (acceptedErrored !== null && (typeof acceptedErrored !== 'string' || acceptedErrored.trim() === '')) return 'invalid';
  const fs2: FailingTest[] = [];
  for (const f of failing) {
    if (!isPlainObject(f) || typeof f['name'] !== 'string' || typeof f['file'] !== 'string' || !strs(f['ids'])) return 'invalid';
    fs2.push({ name: f['name'], file: f['file'], ids: f['ids'] });
  }
  const er: ErroredTest[] = [];
  for (const f of errored) {
    if (!isPlainObject(f) || typeof f['name'] !== 'string' || typeof f['file'] !== 'string' || !strs(f['ids']) || typeof f['error'] !== 'string') return 'invalid';
    er.push({ name: f['name'], file: f['file'], ids: f['ids'], error: f['error'] });
  }
  return { nodeHash, changed, failing: fs2, errored: er, acceptedErrored, captured, unrelatedFailures, uncapturedReasons: uncapturedReasons ?? {}, checkFiles: checkFiles ?? null, checkHash: checkHash ?? null };
}

/**
 * gen/<id>/recheck.json: a failing `recheck` of the unit's locked files, the evidence a selective
 * lock with the node unchanged requires. A passing recheck removes it; every lock removes it.
 */
export interface RecheckRecord {
  nodeHash: string;
  /** filesHash of the check files and of the implementation the recheck ran. */
  checkHash: string;
  implHash: string;
  /** The failing tests, and the failing constraint checks as `<ID> <file>:<line> <message>`. */
  failing: FailingTest[];
  findings: string[];
  /** What the unit was in recheck for: constraints changed, dependencies changed (contract or node). */
  constraints: string[];
  deps: string[];
}

const recheckPath = (root: string, id: string): string => path.join(unitDirOf(root, id), 'recheck.json');

/** gen/<id>/recheck.json, or null when absent, or 'invalid'. */
export function readRecheck(root: string, id: string): RecheckRecord | null | 'invalid' {
  const v = readUnitRecord(root, id, 'recheck.json');
  if (v === null || v === 'invalid') return v;
  const strs = (x: unknown): x is string[] => Array.isArray(x) && x.every((e) => typeof e === 'string');
  const { nodeHash, checkHash, implHash, failing, findings, constraints, deps } = v;
  if (typeof nodeHash !== 'string' || typeof checkHash !== 'string' || typeof implHash !== 'string' || !Array.isArray(failing) || !strs(findings) || !strs(constraints) || !strs(deps)) return 'invalid';
  const fl: FailingTest[] = [];
  for (const f of failing) {
    if (!isPlainObject(f) || typeof f['name'] !== 'string' || typeof f['file'] !== 'string' || !strs(f['ids'])) return 'invalid';
    fl.push({ name: f['name'], file: f['file'], ids: f['ids'] });
  }
  return { nodeHash, checkHash, implHash, failing: fl, findings, constraints, deps };
}

/** Implementation files (outside check/) that differ from the lock. */
function implDrift(root: string, id: string, lock: Lock): ReturnType<typeof lockDrift> {
  return lockDrift(root, id, lock).filter((d) => isImplFile(d.file));
}

// ---------------------------------------------------------------------------
// Upstream clones

export interface FetchResult {
  name: string;
  url: string;
  commit: string;
  action: 'fetched' | 'refetched' | 'current' | 'failed';
  /** The commit the directory was at before a re-fetch; null if it was not a clone. */
  previous: string | null;
  error: string;
}

/** Run git; `ok` when it exits with one of `okStatus` (default 0; `git diff --no-index` exits 1 on a difference). */
export function git(args: string[], cwd: string, okStatus: readonly number[] = [0]): { ok: boolean; out: string } {
  const r = spawnSync('git', args, {
    cwd,
    encoding: 'utf8',
    env: { ...process.env, GIT_TERMINAL_PROMPT: '0', GIT_LFS_SKIP_SMUDGE: '1' },
    timeout: 10 * 60 * 1000,
    maxBuffer: 64 * 1024 * 1024,
  });
  if (r.error) {
    const missing = 'code' in r.error && r.error.code === 'ENOENT';
    return { ok: false, out: missing ? 'git is not on the PATH (fetch-upstream needs git)' : r.error.message };
  }
  return { ok: r.status !== null && okStatus.includes(r.status), out: `${r.stdout ?? ''}${r.stderr ?? ''}`.trim() };
}

/** Blobs by object id, read in one `git cat-file --batch`; a string is the error. */
export function gitBlobs(cwd: string, ids: string[]): Map<string, Buffer> | string {
  const out = new Map<string, Buffer>();
  if (ids.length === 0) return out;
  const r = spawnSync('git', ['cat-file', '--batch'], { cwd, input: ids.join('\n') + '\n', maxBuffer: 1024 * 1024 * 1024 });
  if (r.error || r.status !== 0) return `git cat-file failed: ${r.error?.message ?? r.stderr.toString()}`;
  const buf = r.stdout;
  let at = 0;
  while (at < buf.length) {
    const nl = buf.indexOf(10, at);
    if (nl < 0) break;
    const m = /^([0-9a-f]+) blob (\d+)$/.exec(buf.subarray(at, nl).toString('utf8'));
    if (!m) return `git cat-file: unexpected output '${buf.subarray(at, nl).toString('utf8')}'`;
    const size = Number(m[2]);
    out.set(m[1] ?? '', buf.subarray(nl + 1, nl + 1 + size));
    at = nl + 1 + size + 1;
  }
  return out;
}

/**
 * The unit's implementation files (records excluded) as committed at `commit`: unit-relative
 * path → content; a string is the error (not a git repository, git failed).
 */
export function implAtCommit(root: string, id: string, commit: string): Map<string, Buffer> | string {
  const top = git(['rev-parse', '--show-toplevel'], root);
  if (!top.ok) return top.out.includes('not on the PATH') ? 'git is not on the PATH' : `${root} is not inside a git repository`;
  const rel = relTo(fs.realpathSync(top.out), fs.realpathSync(unitDirOf(root, id)));
  const ls = git(['ls-tree', '-r', '--full-tree', commit, '--', `${rel}/`], root);
  if (!ls.ok) return `git ls-tree failed: ${ls.out}`;
  const entries: { file: string; blob: string }[] = [];
  for (const line of ls.out.split('\n')) {
    const m = /^\d+ blob ([0-9a-f]+)\t(.*)$/.exec(line);
    if (!m) continue;
    const file = (m[2] ?? '').slice(rel.length + 1);
    if (isImplFile(file) && !isUnitRecord(root, file)) entries.push({ file, blob: m[1] ?? '' });
  }
  const blobs = gitBlobs(root, [...new Set(entries.map((e) => e.blob))]);
  if (typeof blobs === 'string') return blobs;
  return new Map(entries.map((e) => [e.file, blobs.get(e.blob) ?? Buffer.alloc(0)]));
}

/**
 * The implementation files whose content at `commit` differs from what lock.json records
 * (added, removed or modified), sorted; empty when the commit holds the locked generation.
 */
export function implDriftAt(root: string, id: string, commit: string, lock: Lock): string[] | { error: string } {
  const at = implAtCommit(root, id, commit);
  if (typeof at === 'string') return { error: at };
  const locked = new Map(Object.entries(lock.files).filter(([f]) => isImplFile(f)));
  const out = new Set<string>();
  for (const [f, h] of locked) if (at.get(f) === undefined || sha256(at.get(f) ?? '') !== h) out.add(f);
  for (const f of at.keys()) if (!locked.has(f)) out.add(f);
  return [...out].sort(cmp);
}

/**
 * Clone `src` at its pinned commit into <root>/.upstream/<name>/: a shallow fetch of that
 * one commit. Skipped when the directory is already at it; otherwise fetched into a
 * temporary directory that replaces the old one only once the fetch succeeded.
 */
export function fetchSource(root: string, src: UpstreamSource): FetchResult {
  const base = path.join(root, '.upstream');
  const dir = path.join(base, src.name);
  const res: FetchResult = { name: src.name, url: src.url, commit: src.commit, action: 'failed', previous: null, error: '' };
  const exists = fs.existsSync(dir);
  if (exists) {
    const head = git(['rev-parse', 'HEAD'], dir);
    const top = git(['rev-parse', '--show-toplevel'], dir);
    const isClone = head.ok && top.ok && path.resolve(top.out) === fs.realpathSync(dir);
    if (isClone && head.out === src.commit) return { ...res, action: 'current' };
    res.previous = isClone ? head.out : null;
  }
  fs.mkdirSync(base, { recursive: true });
  const tmp = fs.mkdtempSync(path.join(base, `.${src.name}.fetch-`));
  const fail = (what: string, out: string): FetchResult => {
    fs.rmSync(tmp, { recursive: true, force: true });
    return { ...res, error: `${what}: ${out.split('\n').slice(-3).join(' ')}` };
  };
  for (const [what, args] of [
    ['git init', ['init', '-q']],
    ['git remote add', ['remote', 'add', 'origin', src.url]],
    ['git fetch', ['fetch', '-q', '--depth', '1', 'origin', src.commit]],
    ['git checkout', ['-c', 'advice.detachedHead=false', 'checkout', '-q', '--detach', 'FETCH_HEAD']],
  ] as const) {
    const r = git([...args], tmp);
    if (!r.ok) return fail(what, r.out);
  }
  const head = git(['rev-parse', 'HEAD'], tmp);
  if (!head.ok || head.out !== src.commit) return fail('verify', `HEAD is ${head.out}, not ${src.commit}`);
  if (exists) fs.rmSync(dir, { recursive: true, force: true });
  fs.renameSync(tmp, dir);
  return { ...res, action: exists ? 'refetched' : 'fetched' };
}

// ---------------------------------------------------------------------------
// CLI

export interface RunResult {
  code: number;
  stdout: string;
  stderr: string;
}

const CORE_USAGE = `usage: specgraph [--root <dir>] [--json] <command>
  init --target <name>=<module path> [--target ...] [--default <name>]
                              set up the spec root: layout, constraint libraries, spec/config.json, the
                              "spec" package script, .gitignore, what each target sets up; then status
  doctor                      check the setup (Node, git, config, targets, constraints); exit 1 if one fails
  status [--verbose]          unit staleness, graph validation, build order, authored records
  check [id...] [--allow-unlocked-changes] [--no-tests]
                              constraint checks + unit tests (default: all units in gen/);
                              a locked unit whose files differ from lock.json fails (HAND-EDIT);
                              --no-tests: the constraint checks only, nothing in check/ is run
  lock [--selective | --clarification | --regenerated "<reason>"] <id>
                              write gen/<id>/lock.json if check <id> passes and no blocking hole is open;
                              a full lock resets the generation (with the node unchanged and files
                              changed, only with --regenerated, whose reason it records; with the node
                              unchanged and no implementation file changed, it keeps it); --selective
                              (after a captured redfirst, or a failing recheck, and a complete mutate
                              --changed) adds a patch; --clarification (no implementation file changed,
                              a not-captured redfirst) keeps it; then runs the checks of the locked
                              units that depend on <id>, exit 1 if one fails; an in-place unit (code: in
                              its node) takes the plain form only, after review: spec/locks/<id>.json
  plan <id>                   for a stale-body unit: changed requirements, the checks and code citing them,
                              and whether the selective path is available
  redfirst <id> [--accept-errored "<reason>"] [--uncaptured <REQ-ID>="<reason>" ...]
                              run the regenerated checks of a stale-body unit against its old code; write
                              gen/<id>/redfirst.json (errored checks / unrelated failures / captured /
                              partly captured / not captured); --accept-errored counts tests that threw
                              before an assertion as failing, recording the reason; --uncaptured records
                              why a changed requirement needs no failing test
  recheck [id...]             re-run checks + tests of locked units whose constraints or dependencies changed
                              (default: all in recheck and stale-dep, in build order, those whose recheck a
                              dependency caused once it is fresh); if they pass, rewrite only those hashes;
                              if they fail, write gen/<id>/recheck.json (the evidence for lock --selective)
  mutate <id> [--sample <n>] [--seed <s>] [--only <mutant,...>] [--rerun] [--jobs <n>] [--extra <file.json>]
                              mutation testing of the unit's checks: run mutants of its implementation against
                              its tests, accumulate the outcomes in gen/<id>/mutation.json, report the survivors
  mutate <id> --changed [--ref <ref>] [--rerun] [--jobs <n>] [--extra <file.json>]
                              every mechanical mutant on a line that differs from <ref> (default HEAD, which
                              holds the locked generation): the evidence lock --selective requires
  mutate <id> --classify <mutant>=equivalent|unpromised|gap [--note <text>] ...
                              record the judgment of a survivor
  mutate <id> --show <mutant> | --materialize <mutant> <dir> | --list
                              print a mutant as a diff | write the mutated tree to <dir> | list the mutants
  compare <id> [--ref <ref>] [--cases <n>] [--seed <s>]
                              compare the generation committed at <ref> (default HEAD) with the working tree:
                              behaviour (%CASES%), old checks on new code, new checks on old code;
                              write gen/<id>/compare.json
  trace <REQ-ID | path[:line]>
  impact <id...>              blast radius of a decision / upstream / hole / requirement / node id
  holes [--owner] [--all]     open holes by class (--all: resolved too; --owner: what needs the owner)
  suspect [--strict]          links from decisions, upstream records and holes whose target changed since the
                              record was reviewed (exit 3), and links never reviewed (exit 4 with --strict alone)
  review <record-id>... --by <role> --reason "<text>"
                              stamp the record's links at their targets as they stand, in spec/reviews.json
  review --baseline --by <role> --reason "<text>"
                              stamp every link never reviewed (never a suspect one): adopting the stamps
  upstream-hash <repo>:<path> <a>-<b>
                              sha256 of lines a..b of .upstream/<repo>/<path>, for spec/upstream/ records
  fetch-upstream [name...]    clone each source of spec/sources.json at its pinned commit into .upstream/<name>/
  workspace <role> <unit> --out <dir> [--holes <id,...>]
                              write into <dir> (outside the project) exactly what the role may read for the unit
  collect <role> <unit> --from <dir> [--model <id>] [--brief <file>]
                              copy back from a workspace only what the role writes; record it in gen/<unit>/provenance.json`;

/** The usage text: the core's commands, then the targets'. */
const usage = (list: readonly Target[]): string => {
  const cases = [...new Set(list.flatMap((t) => (t.comparison !== undefined ? [t.comparison.casesFile] : [])))];
  const core = CORE_USAGE.replace('%CASES%', cases.length > 0 ? cases.join(', ') : "the target's comparison cases");
  return [core, ...list.flatMap((t) => Object.values(t.commands ?? {}).map((c) => c.usage))].join('\n');
};

/** The usage text of the project at `root` (its targets' commands; the core's alone when it names none). */
const usageAt = (root: string): string => usage(loadProjectTargets(root).list);

/** The command `name` a target adds, and its target; null when none does. */
function targetCommand(name: string, list: readonly Target[]): TargetCommand | null {
  for (const t of list) {
    const c = t.commands?.[name];
    if (c !== undefined) return c;
  }
  return null;
}

/** Options that take a value (`--name <value>` or `--name=<value>`). */
const VALUE_OPTIONS = ['--accept-errored', '--out', '--uncaptured', '--regenerated', '--from', '--model', '--brief', '--holes', '--by', '--reason'];

/** Flags a command accepts (besides the global --root / --json). */
const COMMAND_FLAGS: Record<string, string[]> = {
  status: ['--verbose'],
  check: ['--allow-unlocked-changes', '--no-tests'],
  lock: ['--selective', '--clarification', '--regenerated'],
  redfirst: ['--accept-errored', '--uncaptured'],
  holes: ['--owner', '--all'],
  workspace: ['--out', '--holes'],
  collect: ['--from', '--model', '--brief'],
  suspect: ['--strict'],
  review: ['--by', '--reason', '--baseline'],
};

/** The flags a command takes: the core's, or those of a target's command. */
const commandFlags = (cmd: string, list: readonly Target[]): readonly string[] => COMMAND_FLAGS[cmd] ?? targetCommand(cmd, list)?.flags ?? [];

export const plural = (n: number, one: string, many = `${one}s`): string => `${n} ${n === 1 ? one : many}`;

/**
 * Status warnings that come from locks, not from the spec graph: selective patches at or
 * above warnPatches, and a cumulative changed fraction at or above warnChanged.
 */
function unitWarnings(spec: Spec, statuses: UnitStatus[]): Issue[] {
  const t = spec.selective;
  const out: Issue[] = [];
  for (const s of statuses) {
    // An in-place unit is reviewed, not patched: the tiers and their thresholds are about generated code.
    if (spec.nodes.get(s.id)?.inPlace != null) continue;
    if (s.patches > 0 && s.patches >= t.warnPatches) {
      out.push({
        file: `gen/${s.id}/lock.json`,
        line: 0,
        message: `${s.id} has taken ${plural(s.patches, 'selective patch', 'selective patches')} since its last full lock (warn at ${t.warnPatches}, refused above ${t.maxPatches}); regenerate it fully`,
      });
    }
    const c = s.changes;
    if (c !== null && c.cumulative.length > 0 && c.fraction >= t.warnChanged) {
      out.push({
        file: `gen/${s.id}/lock.json`,
        line: 0,
        message: `${s.id}: ${changedFraction(c)} (warn at ${pct(t.warnChanged)}, refused above ${pct(t.maxChanged)}); regenerate it fully`,
      });
    }
  }
  return out;
}

/**
 * Status notes about targets: the unit's target when it is not the default one (with what its
 * target adds), and every target's notes on it (which models abstract a unit, say).
 */
function targetNotes(spec: Spec, id: string): string[] {
  const n = spec.nodes.get(id);
  if (!n) return [];
  const out: string[] = [];
  const own = targetNamed(spec, n.target);
  const mine = own?.statusNotes?.(n, spec);
  if (n.target !== spec.defaultTarget) out.push(`target ${n.target}${mine?.target !== undefined ? `; ${mine.target}` : ''}`);
  for (const t of spec.targetList) out.push(...((t === own ? mine : t.statusNotes?.(n, spec))?.notes ?? []));
  return out;
}

/** Findings of a failed check, one per failing requirement location, plus failing tests. */
function failureLines(u: UnitCheck): string[] {
  const out: string[] = [];
  for (const r of u.results) {
    if (r.status !== 'fail') continue;
    for (const f of r.findings) out.push(`  ${pad(r.id, 10)}${f.file}${f.line > 0 ? `:${f.line}` : ''}  ${f.message}`);
    if (r.findings.length === 0) out.push(`  ${pad(r.id, 10)}${r.how}`);
  }
  if (!u.tests.ok) {
    out.push(`  ${pad('tests', 10)}${u.tests.message}`);
    for (const l of runInfo.get(u.tests)?.failed ?? []) out.push(`            ${l}`);
  }
  return out;
}

export const firstLine = (s: string, n = 100): string => (s.length > n ? s.slice(0, n - 1).trimEnd() + '…' : s);

function countBy(items: string[], order: string[]): string {
  const parts = order.map((k) => [k, items.filter((x) => x === k).length] as const).filter(([, n]) => n > 0);
  return parts.map(([k, n]) => `${n} ${k}`).join(', ');
}

export function fmtIssue(kind: string, i: Issue): string {
  return `${kind}: ${i.file}${i.line > 0 ? `:${i.line}` : ''}: ${i.message}`;
}

function fmtUnitCheck(u: UnitCheck, out: string[]): void {
  out.push(`check ${u.placement === 'in-place' ? `${u.id} (in place)` : `gen/${u.id}/`}  ${u.ok ? 'OK' : 'FAILED'}`);
  for (const r of u.results) {
    const tag = r.status === 'fail' ? 'FAIL' : r.status === 'pass' ? 'pass' : 'manual';
    out.push(`  ${pad(tag, 7)}${pad(r.id, 10)}${pad(r.constraint, 15)}${r.how}`);
    for (const f of r.findings) out.push(`           ${f.file}${f.line > 0 ? `:${f.line}` : ''}  ${f.message}`);
  }
  const info = runInfo.get(u.tests);
  const tag = u.tests.message === NO_CHECKS ? 'none' : u.tests.ok ? 'pass' : 'FAIL';
  out.push(`  ${pad(tag, 7)}${pad('tests', 10)}${pad(u.tests.runner ?? info?.runner ?? '', 15)}${u.tests.message}`);
  for (const l of u.tests.report ?? []) out.push(`         ${l}`);
  if (!u.tests.ok && u.tests.output !== '' && u.tests.report === undefined) {
    for (const l of info?.failed ?? []) out.push(`           ${l}`);
    for (const l of u.tests.output.trimEnd().split('\n').slice(-40)) out.push(`           | ${l}`);
  }
  for (const w of u.warnings) out.push(`  warning: ${w.file}${w.line > 0 ? `:${w.line}` : ''}: ${w.message}`);
  for (const n of u.notes ?? []) out.push(`  note: ${n}`);
}

function fmtPlan(p: Plan, t: SelectiveThresholds, out: string[]): void {
  if (p.placement === 'in-place') {
    fmtInPlacePlan(p, out);
    return;
  }
  if (p.status !== 'stale-body' || p.changes === null) {
    const what: Record<StatusKind, string> = {
      missing: 'generate it fully, then lock it',
      'stale-body': '',
      'stale-dep': 'run recheck once its dependencies are fresh; regenerate it if its check fails',
      recheck: 'run recheck',
      drift: 'the node is unchanged and files differ from the lock: code is never fixed by hand; restore the locked files, or, if they were regenerated, lock --regenerated "<reason>"',
      changed: '',
      fresh: 'nothing to do',
    };
    out.push(`plan ${p.unit}: it is ${p.status}${p.reasons.length > 0 ? ` (${p.reasons.join('; ')})` : ''}, not stale-body: there is no requirement change to plan; ${what[p.status]}`);
    return;
  }
  const c = p.changes;
  out.push(`plan ${p.unit}: stale-body`);
  if (!c.available) out.push('  the lock predates per-requirement hashes (an old lock): the per-requirement comparison is unavailable');
  else {
    const list = (xs: string[]): string => (xs.length > 0 ? xs.join(', ') : '-');
    out.push(`  requirements changed: ${list(c.changed)}`);
    out.push(`  requirements added:   ${list(c.added)}`);
    out.push(`  requirements removed: ${list(c.removed)}`);
    out.push(`  sections changed:     ${list(c.sections)}`);
    out.push(`  ${changedFraction(c)}; warn at ${pct(t.warnChanged)}, refused above ${pct(t.maxChanged)}`);
    out.push(`  checks to regenerate (${p.checks.length}):`);
    for (const h of p.checks) out.push(`    ${h.file}:${h.line}  ${h.name}${h.kind !== 'test' ? `  (${h.kind})` : ''}`);
    if (c.added.length > 0) out.push(`    and new tests for ${c.added.join(', ')}`);
    out.push(`  code to re-check (${p.code.length}):`);
    for (const h of p.code) out.push(`    ${h.file}:${h.line}  ${h.kind === 'req-none' ? 'req-none' : 'req'}: ${h.ids.join(', ')}`);
    if (p.vectorsChanged) out.push('  vector data must be re-extracted (the ## Vectors section changed)');
  }
  for (const w of p.warnings) out.push(`  warning: ${w}`);
  if (p.verdict === 'full') {
    out.push('verdict: full regeneration required');
    for (const r of p.fullReasons) out.push(`  - ${r}`);
    return;
  }
  out.push('verdict: selective path available');
  if (c.ids.length === 0) {
    out.push(`next: no requirement changed; if no promised behaviour changed this is a clarification: lock --clarification ${p.unit}`);
  } else {
    out.push(`next: regenerate the checks for ${c.ids.join(', ')} (briefs/selective-checks.md), then: redfirst ${p.unit}`);
  }
}

/** `plan` of an in-place unit: what to review (the code and checks citing the changed requirements), then lock. */
function fmtInPlacePlan(p: Plan, out: string[]): void {
  const filesNote = p.changedFiles.length > 0 ? `code changed since review: ${p.changedFiles.join(', ')}` : '';
  if (p.status !== 'stale-body' || p.changes === null) {
    const what: Record<StatusKind, string> = {
      missing: `review the code and checks against the node, then lock it (lock ${p.unit})`,
      'stale-body': '',
      'stale-dep': `run recheck once its dependencies are fresh; if its check fails, review and edit the code, then lock ${p.unit}`,
      recheck: 'run recheck',
      drift: '',
      changed: `review the changed files against the node (edit them where they no longer hold), then lock ${p.unit}`,
      fresh: 'nothing to do',
    };
    out.push(`plan ${p.unit} (in place): it is ${p.status}${p.reasons.length > 0 ? ` (${p.reasons.join('; ')})` : ''}, not stale-body: there is no requirement change to plan; ${what[p.status]}`);
    if (p.status !== 'changed' && filesNote !== '') out.push(`  ${filesNote}`);
    return;
  }
  const c = p.changes;
  const list = (xs: string[]): string => (xs.length > 0 ? xs.join(', ') : '-');
  out.push(`plan ${p.unit} (in place): stale-body, needs review or regeneration`);
  out.push(`  requirements changed: ${list(c.changed)}`);
  out.push(`  requirements added:   ${list(c.added)}`);
  out.push(`  requirements removed: ${list(c.removed)}`);
  out.push(`  sections changed:     ${list(c.sections)}`);
  out.push(`  checks citing them (${p.checks.length}):`);
  for (const h of p.checks) out.push(`    ${h.file}:${h.line}  ${h.name}${h.kind !== 'test' ? `  (${h.kind})` : ''}`);
  if (c.added.length > 0) out.push(`    and none yet for ${c.added.join(', ')}: a check for each, where the unit has checks`);
  out.push(`  code citing them (${p.code.length}):`);
  for (const h of p.code) out.push(`    ${h.file}:${h.line}  ${h.kind === 'req-none' ? 'req-none' : 'req'}: ${h.ids.join(', ')}`);
  if (c.added.length > 0) out.push(`    and none yet for ${c.added.join(', ')}: the code that realises each gets a citation of it`);
  if (p.vectorsChanged) out.push('  the ## Vectors section changed: review the checks that use the vectors');
  if (filesNote !== '') out.push(`  ${filesNote}`);
  if (p.dependants.length > 0) out.push(`  the ## Contract section changed: after the lock, recheck the dependants: ${p.dependants.join(', ')}`);
  for (const w of p.warnings) out.push(`  warning: ${w}`);
  out.push('verdict: review the code citing these requirements, then lock');
  out.push(`next: review the code and checks above against the node as it now stands, and edit them where they no longer hold${c.removed.length > 0 ? ` (drop the citations of ${c.removed.join(', ')})` : ''}; then: lock ${p.unit}. To regenerate the unit instead, remove 'code' and 'checks' from its node and run a full generation into gen/${p.unit}/`);
}

/** What the commands in their own modules (mutate, compare) are given by the CLI. */
export interface CommandContext {
  root: string;
  json: boolean;
  cwd: string;
  /** The command's arguments and options, the command name and the global options removed. */
  args: string[];
  /** Live progress lines (the CLI writes them to stderr); the result carries the report. */
  progress: (line: string) => void;
}

/** Commands that run their child processes in parallel or download, so only `runAsync` runs them: mutate, compare and the targets' asynchronous commands. */
const isAsyncCommand = (cmd: string, list: readonly Target[]): boolean => cmd === 'mutate' || cmd === 'compare' || targetCommand(cmd, list)?.async === true;

/**
 * The CLI: `mutate` and `compare` (own modules, asynchronous), every other command through
 * `run`. `extra` reaches the command modules (tests use it for short timeouts).
 */
export async function runAsync(argv: string[], cwd: string = process.cwd(), opts: { progress?: (line: string) => void; extra?: Record<string, unknown> } = {}): Promise<RunResult> {
  let root = DEFAULT_ROOT;
  let json = false;
  let help = false;
  const rest: string[] = [];
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i] ?? '';
    if (a === '--root') {
      const v = argv[++i];
      if (v === undefined) return { code: 2, stdout: '', stderr: `--root needs a directory\n${usageAt(root)}\n` };
      root = path.resolve(cwd, v);
    } else if (a.startsWith('--root=')) root = path.resolve(cwd, a.slice(7));
    else if (a === '--json') json = true;
    else if (a === '-h' || a === '--help') help = true;
    else rest.push(a);
  }
  if (help) return { code: 0, stdout: usageAt(root) + '\n', stderr: '' };
  const at = rest.findIndex((a) => !a.startsWith('--'));
  const cmd = at < 0 ? undefined : rest[at];
  const project = loadProjectTargets(root).list;
  if (cmd === undefined || !isAsyncCommand(cmd, project)) return run(argv, cwd);
  if (!fs.existsSync(path.join(root, 'spec'))) return { code: 2, stdout: '', stderr: `no spec/ directory under ${root}\n` };
  if (project.length === 0) return refuseNoTargets(cmd, loadSpec(root));
  const ctx: CommandContext = { root, json, cwd, args: rest.filter((_, i) => i !== at), progress: opts.progress ?? (() => undefined) };
  const own = targetCommand(cmd, project);
  if (own !== null) return own.run(ctx, opts.extra ?? {}, () => loadSpec(root), new Map());
  // A command a unit's target lacks the capability for is refused before anything runs.
  const unit = ctx.args[0];
  if (unit !== undefined && !unit.startsWith('--')) {
    const spec = loadSpec(root);
    const node = spec.nodes.get(unit);
    if (node !== undefined && node.inPlace !== null) return inPlaceRefusal(cmd, node, 2);
    const t = node ? targetNamed(spec, node.target) : null;
    if (t !== null && (t.tree === undefined || (cmd === 'mutate' && t.mutation === undefined))) return { code: 2, stdout: '', stderr: `${cmd} ${unit}: ${cmd} is not yet supported for target ${t.name}\n` };
  }
  if (cmd === 'mutate') return (await import('./mutate.ts')).mutateCommand(ctx, opts.extra ?? {});
  return (await import('./compare.ts')).compareCommand(ctx, opts.extra ?? {});
}

/** Commands that read or run units: they need the project's targets. */
const NEEDS_TARGETS = ['check', 'lock', 'plan', 'redfirst', 'recheck', 'trace', 'impact', 'mutate', 'compare', 'workspace', 'collect'];

/** The refusal of a command that needs targets, in a project whose config names none: the graph errors, then why. */
function refuseNoTargets(cmd: string, spec: Spec): RunResult {
  return { code: 1, stdout: '', stderr: [...spec.errors.map((e) => fmtIssue('error', e)), `${cmd}: ${NO_TARGETS}`].join('\n') + '\n' };
}

/**
 * `lock <id>` of an in-place unit (graph valid and no blocking hole: the caller's gates): its
 * check must pass (the citations, the constraints scoped to it, its checks when it has any);
 * then spec/locks/<id>.json records its node, dependency and constraint hashes and the hashes of
 * its code and check files, and `reviewed`: the requirement IDs changed since the previous lock
 * (every ID at the first lock) and the files changed since it, which this review cleared.
 */
function lockInPlace(spec: Spec, node: BehaviourNode, out: string[], err: string[], done: (code: number) => RunResult): RunResult {
  const { root } = spec;
  const { id } = node;
  const prev = readLock(root, id);
  const lockRel = inPlaceLockRel(id);
  const placed = placedFiles(spec, id);
  const changes = prev !== null && prev !== 'invalid' ? nodeChanges(node, prev) : null;
  const fileChanges = prev !== null && prev !== 'invalid' ? lockDrift(root, id, prev, placed).map((d) => `${d.file} (${d.change})`) : [];
  const [res] = checkUnits(spec, [id]);
  if (!res || !res.ok) {
    if (res) fmtUnitCheck(res, out);
    err.push(`refusing to lock ${id}: check failed`);
    return done(1);
  }
  const files: Record<string, string> = {};
  for (const [rel, abs] of [...placed].sort((a, b) => cmp(a[0], b[0]))) files[rel] = sha256(fs.readFileSync(abs));
  const all = node.requirements.map((r) => r.id).sort(cmp);
  const reviewed = { requirements: changes === null || !changes.available ? all : changes.ids, files: fileChanges };
  const lock = { id, inPlace: true, nodeHash: node.hash, requirements: node.requirementHashes, sections: node.sectionHashes, deps: lockDeps(spec, node), constraints: currentConstraintHashes(spec, id), files, reviewed };
  // What this lock records as reviewed: what changed since the previous one, as plan lists it.
  if (changes === null || !changes.available) out.push(`reviewed: ${prev === 'invalid' ? `${lockRel} was unreadable, so ` : 'first lock: '}every requirement (${all.length}): ${all.join(', ')}`);
  else {
    const parts = [changes.changed.length > 0 ? `changed ${changes.changed.join(', ')}` : '', changes.added.length > 0 ? `added ${changes.added.join(', ')}` : '', changes.removed.length > 0 ? `removed ${changes.removed.join(', ')}` : ''].filter((x) => x !== '');
    out.push(`reviewed: requirements ${parts.length > 0 ? parts.join('; ') : 'none changed since the previous lock'}${changes.sections.length > 0 ? `; sections changed: ${changes.sections.join(', ')}` : ''}`);
    if (fileChanges.length > 0) out.push(`reviewed: code changed since the previous lock: ${fileChanges.join(', ')}`);
  }
  fs.mkdirSync(path.dirname(path.join(root, lockRel)), { recursive: true });
  fs.writeFileSync(path.join(root, lockRel), JSON.stringify(lock, null, 2) + '\n');
  const ran = res.tests.message === NO_CHECKS ? 'no checks' : `${res.tests.pass} tests passed`;
  out.push(`locked ${id} in place: ${lockRel} (${plural(Object.keys(files).length, 'file')}, ${ran})`);
  // Records linked to the unit whose targets changed since they were reviewed: warned, never refused.
  for (const w of lockReviewWarnings(spec, id, node.requirements.map((r) => r.id))) err.push(`warning: ${w}`);
  out.push(...dependantsToRecheck(spec, id));
  const dep = dependantChecks(spec, id);
  out.push(...dep.lines);
  if (dep.failed.length > 0) {
    err.push(`lock written, but the checks of ${plural(dep.failed.length, 'dependant')} of ${id} fail against it: ${dep.failed.join(', ')}. A dependant's code or node assumes behaviour ${id} no longer has, or ${id}'s code is wrong: run check ${dep.failed.join(' ')}, then regenerate or review what fails, or revise the node it rests on`);
    return done(1);
  }
  return done(0);
}

export function run(argv: string[], cwd: string = process.cwd()): RunResult {
  const setup = setupCommand(argv, cwd); // init, doctor (tools/init.ts)
  if (setup !== null) return setup;
  const out: string[] = [];
  const err: string[] = [];
  let root = DEFAULT_ROOT;
  let json = false;
  let help = false;
  const pos: string[] = [];
  const flags = new Set<string>();
  const options = new Map<string, string>();
  /** Every value of an option given more than once (`--uncaptured`). */
  const multi = new Map<string, string[]>();
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i] ?? '';
    if (a === '--root') {
      const v = argv[++i];
      if (v === undefined) return { code: 2, stdout: '', stderr: `--root needs a directory\n${usageAt(root)}\n` };
      root = path.resolve(cwd, v);
    } else if (a.startsWith('--root=')) root = path.resolve(cwd, a.slice(7));
    else if (a === '--json') json = true;
    else if (a === '-h' || a === '--help') help = true;
    else if (VALUE_OPTIONS.includes(a.split('=')[0] ?? '')) {
      // An option with a value: `--name <value>` or `--name=<value>`.
      const [name = '', ...eq] = a.split('=');
      const v = eq.length > 0 ? eq.join('=') : argv[++i];
      if (v === undefined) return { code: 2, stdout: '', stderr: `${name} needs a value\n${usageAt(root)}\n` };
      flags.add(name);
      options.set(name, v);
      multi.set(name, [...(multi.get(name) ?? []), v]);
    } else if (a.startsWith('--')) flags.add(a);
    else pos.push(a);
  }
  if (help) return { code: 0, stdout: usageAt(root) + '\n', stderr: '' };
  const [cmd, ...args] = pos;
  const project = loadProjectTargets(root).list;
  if (cmd !== undefined && isAsyncCommand(cmd, project)) return { code: 2, stdout: '', stderr: `'${cmd}' runs its processes in parallel: call runAsync (the CLI does)\n` };
  const badFlags = [...flags].filter((f) => !commandFlags(cmd ?? '', project).includes(f));
  if (badFlags.length > 0) return { code: 2, stdout: '', stderr: `unknown option ${badFlags.join(', ')} for '${cmd ?? ''}'\n${usage(project)}\n` };
  const done = (code: number): RunResult => ({ code, stdout: out.length ? out.join('\n') + '\n' : '', stderr: err.length ? err.join('\n') + '\n' : '' });
  if (cmd === undefined) return { code: 2, stdout: '', stderr: usage(project) + '\n' };
  if (!fs.existsSync(path.join(root, 'spec'))) return { code: 2, stdout: '', stderr: `no spec/ directory under ${root}\n` };
  const spec = loadSpec(root);
  if (spec.targetList.length === 0 && NEEDS_TARGETS.includes(cmd)) return refuseNoTargets(cmd, spec);

  if (cmd === 'workspace' || cmd === 'collect') {
    const node = spec.nodes.get(args[1] ?? '');
    if (node !== undefined && node.inPlace !== null) return inPlaceRefusal(cmd, node, 1);
    return workspaceCommand(cmd, spec, args, options, { json, cwd });
  }
  if (cmd === 'suspect' || cmd === 'review') return reviewCommand(cmd, spec, args, flags, options, json); // tools/reviews.ts

  if (cmd === 'status') {
    if (args.length > 0) return { code: 2, stdout: '', stderr: usage(project) + '\n' };
    const ids = [...spec.nodes.keys()].sort(cmp);
    const statuses = ids.flatMap((id) => {
      const n = spec.nodes.get(id);
      return n ? [unitStatus(spec, n)] : [];
    });
    // Records behind their targets, and nodes past the size limits: warnings only (tools/reviews.ts, tools/limits.ts).
    const reviews = reviewStatus(spec);
    const errors = 'error' in reviews ? [...spec.errors, reviews.error] : spec.errors;
    const warnings = [...spec.warnings, ...unitWarnings(spec, statuses), ...('error' in reviews ? [] : reviews.warnings), ...sizeWarnings(spec)];
    if (json) {
      out.push(JSON.stringify({
        nodes: statuses.map((s) => {
          const n = spec.nodes.get(s.id);
          // Each target may add fields of its own, after `target`.
          const fields = n === undefined ? {} : Object.assign({}, ...spec.targetList.map((t) => t.statusFields?.(n, spec) ?? {}));
          const placement = n?.inPlace != null ? { placement: 'in-place', code: n.code, checks: n.checks } : { placement: 'generated' };
          return { ...s, world: n?.world ?? 'closed', target: n?.target ?? spec.defaultTarget, ...fields, ...placement, depends: n?.depends ?? [], nodeHash: n?.hash ?? '', contractHash: n?.contractHash ?? '', requirements: n?.requirements.length ?? 0, requirementIds: n?.requirements.map((r) => r.id) ?? [], blindSplit: fs.existsSync(unitDirOf(root, s.id)) ? blindSplit(root, s.id) : null };
        }),
        constraints: [...spec.constraints.values()].map((c) => ({ id: c.id, scope: c.scope, targets: c.targets, hash: c.hash, requirements: c.requirements.map((r) => r.id) })),
        order: spec.order,
        units: spec.units,
        decisions: [...spec.decisions.values()],
        upstream: [...spec.upstream.values()],
        holes: [...spec.holes.values()],
        sources: spec.sources === null ? null : [...spec.sources.values()],
        selective: spec.selective,
        limits: spec.limits,
        reviews: 'error' in reviews ? null : reviews.json,
        uncovered: Object.fromEntries(spec.uncovered),
        errors,
        warnings,
        notes: spec.notes,
      }, null, 2));
      return done(errors.length > 0 ? 1 : 0);
    }
    const cons = [...spec.constraints.values()];
    out.push(`constraints: ${cons.length} (${cons.map((c) => `${c.id}: ${c.requirements.map((r) => r.id).join(' ')}`).join('; ')})`);
    if (statuses.length === 0) {
      out.push('behaviour nodes: 0 — spec/nodes/ has no nodes, so there are no units to build.');
    } else {
      out.push(`behaviour nodes: ${statuses.length}`);
      out.push('');
      const w = Math.max(4, ...statuses.map((s) => s.id.length)) + 2;
      out.push(`  ${pad('UNIT', w)}${pad('STATUS', 12)}DETAIL`);
      for (const s of statuses) {
        const reasons = s.status === 'stale-body' && s.changes !== null ? s.reasons.map((r) => (r === 'node changed since lock' && s.changes ? describeChanges(s.changes) : r)) : s.reasons;
        const detail = [...reasons, ...(s.patches > 0 ? [`${plural(s.patches, 'selective patch', 'selective patches')} since full lock`] : [])];
        out.push(`  ${pad(s.id, w)}${pad(s.status, 12)}${detail.join('; ')}`);
        const n = spec.nodes.get(s.id);
        const placed = n !== undefined && n.inPlace !== null ? [describePlacement(n)] : [];
        for (const note of [...placed, ...targetNotes(spec, s.id), ...s.notes]) out.push(`  ${pad('', w)}${pad('', 12)}note: ${note}`);
      }
      // `changed` is an in-place unit's status: counted in a project that has one.
      const kinds = inPlaceIds(spec).length > 0 ? STATUS_KINDS : STATUS_KINDS.filter((k) => k !== 'changed');
      const counts = kinds.map((k) => `${statuses.filter((s) => s.status === k).length} ${k}`);
      out.push('');
      out.push(`summary: ${counts.join(', ')}`);
    }
    // Authored records and holes: one compact block.
    const decs = [...spec.decisions.values()];
    const ups = [...spec.upstream.values()];
    const openHoles = [...spec.holes.values()].filter((h) => h.status === 'open');
    const changed = ups.filter((u) => u.check === 'upstream-changed').length;
    const unchecked = ups.filter((u) => u.check === 'unchecked').length;
    out.push(`decisions: ${decs.length}${decs.length > 0 ? ` (${countBy(decs.map((d) => d.status), DECISION_STATUSES)})` : ''}`);
    out.push(`upstream records: ${ups.length}${ups.length > 0 ? ` (${changed} changed${unchecked > 0 ? `, ${unchecked} not checked` : ''})` : ''}`);
    out.push(`holes: ${openHoles.length} open${openHoles.length > 0 ? ` (${countBy(openHoles.map((h) => h.class), HOLE_CLASSES)}), ${openHoles.filter((h) => h.blocks).length} blocking` : ''}; ${spec.holes.size - openHoles.length} resolved`);
    if (!('error' in reviews)) out.push(reviews.line);
    for (const n of spec.notes) out.push(`note: ${n}`);
    out.push(`build order: ${spec.order.length > 0 ? spec.order.join(' -> ') : '(none)'}`);
    const stale = new Set(statuses.filter((s) => (s.status === 'missing' || s.status === 'stale-body') && !isInPlace(spec, s.id)).map((s) => s.id));
    const todo = spec.order.filter((id) => stale.has(id));
    if (todo.length > 0) out.push(`to (re)generate, in order: ${todo.join(', ')}`);
    const review = new Set(statuses.filter((s) => (s.status === 'missing' || s.status === 'stale-body' || s.status === 'changed') && isInPlace(spec, s.id)).map((s) => s.id));
    const reviewTodo = spec.order.filter((id) => review.has(id));
    if (reviewTodo.length > 0) out.push(`to review, then lock (in-place units; plan <id> lists what changed): ${reviewTodo.join(', ')}`);
    const recheck = statuses.filter((s) => s.status === 'recheck').map((s) => s.id);
    if (recheck.length > 0) out.push(`to recheck (a constraint changed, or a dependency changed behind an unchanged contract; run recheck, regenerate what fails): ${recheck.join(', ')}`);
    const staleDep = new Set(statuses.filter((s) => s.status === 'stale-dep').map((s) => s.id));
    const depTodo = spec.order.filter((id) => staleDep.has(id));
    if (depTodo.length > 0) out.push(`to recheck once their dependencies are fresh (a dependency's contract changed; run recheck, regenerate what fails): ${depTodo.join(', ')}`);
    for (const w of warnings) {
      out.push(fmtIssue('warning', w));
      const node = [...spec.nodes.values()].find((n) => n.file === w.file && w.line === 0);
      const ids = node ? (spec.uncovered.get(node.id) ?? []) : [];
      if (flags.has('--verbose') && ids.length > 0 && w.message.includes('have no decision or upstream record')) out.push(`  ${ids.join(' ')}`);
    }
    for (const e of errors) out.push(fmtIssue('error', e));
    if (errors.length > 0) out.push(`graph invalid: ${errors.length} error(s)`);
    return done(errors.length > 0 ? 1 : 0);
  }

  if (cmd === 'check') {
    const ids = args.length > 0 ? args : placedUnits(spec).filter((u) => spec.nodes.has(u));
    const bad = ids.filter((id) => !spec.nodes.has(id) || (!isInPlace(spec, id) && !fs.existsSync(unitDirOf(root, id))));
    const okIds = ids.filter((id) => !bad.includes(id));
    // --no-tests: the constraint checks alone, nothing in check/ run (what a blind implementer runs).
    const results = checkUnits(spec, okIds, !flags.has('--no-tests'), { handEdits: !flags.has('--allow-unlocked-changes') });
    const ok = spec.errors.length === 0 && bad.length === 0 && results.every((u) => u.ok);
    if (json) {
      out.push(JSON.stringify({ ok, graphErrors: spec.errors, unknown: bad, units: results }, null, 2));
      return done(ok ? 0 : 1);
    }
    for (const e of spec.errors) out.push(fmtIssue('error', e));
    for (const id of bad) out.push(`error: ${spec.nodes.has(id) ? `gen/${id}/ does not exist` : `no behaviour node '${id}'`}`);
    if (ids.length === 0) {
      const missing = [...spec.nodes.keys()].filter((id) => !spec.units.includes(id) && !isInPlace(spec, id));
      out.push(`no units in gen/ to check${missing.length > 0 ? ` (not generated yet: ${missing.join(', ')})` : ''}.`);
    }
    for (const u of results) fmtUnitCheck(u, out);
    const failed = results.filter((u) => !u.ok).map((u) => u.id);
    out.push(`check: ${results.length} unit(s), ${failed.length} failed${failed.length ? ` (${failed.join(', ')})` : ''}${spec.errors.length ? `, ${spec.errors.length} graph error(s)` : ''}`);
    return done(ok ? 0 : 1);
  }

  if (cmd === 'lock') {
    const [id, ...rest] = args;
    const selective = flags.has('--selective');
    const clarification = flags.has('--clarification');
    const regenReason = options.get('--regenerated');
    if (id === undefined || rest.length > 0 || (selective && clarification) || (regenReason !== undefined && (selective || clarification || regenReason.trim() === ''))) {
      return { code: 2, stdout: '', stderr: 'usage: specgraph lock [--selective | --clarification | --regenerated "<reason>"] <id>\n' };
    }
    const form = selective ? ' --selective' : clarification ? ' --clarification' : '';
    const node = spec.nodes.get(id);
    if (!node) return { code: 1, stdout: '', stderr: `refusing to lock: no behaviour node '${id}'\n` };
    if (node.inPlace !== null && (selective || clarification || regenReason !== undefined)) {
      const flag = selective ? '--selective' : clarification ? '--clarification' : '--regenerated';
      return { code: 1, stdout: '', stderr: `refusing to lock ${id} ${flag}: ${id} is an in-place unit. --selective, --clarification and --regenerated are lock forms of generated code in gen/${id}/ (a patch, a clarification, a regeneration under the unchanged node); an in-place unit is reviewed (plan ${id}), then locked with: lock ${id}\n` };
    }
    if (node.inPlace === null && !fs.existsSync(unitDirOf(root, id))) return { code: 1, stdout: '', stderr: `refusing to lock: gen/${id}/ does not exist\n` };
    if (spec.errors.length > 0) {
      for (const e of spec.errors) err.push(fmtIssue('error', e));
      err.push(`refusing to lock ${id}: the spec graph is invalid`);
      return done(1);
    }
    const blocking = blockingHoles(spec, id);
    if (blocking.length > 0) {
      for (const h of blocking) err.push(`  ${h.id}  ${h.class}  ${h.title}  (${h.file})`);
      err.push(`refusing to lock ${id}: blocking hole(s) open: ${blocking.map((h) => h.id).join(', ')}`);
      return done(1);
    }
    if (node.inPlace !== null) return lockInPlace(spec, node, out, err, done);
    const refuse = (why: string): RunResult => ({ code: 1, stdout: '', stderr: `refusing to lock ${id}${form}: ${why}\n` });
    const fmtDrift = (d: ReturnType<typeof lockDrift>): string => d.map((x) => `${x.file} (${x.change})`).join(', ');
    let generation: Lock['generation'] = { patches: 0, changed: [] };
    /** The reason recorded in the lock: a full lock replacing files under the unchanged node. */
    let regenerated: string | null = null;
    /** A full lock under the unchanged node with no implementation file changed keeps the previous generation: what changed instead. */
    let keptGeneration: 'checks' | 'nothing' | null = null;
    /** Notes printed before the lock is written. */
    const preNotes: string[] = [];
    /** Implementation files changed that cite none of the changed IDs (a selective lock warns about them). */
    let unrelated: string[] = [];
    let changes: NodeChanges | null = null;
    /** What a selective lock prints about the mutation of the changed lines, before the lock is written. */
    let mutationLines: string[] = [];
    /** Warnings of the mutation gate (a non-empty diff with no mutant on it). */
    let mutationWarnings: string[] = [];
    /** What a selective lock prints about errored red-first tests accepted with --accept-errored, and changed IDs passed uncaptured with a reason. */
    const acceptedLines: string[] = [];
    if (!selective && !clarification) {
      // A full lock with the node unchanged: files that differ from the previous lock are either
      // a hand edit (refused) or code regenerated under the unchanged node, which is declared.
      const prev = readLock(root, id);
      if (prev !== null && prev !== 'invalid' && prev.nodeHash === node.hash) {
        const drift = lockDrift(root, id, prev);
        if (drift.length > 0) {
          if (regenReason === undefined) {
            return refuse(`the node is unchanged since the lock and files differ from it: ${fmtDrift(drift)}. Code is never fixed by hand; restore the locked files. If they were regenerated under the unchanged node (a code fault fixed by a new generation, tests added by an adversarial round), say so, and the reason is recorded in the lock: lock --regenerated "<reason>" ${id}`);
          }
          regenerated = regenReason.trim();
          preNotes.push(`regenerated under the unchanged node: ${regenerated}`, `  files replaced since the previous lock: ${fmtDrift(drift)}`);
        }
        // No implementation file differs: the code is the code the previous lock counted the
        // selective patches of (only checks were added or changed, or nothing was), so the count stands.
        if (implDrift(root, id, prev).length === 0) {
          generation = prev.generation;
          keptGeneration = drift.length > 0 ? 'checks' : 'nothing';
        }
      }
      if (regenReason !== undefined && regenerated === null) preNotes.push('note: --regenerated not recorded: no previous lock, the node changed since it, or no file differs from it');
    }
    if (selective || clarification) {
      const prev = readLock(root, id);
      if (prev === null) return refuse(`gen/${id}/ has no lock.json; the first lock of a unit is a full lock (lock ${id})`);
      if (prev === 'invalid') return refuse(`gen/${id}/lock.json is unreadable, so the ${selective ? 'patch count' : 'generation'} is unknown`);
      const st = unitStatus(spec, node);
      const bodyChanged = prev.nodeHash !== node.hash;
      changes = nodeChanges(node, prev);
      /** Check files that may be added after the red-first run (the unit's target's killing tests). */
      const added = ownTarget(spec, id).addedChecks ?? { allows: () => false, files: '', added: 'check files added' };
      const t = spec.selective;
      /** The red-first record for the node as it stands, or the refusal. */
      const currentRedFirst = (gap: string): RedFirst | RunResult => {
        const rf = readRedFirst(root, id);
        if (rf === null) return refuse(`no gen/${id}/redfirst.json: ${gap} (redfirst ${id})`);
        if (rf === 'invalid') return refuse(`gen/${id}/redfirst.json is unreadable; run redfirst ${id} again`);
        if (rf.nodeHash !== node.hash) return refuse(`gen/${id}/redfirst.json was recorded for another version of the node (it changed since); run redfirst ${id} again`);
        if (rf.checkFiles === null) return refuse(`gen/${id}/redfirst.json does not record the check files it ran; run redfirst ${id} again`);
        return rf;
      };
      if (clarification) {
        if (!bodyChanged) return refuse(`it is ${st.status}, not stale-body: a clarification lock follows an edit of the node`);
        if (!changes.available) return refuse(`the lock predates per-requirement hashes, so what changed is unknown; regenerate the unit fully and lock it with: lock ${id}`);
        if (changes.sections.includes('contract')) return refuse(`the ## Contract section changed since the lock, which is never a clarification; regenerate the unit fully (lock ${id})`);
        const drift = implDrift(root, id, prev);
        if (drift.length > 0) return refuse(`implementation files differ from lock.json, so this is not a clarification: ${fmtDrift(drift)}; a code change takes redfirst and lock --selective, or a full lock`);
        // The evidence that behaviour did not change: the checks as they stand, run on the
        // unchanged code, capture no changed requirement.
        const rf = currentRedFirst('a clarification lock needs a red-first run of the checks as they stand that captures no changed requirement');
        if (!('changed' in rf)) return rf;
        if (rf.checkHash !== filesHash(root, id, 'check')) {
          const since = checkFilesSince(root, id, rf.checkFiles ?? {}, added.allows);
          return refuse(`the check files changed since the red-first run (${since.length > 0 ? since.join(', ') : added.added}); run redfirst ${id} again`);
        }
        const v = redFirstVerdict(rf);
        if (v !== 'not captured') {
          return refuse(`the red-first run was '${v}', not 'not captured' (gen/${id}/redfirst.json)${v === 'captured' || v === 'partly captured' ? `: a failing test captures ${rf.captured.join(', ')}, so behaviour changed; treat the edit as a behaviour change (regenerate the code citing it, then lock --selective ${id})` : ''}`);
        }
        generation = prev.generation;
      } else {
        generation = { patches: prev.generation.patches + 1, changed: prev.generation.changed };
        const max = t.maxPatches;
        if (generation.patches > max) return refuse(`it would be selective patch ${generation.patches} since the last full lock (maxPatches ${max}); regenerate the unit fully and lock it with: lock ${id}`);
        if (bodyChanged) {
          if (!changes.available) return refuse(`the lock predates per-requirement hashes, so what changed is unknown; regenerate the unit fully and lock it with: lock ${id}`);
          if (changes.sections.includes('contract')) {
            const deps = dependantsOf(spec, id);
            return refuse(`the ## Contract section changed since the lock; regenerate the unit fully (lock ${id})${deps.length > 0 ? `, then recheck its dependants: ${deps.join(', ')}` : ''}`);
          }
          if (changes.fraction > t.maxChanged) return refuse(`${changedFraction(changes)}, above maxChanged (${pct(t.maxChanged)}); regenerate the unit fully and lock it with: lock ${id}`);
          const rf = currentRedFirst('run the regenerated checks against the old code first');
          if (!('changed' in rf)) return rf;
          const v = redFirstVerdict(rf);
          if (v !== 'captured') return refuse(`the red-first run was '${v}', not 'captured' (gen/${id}/redfirst.json)`);
          // The checks that pass now must be the checks that failed on the old code, plus any
          // tests that close mutation gaps found since (the target's addedChecks).
          const since = checkFilesSince(root, id, rf.checkFiles ?? {}, added.allows);
          if (since.length > 0) return refuse(`the check files differ from the ones the red-first run ran: ${since.join(', ')}; after it ${added.files !== '' ? `only ${added.files} may be added` : 'no check file may be added'}. Put the checks back, or run redfirst ${id} again on the old code`);
          if (rf.acceptedErrored !== null) {
            acceptedLines.push(
              `red-first errored tests accepted as failing: ${rf.acceptedErrored}`,
              ...rf.errored.map((e) => `  ERROR  ${e.name}${e.file !== '' ? `  (${e.file})` : ''}: ${e.error}`),
            );
          }
          for (const [x, why] of Object.entries(rf.uncapturedReasons)) acceptedLines.push(`changed but captured by no failing test, with a reason: ${x}: ${why}`);
          generation = { patches: generation.patches, changed: [...new Set([...prev.generation.changed, ...changes.ids])].sort(cmp) };
          const ids = new Set(changes.ids);
          const cites = new Map<string, boolean>();
          for (const fa of analyzeUnit(spec, id, false)) {
            if (fa.inCheck) continue;
            cites.set(relTo(unitDirOf(root, id), fa.abs), fa.citations.some((c) => (c.kind === 'req' || c.kind === 'req-none') && c.ids.some((x) => ids.has(x))));
          }
          unrelated = implDrift(root, id, prev)
            .filter((d) => cites.get(d.file) !== true)
            .map((d) => `${d.file} (${d.change})`);
        } else if (st.status === 'stale-dep') {
          return refuse(`the node is unchanged and a dependency's contract changed: recheck ${id}; if its check fails, regenerate it fully`);
        } else {
          // The node is unchanged: the evidence is a failing recheck of the locked files.
          const rc = readRecheck(root, id);
          if (rc === null) {
            return refuse(st.status === 'recheck'
              ? `no failing recheck is recorded (gen/${id}/recheck.json): run recheck ${id} first; a recheck that passes leaves nothing to patch`
              : `nothing it was locked against changed (it is ${st.status}): a selective lock follows a captured red-first run (redfirst ${id}) after a node edit, or a failing recheck (recheck ${id}) after a constraint change or a dependency's change behind an unchanged contract`);
          }
          if (rc === 'invalid') return refuse(`gen/${id}/recheck.json is unreadable; run recheck ${id} again`);
          if (rc.nodeHash !== node.hash) return refuse(`gen/${id}/recheck.json was recorded for another version of the node; run recheck ${id} again`);
          if (rc.checkHash !== filesHash(root, id, 'check')) return refuse(`the check files changed since the failing recheck (gen/${id}/recheck.json): a patch must pass the checks that failed; put them back, or regenerate the unit fully`);
        }
        // A patch is a change of the code: with no implementation file changed there is nothing to patch.
        if (implDrift(root, id, prev).length === 0) {
          return refuse(`no implementation file differs from lock.json: a selective lock concludes a change of the code${bodyChanged ? `; an edit whose checks capture nothing is a clarification (redfirst ${id}, then lock --clarification ${id})` : ''}`);
        }
        // Mutation of the changed lines: red-first showed the new checks reject the old code; this
        // shows they reject near-misses of the new code. Refused, unlike the warnings below.
        const target = ownTarget(spec, id);
        if (target.tree !== undefined && target.mutation !== undefined) {
          const gate = changedMutationGate(spec, id, prev);
          if ('refusal' in gate) return refuse(gate.refusal);
          mutationLines = gate.lines;
          mutationWarnings = gate.warnings;
        } else mutationLines = [`mutation of the changed lines: mutate is not yet supported for target ${target.name}; this selective lock rests on the red-first evidence and the full check`];
      }
    }
    const [res] = checkUnits(spec, [id]);
    if (!res || !res.ok) {
      if (res) fmtUnitCheck(res, out);
      err.push(`refusing to lock ${id}${form}: check failed`);
      return done(1);
    }
    const deps = lockDeps(spec, node);
    const constraints = currentConstraintHashes(spec, id);
    const files: Record<string, string> = {};
    for (const [rel, abs] of [...unitFiles(root, id)].sort((a, b) => cmp(a[0], b[0]))) files[rel] = sha256(fs.readFileSync(abs));
    // `regenerated` is written only when given: a lock without it reads as null.
    const lock = { id, nodeHash: node.hash, requirements: node.requirementHashes, sections: node.sectionHashes, deps, constraints, files, generation, ...(regenerated !== null ? { regenerated } : {}) };
    out.push(...preNotes, ...acceptedLines, ...mutationLines);
    for (const w of mutationWarnings) err.push(`warning: ${w}`);
    fs.writeFileSync(path.join(unitDirOf(root, id), 'lock.json'), JSON.stringify(lock, null, 2) + '\n');
    // The red-first and recheck evidence belongs to the change this lock concludes; the lock of the
    // in-place code a generated unit replaces goes with its first lock.
    const hadRecords = [redFirstPath(root, id), recheckPath(root, id), path.join(root, inPlaceLockRel(id))].filter((p) => fs.existsSync(p));
    for (const p of hadRecords) fs.rmSync(p, { force: true });
    const unchanged = `generation unchanged: ${plural(generation.patches, 'selective patch', 'selective patches')} since the last full lock`;
    const kept = keptGeneration !== null && (generation.patches > 0 || generation.changed.length > 0);
    const kind = selective
      ? `selective patch ${generation.patches} since the last full lock`
      : clarification ? `clarification; ${unchanged}`
      : kept ? `full lock, ${keptGeneration === 'checks' ? 'checks changed' : 'no file changed'} under the unchanged node; ${unchanged}`
      : regenerated !== null ? 'full lock, regenerated under the unchanged node' : 'full lock';
    out.push(`locked gen/${id}/ (${Object.keys(files).length} files, ${res.tests.pass} tests passed; ${kind})`);
    if (selective && changes !== null && changes.ids.length > 0) out.push(`  requirements changed since the last full lock: ${generation.changed.join(', ')} (${generation.changed.length} of ${changes.total})`);
    for (const p of hadRecords) out.push(`  removed ${relTo(root, p)}${p === path.join(root, inPlaceLockRel(id)) ? ` (the lock of ${id}'s in-place code, which gen/${id}/ replaces)` : ''}`);
    if (unrelated.length > 0) out.push(`warning: implementation files changed that cite none of the changed requirements (${changes?.ids.join(', ') ?? ''}): ${unrelated.join(', ')}`);
    if (selective && generation.patches >= spec.selective.warnPatches) {
      out.push(`warning: ${id} has taken ${plural(generation.patches, 'selective patch', 'selective patches')} since its last full lock (warn at ${spec.selective.warnPatches}, refused above ${spec.selective.maxPatches}); regenerate it fully`);
    }
    if (selective && changes !== null && changes.ids.length > 0 && changes.fraction >= spec.selective.warnChanged) {
      out.push(`warning: ${id}: ${changedFraction(changes)} (warn at ${pct(spec.selective.warnChanged)}, refused above ${pct(spec.selective.maxChanged)}); regenerate it fully`);
    }
    // Who wrote the files, from which view (gen/<id>/provenance.json): reported, never refused.
    const split = blindSplitReport(root, id);
    if (split.line !== null) out.push(split.line);
    for (const w of split.warnings) err.push(`warning: ${w}`);
    // Evidence of the mutation run and of the comparison with the previous generation: warned, never refused.
    if (ownTarget(spec, id).mutation !== undefined) for (const w of evidenceWarnings(spec, id, !selective && !clarification)) err.push(`warning: ${w}`);
    // Records linked to the unit whose targets changed since they were reviewed: warned, never refused.
    for (const w of lockReviewWarnings(spec, id, node.requirements.map((r) => r.id))) err.push(`warning: ${w}`);
    out.push(...dependantsToRecheck(spec, id));
    // The dependants' checks run against the code just locked: a dependency's code can change
    // under an unchanged node and contract (a regeneration), which no hash a dependant records shows.
    const dep = dependantChecks(spec, id);
    out.push(...dep.lines);
    if (dep.failed.length > 0) {
      err.push(`lock written, but the checks of ${plural(dep.failed.length, 'dependant')} of ${id} fail against it: ${dep.failed.join(', ')}. A dependant's code or node assumes behaviour ${id} no longer has, or ${id}'s new code is wrong: run check ${dep.failed.join(' ')}, then regenerate what fails, or revise the node it rests on`);
      return done(1);
    }
    return done(0);
  }

  if (cmd === 'recheck') {
    const statusOf = (id: string): UnitStatus | null => {
      const n = spec.nodes.get(id);
      return n ? unitStatus(spec, n) : null;
    };
    /** Dependencies of a unit that are not fresh now (locks change as units are rechecked). */
    const unfreshDeps = (id: string): { id: string; status: StatusKind }[] =>
      (spec.nodes.get(id)?.depends ?? []).flatMap((d) => {
        const s = statusOf(d);
        return s && s.status !== 'fresh' ? [{ id: d, status: s.status }] : [];
      });
    const inOrder = (xs: string[]): string[] => [...spec.order.filter((x) => xs.includes(x)), ...xs.filter((x) => !spec.order.includes(x))];
    const named = args.length > 0;
    // With no arguments, units are picked in build order as the walk reaches them, so a
    // dependency rechecked earlier in the same run counts as fresh for its dependants.
    const ids = named ? inOrder([...new Set(args)]) : spec.order;
    type RecheckResult = {
      id: string;
      ok: boolean;
      refused: string;
      changes: UnitStatus['constraintChanges'];
      /** Dependencies whose contract changed. */
      depChanges: string[];
      /** Dependencies that changed without changing their contract. */
      depNodeChanges: string[];
      failures: string[];
      check: UnitCheck | null;
      /** A failing recheck wrote gen/<id>/recheck.json. */
      recorded: boolean;
    };
    const results: RecheckResult[] = [];
    /** Units the default run passed over: a dependency of theirs is not fresh. */
    const skipped: { id: string; deps: { id: string; status: StatusKind }[] }[] = [];
    const graphInvalid = spec.errors.length > 0;
    for (const id of ids) {
      const st = statusOf(id);
      /** A recheck caused by a dependency (its contract, or its node behind an unchanged contract) waits for the dependency to be fresh. */
      const depCaused = st !== null && (st.status === 'stale-dep' || st.recheckDeps.length > 0);
      if (!named) {
        if (st === null || (st.status !== 'recheck' && st.status !== 'stale-dep')) continue;
        if (depCaused && unfreshDeps(id).length > 0) {
          skipped.push({ id, deps: unfreshDeps(id) });
          continue;
        }
      }
      const r: RecheckResult = { id, ok: false, refused: '', changes: [], depChanges: [], depNodeChanges: [], failures: [], check: null, recorded: false };
      results.push(r);
      const node = spec.nodes.get(id);
      if (!node || !st) {
        r.refused = `no behaviour node '${id}'`;
        continue;
      }
      if (graphInvalid) {
        r.refused = 'the spec graph is invalid';
        continue;
      }
      if (st.status !== 'recheck' && st.status !== 'fresh' && st.status !== 'stale-dep') {
        r.refused = node.inPlace === null
          ? `it is ${st.status} (${st.reasons.join('; ')}), not otherwise fresh: regenerate it`
          : st.status === 'changed'
            ? `its ${st.reasons.join('; ')}; review it, then lock ${id}`
            : `it is ${st.status} (${st.reasons.join('; ')}), not otherwise fresh: review it, then lock ${id} (or regenerate it)`;
        continue;
      }
      if (depCaused) {
        const bad = unfreshDeps(id);
        if (bad.length > 0) {
          r.refused = `its ${bad.length === 1 ? 'dependency' : 'dependencies'} ${bad.map((b) => `${b.id} (${b.status})`).join(', ')} not fresh: lock or recheck ${bad.length === 1 ? 'it' : 'them'} first`;
          continue;
        }
      }
      const ip = node.inPlace !== null;
      const lock = readLock(root, id);
      if (lock === null || lock === 'invalid') {
        r.refused = `its ${ip ? inPlaceLockRel(id) : 'lock.json'} cannot be read`;
        continue;
      }
      const drift = lockDrift(root, id, lock, placedFiles(spec, id));
      if (drift.length > 0) {
        const files = drift.map((d) => `${d.file} (${d.change})`).join(', ');
        r.refused = ip ? `its code changed since review: ${files}; review it, then lock ${id}` : `files differ from lock.json (code is never fixed by hand): ${files}`;
        continue;
      }
      r.changes = st.constraintChanges;
      r.depChanges = st.staleDeps;
      r.depNodeChanges = st.recheckDeps;
      const [res] = checkUnits(spec, [id]);
      r.check = res ?? null;
      if (!res || !res.ok) {
        r.failures = res ? failureLines(res) : [];
        r.refused = 'check failed';
        // The evidence a selective lock with the node unchanged needs: what failed, on the locked
        // files (an in-place unit has no selective lock: what fails is reviewed and locked).
        if (res && !ip) {
          const rec: RecheckRecord = {
            nodeHash: node.hash,
            checkHash: filesHash(root, id, 'check'),
            implHash: filesHash(root, id, 'impl'),
            failing: res.tests.report === undefined ? failuresOf(runInfo.get(res.tests)?.results ?? []).map(({ name, file, ids }) => ({ name, file, ids })) : [],
            findings: res.results.filter((x) => x.status === 'fail').flatMap((x) => (x.findings.length > 0 ? x.findings.map((f) => `${x.id} ${f.file}${f.line > 0 ? `:${f.line}` : ''} ${f.message}`) : [`${x.id} ${x.how}`])),
            constraints: st.constraintChanges.map((c) => `${c.id} ${c.change}`),
            deps: [...st.staleDeps.map((d) => `${d} contract changed`), ...st.recheckDeps.map((d) => `${d} changed, contract unchanged`)],
          };
          if (!res.tests.ok && rec.failing.length === 0) rec.findings.push(`tests ${res.tests.message}`);
          fs.writeFileSync(recheckPath(root, id), JSON.stringify(rec, null, 2) + '\n');
          r.recorded = true;
        }
        continue;
      }
      // A recheck that passes leaves nothing to patch.
      if (!ip) fs.rmSync(recheckPath(root, id), { force: true });
      // Rewrite only the dependency and constraint hashes; everything else in lock.json stays as written.
      const lockPath = lockFileOf(root, id);
      const raw: unknown = JSON.parse(fs.readFileSync(lockPath, 'utf8'));
      const obj: Record<string, unknown> = isPlainObject(raw) ? { ...raw } : {};
      // A changed dependency is fresh by now, so its current hashes are the ones the check ran
      // against; an unchanged one keeps its record, and an old record gains its node hash.
      const now = lockDeps(spec, node);
      const deps: Record<string, LockDep> = {};
      for (const d of Object.keys(now)) {
        const rec = lock.deps[d];
        const cur = now[d];
        if (cur === undefined) continue;
        deps[d] = rec === undefined || rec.node === null || r.depChanges.includes(d) || r.depNodeChanges.includes(d) ? cur : rec;
      }
      obj['deps'] = deps;
      obj['constraints'] = currentConstraintHashes(spec, id);
      fs.writeFileSync(lockPath, JSON.stringify(obj, null, 2) + '\n');
      r.ok = true;
    }
    const ok = results.every((r) => r.ok);
    if (json) {
      out.push(JSON.stringify({ ok, graphErrors: spec.errors, units: results, skipped }, null, 2));
      return done(ok ? 0 : 1);
    }
    if (graphInvalid) for (const e of spec.errors) err.push(fmtIssue('error', e));
    if (results.length === 0) out.push('nothing to recheck: no unit is in recheck status, and no stale-dep unit has only fresh dependencies.');
    const where = (id: string): string => (isInPlace(spec, id) ? `${id} (in place)` : `gen/${id}/`);
    for (const r of results) {
      if (r.ok) {
        const what = [
          ...r.depChanges.map((d) => `${d} contract changed`),
          ...r.depNodeChanges.map((d) => `${d} changed, contract unchanged`),
          ...r.changes.map((c) => `${c.id} ${c.change}`),
        ];
        const dep = r.depChanges.length + r.depNodeChanges.length > 0;
        const hashes = dep ? (r.changes.length > 0 ? 'dependency and constraint hashes' : 'dependency hashes') : 'constraint hashes';
        out.push(`rechecked ${where(r.id)} (${what.length > 0 ? what.join(', ') : 'constraints unchanged'}; ${r.check?.tests.pass ?? 0} tests passed): ${hashes} in ${isInPlace(spec, r.id) ? inPlaceLockRel(r.id) : 'lock.json'} updated`);
        continue;
      }
      if (r.failures.length > 0 && isInPlace(spec, r.id)) {
        out.push(`recheck ${where(r.id)}  FAILED — review the code below against the node and its dependencies, edit it, then lock ${r.id} (or regenerate the unit):`);
        out.push(...r.failures);
      } else if (r.failures.length > 0) {
        const they = (xs: string[]): string => (xs.length === 1 ? 'its' : 'their');
        out.push(r.depChanges.length > 0
          ? `recheck gen/${r.id}/  FAILED against the new contract of ${r.depChanges.join(', ')} — regenerate the unit (code is never fixed by hand):`
          : r.depNodeChanges.length > 0
            ? `recheck gen/${r.id}/  FAILED after ${r.depNodeChanges.join(', ')} changed without changing ${they(r.depNodeChanges)} contract — revise ${r.id}'s node if its text assumed the old behaviour, else regenerate the code below (code is never fixed by hand):`
            : `recheck gen/${r.id}/  FAILED — regenerate the files below (code is never fixed by hand):`);
        out.push(...r.failures);
      }
      if (r.recorded) out.push(`wrote gen/${r.id}/recheck.json (the failing checks: the evidence lock --selective ${r.id} needs once the code that fails is regenerated)`);
      err.push(`refusing to recheck ${r.id}: ${r.refused}; ${isInPlace(spec, r.id) ? inPlaceLockRel(r.id) : 'lock.json'} unchanged`);
    }
    for (const s of skipped) out.push(`not rechecked: ${s.id} (waits for ${s.deps.map((d) => `${d.id}, ${d.status}`).join('; ')}: lock or recheck ${s.deps.length === 1 ? 'it' : 'them'} first)`);
    return done(ok ? 0 : 1);
  }

  if (cmd === 'plan') {
    const [id, ...rest] = args;
    if (id === undefined || rest.length > 0) return { code: 2, stdout: '', stderr: 'usage: specgraph plan <id>\n' };
    const node = spec.nodes.get(id);
    if (!node) return { code: 1, stdout: '', stderr: `plan: no behaviour node '${id}'\n` };
    if (spec.errors.length > 0) {
      for (const e of spec.errors) err.push(fmtIssue('error', e));
      err.push(`plan: the spec graph is invalid`);
      return done(1);
    }
    const p = planUnit(spec, node);
    if (json) {
      out.push(JSON.stringify(p, null, 2));
      return done(0);
    }
    fmtPlan(p, spec.selective, out);
    return done(0);
  }

  if (cmd === 'redfirst') {
    const [id, ...rest] = args;
    const accept = options.get('--accept-errored');
    const usage = 'usage: specgraph redfirst <id> [--accept-errored "<reason>"] [--uncaptured <REQ-ID>="<reason>" ...]\n';
    if (id === undefined || rest.length > 0 || (accept !== undefined && accept.trim() === '')) return { code: 2, stdout: '', stderr: usage };
    /** --uncaptured <ID>=<reason>: why a changed ID needs no failing test. */
    const reasons: Record<string, string> = {};
    for (const u of multi.get('--uncaptured') ?? []) {
      const m = /^([^=\s]+)\s*=\s*(.*)$/s.exec(u);
      if (!m || (m[2] ?? '').trim() === '') return { code: 2, stdout: '', stderr: `--uncaptured takes <REQ-ID>="<reason>", got '${u}'\n${usage}` };
      reasons[m[1] ?? ''] = (m[2] ?? '').trim();
    }
    const refuse = (why: string, extra: string[] = []): RunResult => {
      err.push(...extra, `refusing to run redfirst ${id}: ${why}`);
      return done(1);
    };
    const node = spec.nodes.get(id);
    if (!node) return refuse(`no behaviour node '${id}'`);
    if (node.inPlace !== null) return inPlaceRefusal('redfirst', node, 1);
    if (spec.errors.length > 0) return refuse('the spec graph is invalid', spec.errors.map((e) => fmtIssue('error', e)));
    const p = planUnit(spec, node);
    if (p.status !== 'stale-body') return refuse(`it is ${p.status}${p.reasons.length > 0 ? ` (${p.reasons.join('; ')})` : ''}, not stale-body: a red-first run follows an edit of the node`);
    const lock = readLock(root, id);
    if (lock === null || lock === 'invalid' || p.changes === null) return refuse('its lock.json cannot be read');
    if (!p.changes.available) return refuse(`the lock predates per-requirement hashes, so what changed is unknown; regenerate the unit fully (lock ${id})`);
    const drift = implDrift(root, id, lock);
    if (drift.length > 0) return refuse(`implementation files differ from lock.json: ${drift.map((d) => `${d.file} (${d.change})`).join(', ')}; the red-first run is of the new checks against the OLD code, before any code is regenerated`);
    // A contract change is never a clarification and never a patch. A path closed by the
    // thresholds still runs: its record is the evidence lock --clarification needs.
    if (p.changes.sections.includes('contract')) return refuse(`full regeneration required: ${p.fullReasons.join('; ')}`);
    const notChanged = Object.keys(reasons).filter((x) => !p.changes?.ids.includes(x));
    if (notChanged.length > 0) return refuse(`--uncaptured names ${notChanged.join(', ')}, not ${notChanged.length === 1 ? 'a changed requirement' : 'changed requirements'} (changed: ${p.changes.ids.join(', ') || 'none'})`);
    const checkFiles = checkFileHashes(root, id);
    const run = ownTarget(spec, id).runChecks(unitView(spec, id));
    const tests = { ok: run.ok && run.results.every((x) => x.outcome === 'pass' || x.outcome === 'skipped'), message: run.message, tests: run.counts.tests, pass: run.counts.pass, fail: run.counts.fail };
    if (run.stopped !== null) return refuse(`the tests did not run: ${tests.message}`);
    const all = failuresOf(run.results);
    if (!tests.ok && all.length === 0) all.push({ name: `(the test run failed without a failing test: ${tests.message})`, file: '', ids: [], assertion: false, error: messageLine(tests.message) });
    const errored: ErroredTest[] = all.filter((f) => !f.assertion).map(({ name, file, ids, error }) => ({ name, file, ids, error }));
    const acceptedErrored = accept !== undefined && errored.length > 0 ? accept.trim() : null;
    // Only assertion failures capture a change, unless the errored tests were accepted as failing.
    const failing: FailingTest[] = all.filter((f) => f.assertion || acceptedErrored !== null).map(({ name, file, ids }) => ({ name, file, ids }));
    const changed = new Set(p.changes.ids);
    const captured = p.changes.ids.filter((x) => failing.some((f) => f.ids.includes(x)));
    const rf: RedFirst = {
      nodeHash: node.hash,
      changed: p.changes.ids,
      failing,
      errored,
      acceptedErrored,
      captured,
      unrelatedFailures: failing.filter((f) => !f.ids.some((x) => changed.has(x))).map((f) => f.name),
      // A reason is recorded only for an ID the run did not capture.
      uncapturedReasons: Object.fromEntries(Object.entries(reasons).filter(([x]) => !captured.includes(x)).sort((a, b) => cmp(a[0], b[0]))),
      checkFiles,
      checkHash: filesHash(root, id, 'check'),
    };
    fs.writeFileSync(redFirstPath(root, id), JSON.stringify(rf, null, 2) + '\n');
    const verdict = redFirstVerdict(rf);
    const code = verdict === 'unrelated failures' || verdict === 'errored checks' || verdict === 'partly captured' ? 1 : 0;
    if (json) {
      out.push(JSON.stringify({ ...rf, verdict, tests: { tests: tests.tests, pass: tests.pass, fail: tests.fail } }, null, 2));
      return done(code);
    }
    const loc = (f: FailingTest): string => (f.file !== '' ? `  (${f.file})` : '');
    out.push(`redfirst ${id}: ${tests.message} on the old code; changed: ${rf.changed.length > 0 ? rf.changed.join(', ') : '(no requirement)'}`);
    for (const f of all.filter((x) => x.assertion)) out.push(`  FAIL  ${f.name}${loc(f)}${!f.ids.some((x) => changed.has(x)) ? '  — cites none of the changed IDs' : ''}`);
    if (errored.length > 0) {
      out.push(`errored — failed without reaching an assertion${acceptedErrored !== null ? ' (accepted as failing)' : ''}:`);
      for (const e of errored) out.push(`  ERROR  ${e.name}${loc(e)}${acceptedErrored !== null && !e.ids.some((x) => changed.has(x)) ? '  — cites none of the changed IDs' : ''}`, `         ${e.error}`);
    }
    if (accept !== undefined && acceptedErrored === null) out.push('note: no test errored, so --accept-errored had no effect');
    if (acceptedErrored !== null) out.push(`accepted: ${acceptedErrored}`);
    const ignored = Object.keys(reasons).filter((x) => captured.includes(x));
    if (ignored.length > 0) out.push(`note: ${ignored.join(', ')} ${ignored.length === 1 ? 'is' : 'are'} captured, so --uncaptured for ${ignored.length === 1 ? 'it' : 'them'} was not recorded`);
    for (const [x, why] of Object.entries(rf.uncapturedReasons)) out.push(`uncaptured, with a reason: ${x}: ${why}`);
    if (p.verdict !== 'selective') out.push(`note: the selective path is closed (${p.fullReasons.join('; ')}): this run is evidence for lock --clarification only`);
    out.push(`wrote gen/${id}/redfirst.json`);
    if (verdict === 'errored checks') {
      out.push(`verdict: errored checks — ${plural(errored.length, 'test')} failed without reaching an assertion: the check itself may be broken; fix or explain before proceeding`);
      out.push(`next: fix the check (back to the check writer) and run redfirst ${id} again; if the old code makes a correct test throw, say why: redfirst ${id} --accept-errored "<reason>"`);
    } else if (verdict === 'captured') {
      out.push(`verdict: captured — ${rf.captured.join(', ')} ${rf.captured.length === 1 ? 'is' : 'are'} captured by failing tests`);
      const uncaptured = rf.changed.filter((x) => !rf.captured.includes(x));
      if (uncaptured.length > 0) out.push(`  not captured by any failing test, with a recorded reason: ${uncaptured.join(', ')}`);
      out.push(`next: regenerate the code citing ${rf.captured.join(', ')} (briefs/selective-code.md, given the failing test names above), then: lock --selective ${id}`);
    } else if (verdict === 'partly captured') {
      const missing = unexplainedUncaptured(rf);
      out.push(`verdict: partly captured — ${rf.captured.join(', ')} ${rf.captured.length === 1 ? 'is' : 'are'} captured by failing tests; not captured by any failing test: ${missing.join(', ')}`);
      out.push(`next: get a test that tells old from new written for ${missing.join(', ')} and run redfirst ${id} again; or, where a changed requirement needs none (reworded only), say why: redfirst ${id} --uncaptured ${missing[0] ?? '<ID>'}="<reason>"`);
    } else if (verdict === 'not captured') {
      out.push('verdict: not captured — no test fails on the old code');
      out.push(`next: if the edit is a clarification, lock --clarification ${id}; if behaviour changed, the checks do not capture it: write a test that tells old from new, or regenerate the unit fully`);
    } else {
      out.push(`verdict: unrelated failures — ${rf.unrelatedFailures.length} failing ${rf.unrelatedFailures.length === 1 ? 'test cites' : 'tests cite'} none of the changed IDs`);
      out.push('next: the regenerated checks broke something, or the old code was already wrong; do not proceed selectively until that is explained');
    }
    return done(code);
  }

  if (cmd === 'fetch-upstream') {
    const file = 'spec/sources.json';
    if (!fs.existsSync(path.join(root, file))) return { code: 1, stdout: '', stderr: `fetch-upstream: no ${file}; list the pinned upstream repositories there\n` };
    const srcErrors = spec.errors.filter((e) => e.file === file);
    if (srcErrors.length > 0 || spec.sources === null) {
      for (const e of srcErrors) err.push(fmtIssue('error', e));
      err.push(`fetch-upstream: ${file} is invalid`);
      return done(1);
    }
    const sources = spec.sources;
    const unknownNames = args.filter((a) => !sources.has(a));
    if (unknownNames.length > 0) return { code: 1, stdout: '', stderr: `fetch-upstream: not in ${file}: ${unknownNames.join(', ')}\n` };
    const names = args.length > 0 ? args : [...sources.keys()].sort(cmp);
    const results = names.flatMap((n) => {
      const src = sources.get(n);
      return src ? [fetchSource(root, src)] : [];
    });
    const ok = results.every((r) => r.action !== 'failed');
    if (json) {
      out.push(JSON.stringify({ ok, sources: results }, null, 2));
      return done(ok ? 0 : 1);
    }
    for (const r of results) {
      const at = r.commit.slice(0, 12);
      if (r.action === 'current') out.push(`${r.name}: already at ${at}`);
      else if (r.action === 'fetched') out.push(`${r.name}: fetched ${at} into .upstream/${r.name}/`);
      else if (r.action === 'refetched') out.push(`${r.name}: re-fetched ${at} into .upstream/${r.name}/ (was ${r.previous === null ? 'not a clone' : r.previous.slice(0, 12)})`);
      else err.push(`${r.name}: fetch of ${at} from ${r.url} failed: ${r.error}`);
    }
    if (!ok) err.push('fetch-upstream: some sources could not be fetched; .upstream/ is unchanged for them');
    return done(ok ? 0 : 1);
  }

  if (cmd === 'trace') {
    const [arg, ...rest] = args;
    if (arg === undefined || rest.length > 0) return { code: 2, stdout: '', stderr: 'usage: specgraph trace <REQ-ID | path[:line]>\n' };
    if (ID_RE.test(arg)) {
      const t = traceId(spec, arg);
      if (json) {
        out.push(JSON.stringify(t, null, 2));
        return done(t.known ? 0 : 1);
      }
      if (t.requirement) {
        const r = t.requirement;
        out.push(`${r.id}  (${r.ownerKind} ${r.owner}, ${r.file}:${r.line})`);
        out.push(`  ${r.text}`);
        if (r.ownerKind === 'behaviour') for (const n of targetNotes(spec, r.owner)) out.push(`  ${n}`);
        const owner = spec.nodes.get(r.owner);
        if (owner !== undefined) for (const l of targetNamed(spec, owner.target)?.traceNotes?.(owner, r.id, spec) ?? []) out.push(`  ${l}`);
      } else {
        out.push(`${arg}: not a requirement ID in the spec`);
      }
      out.push(`implementation (${t.impl.length}):`);
      for (const h of t.impl) out.push(`  ${h.file}:${h.line}${h.kind === 'req-none' ? `  req-none — ${h.note}` : ''}${h.inCheck ? '  (in check/)' : ''}`);
      out.push(`tests (${t.tests.length}):`);
      for (const h of t.tests) out.push(`  ${h.file}:${h.line}  ${h.name}${h.kind !== 'test' ? `  (${h.kind})` : ''}`);
      return done(t.known ? 0 : 1);
    }
    const t = tracePath(spec, arg, cwd);
    if (t === null) return { code: 1, stdout: '', stderr: `no such requirement ID or file: ${arg}\n` };
    if (json) {
      out.push(JSON.stringify(t, null, 2));
      return done(0);
    }
    out.push(`${t.file}${t.line !== null ? `:${t.line}` : ''}: ${t.ids.length} requirement ID(s)`);
    for (const i of t.ids) {
      out.push(`  ${i.id}  (line ${i.lines.join(', ')}; ${i.known ? `${i.owner}, ${i.where}` : 'NOT IN SPEC'})`);
      if (i.known) out.push(`    ${i.text}`);
    }
    return done(t.ids.every((i) => i.known) ? 0 : 1);
  }

  if (cmd === 'impact') {
    if (args.length === 0) return { code: 2, stdout: '', stderr: 'usage: specgraph impact <decision | upstream | hole | REQ-ID | node id>...\n' };
    const im = impact(spec, args);
    if (json) {
      out.push(JSON.stringify(im, null, 2));
      return done(im.unknown.length > 0 ? 1 : 0);
    }
    for (const u of im.unknown) err.push(`impact: '${u}' is not a decision, upstream record, hole, requirement ID or node id`);
    for (const i of im.inputs) out.push(`${i.arg} (${i.kind}): ${i.requirements.length} requirement(s)`);
    for (const g of im.units) {
      out.push('');
      const pct = `${Math.round(g.fraction * 100)}%`;
      if (g.kind === 'behaviour') out.push(`unit ${g.id} — ${g.requirements.length} of ${g.total} requirements (${pct})`);
      else {
        const c = spec.constraints.get(g.id);
        const scope = c === undefined ? '' : c.scope === 'all' ? 'all units' : c.scope.join(', ');
        out.push(`constraint ${g.id} — ${g.requirements.length} of ${g.total} requirements (${pct}); in scope: ${scope}`);
      }
      out.push('  requirements:');
      for (const r of g.requirements) out.push(`    ${r.id}  ${firstLine(r.text)}`);
      out.push(`  checks to regenerate (${g.tests.length}):`);
      for (const h of g.tests) out.push(`    ${h.file}:${h.line}  ${h.name}${h.kind !== 'test' ? `  (${h.kind})` : ''}`);
      out.push(`  code that would be re-checked, regenerated if a check fails (${g.code.length}):`);
      for (const h of g.code) out.push(`    ${h.file}:${h.line}${h.kind === 'req-none' ? `  req-none — ${h.note}` : ''}`);
    }
    if (im.dependents.length > 0) {
      out.push('');
      out.push('dependents — only affected if the Contract section changes:');
      for (const d of im.dependents) out.push(`  ${d.id}  (depends on ${d.via.join(', ')})`);
    }
    out.push('');
    const t = im.totals;
    out.push(`totals: ${t.units} unit(s), ${t.requirements} requirement(s), ${t.tests} test(s), ${t.code} code location(s); ${t.dependents} dependent unit(s)`);
    if (im.units.length > 0) out.push(`touched: ${im.units.map((g) => `${g.id} ${g.requirements.length}/${g.total} (${Math.round(g.fraction * 100)}%)`).join(', ')}`);
    return done(im.unknown.length > 0 ? 1 : 0);
  }

  if (cmd === 'holes') {
    if (args.length > 0) return { code: 2, stdout: '', stderr: 'usage: specgraph holes [--owner] [--all]\n' };
    const owner = flags.has('--owner');
    const all = flags.has('--all');
    const classes = owner ? OWNER_CLASSES : HOLE_CLASSES;
    const reqCount = (h: HoleRecord): number => new Set(h.about.flatMap((x) => expandRef(spec, x))).size;
    const shown = [...spec.holes.values()]
      .filter((h) => (all || h.status === 'open') && classes.includes(h.class))
      .sort((a, b) => HOLE_CLASSES.indexOf(a.class) - HOLE_CLASSES.indexOf(b.class) || cmp(a.status, b.status) || cmp(a.id, b.id));
    const awaiting = owner ? [...spec.decisions.values()].filter((d) => d.status === 'needs-owner' || d.status === 'open').sort((a, b) => cmp(a.status, b.status) || cmp(a.id, b.id)) : [];
    if (json) {
      out.push(JSON.stringify({
        holes: shown.map((h) => (owner ? { ...h, requirements: reqCount(h) } : h)),
        ...(owner ? { decisionsAwaitingOwner: awaiting.map((d) => ({ ...d, requirements: new Set(d.affects.flatMap((x) => expandRef(spec, x))).size })) } : {}),
        errors: spec.errors,
      }, null, 2));
      return done(0);
    }
    const open = shown.filter((h) => h.status === 'open');
    out.push(`${owner ? 'holes that need the owner' : 'holes'}: ${open.length} open${all ? `, ${shown.length - open.length} resolved` : ''}, ${open.filter((h) => h.blocks).length} blocking`);
    for (const cls of classes) {
      const hs = shown.filter((h) => h.class === cls);
      if (hs.length === 0) continue;
      out.push('');
      out.push(`${cls} (${hs.length})`);
      const w = Math.max(...hs.map((h) => h.id.length)) + 2;
      const aw = Math.min(40, Math.max(...hs.map((h) => h.about.join(', ').length))) + 2;
      for (const h of hs) {
        const flag = h.status === 'resolved' ? 'resolved' : h.blocks ? 'BLOCKS' : '-';
        const n = owner ? `${pad(`${reqCount(h)} req`, 9)}` : '';
        out.push(`  ${pad(h.id, w)}${pad(firstLine(h.about.join(', '), 40), aw)}${pad(flag, 10)}${n}${h.title}`);
        if (h.units.length > 1 || h.applied.length > 0) {
          out.push(`  ${pad('', w)}applied: ${h.applied.length > 0 ? h.applied.join(', ') : '-'}; pending: ${h.pending.length > 0 ? h.pending.join(', ') : '-'}`);
        }
        if (h.status === 'open' && h.blocks !== h.blocksDefault && h.blocksReason !== '') out.push(`  ${pad('', w)}blocks: ${h.blocks} (${h.blocksReason})`);
      }
    }
    for (const h of shown) {
      if (h.status === 'open' && h.applied.length > 0 && h.units.length > 0 && h.pending.length === 0) {
        out.push(`warning: hole ${h.id} is applied in every unit it touches (${h.units.join(', ')}); it can be resolved`);
      }
    }
    if (owner) {
      out.push('');
      out.push(`Decisions awaiting the owner (${awaiting.length})`);
      const w = Math.max(0, ...awaiting.map((d) => d.id.length)) + 2;
      for (const d of awaiting) {
        const n = new Set(d.affects.flatMap((x) => expandRef(spec, x))).size;
        out.push(`  ${pad(d.id, w)}${pad(d.status, 13)}${pad(`${n} req`, 9)}${d.title}`);
      }
    }
    if (spec.errors.length > 0) out.push(`note: the spec graph has ${spec.errors.length} error(s); see specgraph status`);
    return done(0);
  }

  const own = targetCommand(cmd, spec.targetList);
  if (own !== null) {
    const r = own.run({ root, json, cwd, args, progress: () => undefined }, {}, () => spec, options);
    return 'then' in r ? { code: 2, stdout: '', stderr: `'${cmd}' runs asynchronously: call runAsync (the CLI does)\n` } : r;
  }

  if (cmd === 'upstream-hash') {
    const [source, range, ...rest] = args;
    const m = /^(\d+)-(\d+)$/.exec(range ?? '');
    if (source === undefined || !m || rest.length > 0) return { code: 2, stdout: '', stderr: 'usage: specgraph upstream-hash <repo>:<path> <a>-<b>\n' };
    const from = Number(m[1]);
    const to = Number(m[2]);
    const h = upstreamHash(root, source, from, to);
    if ('error' in h) return { code: 1, stdout: '', stderr: `upstream-hash: ${h.error}\n` };
    if (json) out.push(JSON.stringify({ source, lines: `${from}-${to}`, sha256: h.hash, first: splitLines(h.text)[0] ?? '' }, null, 2));
    else out.push(h.hash);
    return done(0);
  }

  return { code: 2, stdout: '', stderr: `unknown command '${cmd}'\n${usage(project)}\n` };
}

const invokedPath = process.argv[1];
if (invokedPath !== undefined && fs.existsSync(invokedPath) && fs.realpathSync(invokedPath) === fs.realpathSync(fileURLToPath(import.meta.url))) {
  // Not a top-level await, and not before this module has finished evaluating: mutate.ts and
  // compare.ts import it.
  setImmediate(() => void runAsync(process.argv.slice(2), process.cwd(), { progress: (line) => process.stderr.write(`${line}\n`) }).then((r) => {
    process.stdout.write(r.stdout);
    process.stderr.write(r.stderr);
    process.exitCode = r.code;
  }));
}
