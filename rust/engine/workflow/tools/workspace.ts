// Workspaces and provenance: the blindness between roles, made by construction and recorded.
//
// `workspace <role> <unit> --out <dir>` writes a directory holding exactly what the role may read
// for the unit (briefs/README.md, "Blindness rules"), laid out like the project so the tool runs
// in it: the role's agent is pointed at that directory and nowhere else. `collect <role> <unit>
// --from <dir>` copies back only the files the role produces (the implementation for an
// implementing role, check/ for a check-writing role), refusing any other change, and records in
// gen/<unit>/provenance.json, for each file collected, who produced it from which view. `lock`
// and `status --json` read that record: every implementation and check file covered, by a view
// that held none of the other side's files ("blind split: recorded"), or a warning saying what is
// not. The tool sees what a workspace held, never what an agent read outside it.
//
// Which files of a unit are implementation and which are checks is the protocol's rule (check/
// holds the checks; the rest, the records and the target's evidence directories excepted, is the
// implementation); what a target needs besides gen/ to run a unit is its tree capability's
// `prepare`. Nothing here names a target.

import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  type BehaviourNode,
  type RunResult,
  type Spec,
  cmp,
  fmtIssue,
  inScope,
  isImplFile,
  isInside,
  isPlainObject,
  isUnitRecord,
  loadSpec,
  ownTarget,
  plural,
  readRecheck,
  readRedFirst,
  readUnitRecord,
  relTo,
  sha256,
  splitLines,
  unitClosure,
  unitDirOf,
  unitFiles,
  unitTarget,
} from './specgraph.ts';

/** The workflow directory: the method and the general briefs. */
const WORKFLOW = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

/** The manifest a workspace carries at its root: what it held when it was made. */
export const MANIFEST = 'specgraph-workspace.json';
/** The provenance record of a unit, beside lock.json (a record: outside the lock's hashes). */
export const PROVENANCE = 'provenance.json';

/** What a role writes: the unit's implementation, its checks, or nothing in the project. */
export type Slot = 'impl' | 'check';

/** What a role's view holds, from the briefs' "may read" headers. */
interface RoleView {
  /** The general brief of the role (a target may replace it). */
  brief: string;
  writes: Slot | null;
  /** The unit's own files in view: none, its implementation, its checks, everything (records included), or only mutation.json. */
  unit: 'none' | 'impl' | 'check' | 'all' | 'mutation';
  /** Its dependencies' generated units (transitively): their implementation files (what the unit may import), everything, or nothing. */
  deps: 'impl' | 'all' | 'none';
  /** The spec: the node, its dependencies' contracts and the constraints in scope ('unit'), or the whole spec/ ('all'). */
  spec: 'unit' | 'all';
  /** Authored records beside the spec: the decision and upstream records the node links to, its decisions only, or none. */
  records: 'linked' | 'decisions' | 'none';
  /** Hole records (and their evidence): none, or those touching the unit (`--holes` narrows them). */
  holes: boolean;
  /** The unit's hole evidence directory (the adversary tests handed over for porting). */
  evidence: boolean;
  /** The names (and cited IDs) of the failing checks of redfirst.json or recheck.json, never their source. */
  failures: boolean;
}

const blindSpec = { deps: 'impl', spec: 'unit', holes: false, evidence: false, failures: false } as const;

/** The roles a workspace is made for, by the name of their general brief. */
export const ROLES: Readonly<Record<string, RoleView>> = {
  implementer: { ...blindSpec, brief: 'implementer.md', writes: 'impl', unit: 'none', records: 'linked' },
  'selective-code': { ...blindSpec, brief: 'selective-code.md', writes: 'impl', unit: 'impl', records: 'linked', failures: true },
  'check-writer': { ...blindSpec, brief: 'check-writer.md', writes: 'check', unit: 'check', records: 'linked' },
  'selective-checks': { ...blindSpec, brief: 'selective-checks.md', writes: 'check', unit: 'check', records: 'linked' },
  'port-tests': { ...blindSpec, brief: 'port-tests.md', writes: 'check', unit: 'check', records: 'none', evidence: true },
  'adversary-code': { brief: 'adversary-code.md', writes: null, unit: 'all', deps: 'all', spec: 'all', records: 'none', holes: false, evidence: false, failures: false },
  'adversary-checks': { brief: 'adversary-checks.md', writes: null, unit: 'all', deps: 'all', spec: 'all', records: 'none', holes: false, evidence: false, failures: false },
  'adjudication-review': { brief: 'adjudication-review.md', writes: null, unit: 'mutation', deps: 'none', spec: 'unit', records: 'decisions', holes: true, evidence: false, failures: false },
};

const ROLE_NAMES = Object.keys(ROLES).join(' | ');

/** The slot a unit-relative path of a unit belongs to; null for a record or a target's evidence. */
export function slotOf(root: string, rel: string): Slot | null {
  if (isUnitRecord(root, rel)) return null;
  return isImplFile(rel) ? 'impl' : 'check';
}

/** One hash over a list of files and their hashes: sha256 of the sorted lines `<path> NUL <sha256>`. */
export function viewHash(files: Readonly<Record<string, string>>): string {
  return sha256(Object.keys(files).sort(cmp).map((p) => `${p}\0${files[p] ?? ''}`).join('\n'));
}

/** The files of a directory (relative posix path → sha256), a symbolic link hashed by its target and not followed; the manifest left out. */
export function treeFiles(dir: string): Record<string, string> {
  const out: Record<string, string> = {};
  const walk = (d: string): void => {
    for (const e of fs.readdirSync(d, { withFileTypes: true }).sort((a, b) => cmp(a.name, b.name))) {
      const p = path.join(d, e.name);
      const rel = relTo(dir, p);
      if (rel === MANIFEST) continue;
      if (e.isSymbolicLink()) out[rel] = sha256(`symlink\0${fs.readlinkSync(p)}`);
      else if (e.isDirectory()) walk(p);
      else if (e.isFile()) out[rel] = sha256(fs.readFileSync(p));
    }
  };
  if (fs.existsSync(dir)) walk(dir);
  return out;
}

// ---------------------------------------------------------------------------
// The view

/** The text of a dependency's node as a view holds it: its frontmatter, title and ## Contract, the other sections named and left out. */
function contractOnly(spec: Spec, node: BehaviourNode): string {
  const lines = splitLines(fs.readFileSync(path.join(spec.root, node.file), 'utf8'));
  const close = lines.findIndex((l, i) => i > 0 && l.trim() === '---');
  const fm = close > 0 ? lines.slice(0, close + 1) : [];
  const first = node.sections[0]?.start ?? lines.length;
  const title = lines.slice(fm.length, first).find((l) => /^#[ \t]/.test(l)) ?? `# ${node.id}`;
  const contract = node.sections.find((s) => s.name === 'Contract')?.text.trimEnd() ?? '## Contract';
  const left = (name: string): string => `## ${name}\n\n(Not in this view: a dependency is read through its ## Contract only.)\n`;
  return [...fm, title, '', contract, '', left('Requirements'), left('Vectors'), left('Decisions'), left('Open questions')].join('\n');
}

/** A constraint as a view holds it: verbatim, unless its scope lists nodes the view lacks, which are left out of the list. */
function constraintText(spec: Spec, id: string, inView: ReadonlySet<string>): string {
  const c = spec.constraints.get(id);
  const text = fs.readFileSync(path.join(spec.root, c?.file ?? ''), 'utf8');
  if (c === undefined || c.scope === 'all' || c.scope.every((s) => inView.has(s))) return text;
  const lines = splitLines(text);
  const close = lines.findIndex((l, i) => i > 0 && l.trim() === '---');
  const at = lines.findIndex((l, i) => i < close && /^scope\s*:/.test(l));
  if (at < 0) return text;
  let end = at + 1;
  while (end < close && /^\s+-\s/.test(lines[end] ?? '')) end++;
  const kept = c.scope.filter((s) => inView.has(s));
  lines.splice(at, end - at, `scope: [${kept.join(', ')}]   # in this view: the nodes of its scope the view holds`);
  return lines.join('\n');
}

/** The decision and upstream records a node links to: those whose `affects` names it or one of its requirements, and those its text names in backticks. */
function linkedRecords(spec: Spec, node: BehaviourNode, kinds: readonly ('decisions' | 'upstream')[]): { kind: string; id: string; file: string }[] {
  const text = fs.readFileSync(path.join(spec.root, node.file), 'utf8');
  const refs = new Set([node.id, ...node.requirements.map((r) => r.id)]);
  const out: { kind: string; id: string; file: string }[] = [];
  for (const kind of kinds) {
    const recs = kind === 'decisions' ? [...spec.decisions.values()] : [...spec.upstream.values()];
    for (const r of recs) if (r.affects.some((a) => refs.has(a)) || text.includes(`\`${r.id}\``)) out.push({ kind, id: r.id, file: r.file });
  }
  return out.sort((a, b) => cmp(a.file, b.file));
}

/** The module path of each target the project's config names, absolute. */
function targetModules(root: string): Record<string, string> {
  try {
    const v: unknown = JSON.parse(fs.readFileSync(path.join(root, 'spec', 'config.json'), 'utf8'));
    const t = isPlainObject(v) ? v['targets'] : undefined;
    if (!isPlainObject(t)) return {};
    return Object.fromEntries(Object.entries(t).flatMap(([k, p]) => (typeof p === 'string' ? [[k, path.resolve(root, p)]] : [])));
  } catch {
    return {};
  }
}

/** spec/config.json as a view holds it: the targets' module paths made absolute, so they load from the workspace; the rest verbatim. */
function configText(root: string): string | null {
  const abs = path.join(root, 'spec', 'config.json');
  if (!fs.existsSync(abs)) return null;
  const text = fs.readFileSync(abs, 'utf8');
  let v: unknown;
  try {
    v = JSON.parse(text);
  } catch {
    return text;
  }
  if (!isPlainObject(v) || !isPlainObject(v['targets'])) return text;
  return JSON.stringify({ ...v, targets: { ...v['targets'], ...targetModules(root) } }, null, 2) + '\n';
}

/** The general brief names a target's brief says it replaces: the backticked `*.md` names of the paragraph that says "Replaces". */
function replaces(text: string): string[] {
  const lines = splitLines(text).slice(0, 12);
  const at = lines.findIndex((l) => /\bReplaces\b/.test(l));
  if (at < 0) return [];
  const para: string[] = [];
  for (let i = at; i < lines.length && (lines[i] ?? '').trim() !== ''; i++) para.push(lines[i] ?? '');
  return [...para.join(' ').matchAll(/`([\w.-]+\.md)`/g)].map((m) => m[1] ?? '');
}

/** The briefs a role's agent works from: the general brief and the target's addendum, or the target's replacement. */
function briefsOf(spec: Spec, unit: string, role: RoleView): { from: string; to: string }[] {
  const general = path.join(WORKFLOW, 'briefs', role.brief);
  const mod = targetModules(spec.root)[unitTarget(spec, unit)];
  const dir = mod === undefined ? null : path.join(path.dirname(mod), 'briefs');
  const out: { from: string; to: string }[] = [];
  if (mod !== undefined && fs.existsSync(path.join(path.dirname(mod), 'README.md'))) out.push({ from: path.join(path.dirname(mod), 'README.md'), to: 'context/target/README.md' });
  const own = dir !== null && fs.existsSync(dir) ? fs.readdirSync(dir).filter((f) => f.endsWith('.md')).sort(cmp) : [];
  const replacement = own.find((f) => f !== role.brief && replaces(fs.readFileSync(path.join(dir ?? '', f), 'utf8')).includes(role.brief));
  if (replacement !== undefined) return [...out, { from: path.join(dir ?? '', replacement), to: `context/target/briefs/${replacement}` }];
  out.push({ from: general, to: `context/briefs/${role.brief}` });
  if (own.includes(role.brief)) out.push({ from: path.join(dir ?? '', role.brief), to: `context/target/briefs/${role.brief}` });
  return out;
}

/** The orientation note at context/README.md. */
function orientation(role: string, unit: string, v: RoleView): string {
  const writes = v.writes === 'impl' ? `the implementation of the unit: files under gen/${unit}/ outside check/` : v.writes === 'check' ? `the checks of the unit: files under gen/${unit}/check/` : 'nothing: this role writes nothing in the project';
  const lacks = [
    v.unit === 'none' || v.unit === 'check' || v.unit === 'mutation' ? `the unit's implementation (gen/${unit}/ outside check/)` : '',
    v.unit === 'none' || v.unit === 'impl' || v.unit === 'mutation' ? `the unit's checks (gen/${unit}/check/)` : '',
    v.unit !== 'all' ? "the unit's records (lock.json, redfirst.json, ...)" : '',
    v.spec === 'unit' ? "the dependencies' requirements, vectors and decisions (each dependency's node holds its ## Contract only)" : '',
    v.deps === 'impl' ? "the dependencies' checks and records" : v.deps === 'none' ? "the dependencies' generated units" : '',
    'git history, other agents\' scratch directories, the coordinator\'s messages',
  ].filter((x) => x !== '');
  return [
    `# Workspace: ${role} of ${unit}`,
    '',
    'This directory is the whole of what this role may read for this unit, laid out like the',
    'project. Run the tool here with `--root <this directory>`. Anything not here is not part of',
    'your view.',
    '',
    `Writes: ${writes}. The coordinator collects only that; any other change refuses the collection.`,
    '',
    'Not in this view:',
    ...lacks.map((x) => `- ${x}`),
    '',
    'Here: `context/briefs/` (the general brief, as a template: the coordinator hands you it filled in),',
    "`context/target/` (the unit's target: its README, its addendum or replacement brief),",
    '`context/method/README.md` (the method), and the records the role may read under `context/`.',
    '',
  ].join('\n');
}

/** What a view holds: workspace-relative path → content (a Buffer, or text). */
export function viewFiles(spec: Spec, role: string, unit: string, opts: { holes?: string[] } = {}): Map<string, Buffer | string> {
  const v = ROLES[role];
  const node = spec.nodes.get(unit);
  if (v === undefined || node === undefined) throw new Error(`no view for ${role} of ${unit}`);
  const { root } = spec;
  const files = new Map<string, Buffer | string>();
  const copy = (abs: string, to: string): void => {
    files.set(to, fs.readFileSync(abs));
  };
  const closure = unitClosure(spec, unit);
  const deps = closure.filter((u) => u !== unit);
  const config = configText(root);
  if (config !== null) files.set('spec/config.json', config);
  if (v.spec === 'all') {
    for (const [rel, abs] of walkFiles(path.join(root, 'spec'))) if (rel !== 'config.json') copy(abs, `spec/${rel}`);
  } else {
    copy(path.join(root, node.file), node.file);
    for (const d of deps) {
      const dn = spec.nodes.get(d);
      if (dn !== undefined) files.set(dn.file, contractOnly(spec, dn));
    }
    const inView = new Set(closure);
    const target = unitTarget(spec, unit);
    for (const c of [...spec.constraints.values()].sort((a, b) => cmp(a.id, b.id))) if (inScope(c, unit, target)) files.set(c.file, constraintText(spec, c.id, inView));
    const kinds = v.records === 'linked' ? (['decisions', 'upstream'] as const) : v.records === 'decisions' ? (['decisions'] as const) : [];
    for (const r of linkedRecords(spec, node, kinds)) copy(path.join(root, r.file), `context/${r.kind}/${r.id}.md`);
  }
  if (v.holes) {
    const holes = [...spec.holes.values()].filter((h) => (opts.holes !== undefined ? opts.holes.includes(h.id) : h.units.includes(unit))).sort((a, b) => cmp(a.id, b.id));
    for (const h of holes) {
      copy(path.join(root, h.file), `context/holes/${h.id}.md`);
      for (const e of h.evidence) for (const [rel, abs] of walkFiles(path.resolve(root, e), true)) copy(abs, `context/${relTo(root, path.resolve(root, e))}${rel === '' ? '' : `/${rel}`}`);
    }
  }
  if (v.evidence) {
    const dir = path.join(root, 'spec', 'holes', 'evidence', unit);
    for (const [rel, abs] of walkFiles(dir)) copy(abs, `context/spec/holes/evidence/${unit}/${rel}`);
  }
  // Generated units: the unit's own files as the role may read them, and its dependencies'.
  for (const u of closure) {
    const want = u === unit ? v.unit : v.deps;
    if (want === 'none') continue;
    const dir = unitDirOf(root, u);
    for (const [rel, abs] of walkFiles(dir)) {
      const slot = slotOf(root, rel);
      const keep = want === 'all' || (want === 'mutation' ? rel === 'mutation.json' : slot === want);
      if (keep) copy(abs, `gen/${u}/${rel}`);
    }
  }
  if (v.failures) {
    const rf = readRedFirst(root, unit);
    const rc = readRecheck(root, unit);
    const from = rf !== null && rf !== 'invalid' ? { record: 'redfirst.json', failing: rf.failing } : rc !== null && rc !== 'invalid' ? { record: 'recheck.json', failing: rc.failing } : null;
    if (from !== null) files.set('context/failures.json', JSON.stringify({ from: from.record, failing: from.failing.map((f) => ({ name: f.name, ids: f.ids })) }, null, 2) + '\n');
  }
  for (const b of briefsOf(spec, unit, v)) copy(b.from, b.to);
  copy(path.join(WORKFLOW, 'README.md'), 'context/method/README.md');
  files.set('context/README.md', orientation(role, unit, v));
  return files;
}

/** Regular files under `dir` (relative posix path → absolute), sorted; a file given as `dir` is listed as ''. */
function walkFiles(dir: string, fileToo = false): [string, string][] {
  if (!fs.existsSync(dir)) return [];
  if (fileToo && fs.statSync(dir).isFile()) return [['', dir]];
  const out: [string, string][] = [];
  const walk = (d: string): void => {
    for (const e of fs.readdirSync(d, { withFileTypes: true }).sort((a, b) => cmp(a.name, b.name))) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (e.isFile()) out.push([relTo(dir, p), p]);
    }
  };
  walk(dir);
  return out;
}

// ---------------------------------------------------------------------------
// The provenance record

export interface ProvenanceEntry {
  sha256: string;
  role: string;
  model: string | null;
  brief: string | null;
  view: string;
  at: string;
}

export interface ProvenanceView {
  role: string;
  unit: string;
  created: string;
  files: Record<string, string>;
}

export interface Provenance {
  files: Record<string, ProvenanceEntry>;
  views: Record<string, ProvenanceView>;
}

const isStr = (x: unknown): x is string => typeof x === 'string';
const strRecord = (x: unknown): Record<string, string> | null => (isPlainObject(x) && Object.values(x).every(isStr) ? (x as Record<string, string>) : null); // narrow: checked above

/** gen/<id>/provenance.json: null when absent, 'invalid' when unreadable. */
export function readProvenance(root: string, id: string): Provenance | null | 'invalid' {
  const r = readUnitRecord(root, id, PROVENANCE);
  if (r === null || r === 'invalid') return r;
  const files: Record<string, ProvenanceEntry> = {};
  const views: Record<string, ProvenanceView> = {};
  if (!isPlainObject(r['files']) || !isPlainObject(r['views'])) return 'invalid';
  for (const [k, e] of Object.entries(r['files'])) {
    if (!isPlainObject(e) || !isStr(e['sha256']) || !isStr(e['role']) || !isStr(e['view']) || !isStr(e['at'])) return 'invalid';
    files[k] = { sha256: e['sha256'], role: e['role'], model: isStr(e['model']) ? e['model'] : null, brief: isStr(e['brief']) ? e['brief'] : null, view: e['view'], at: e['at'] };
  }
  for (const [k, w] of Object.entries(r['views'])) {
    const f = isPlainObject(w) ? strRecord(w['files']) : null;
    if (!isPlainObject(w) || f === null || !isStr(w['role']) || !isStr(w['unit']) || !isStr(w['created'])) return 'invalid';
    views[k] = { role: w['role'], unit: w['unit'], created: w['created'], files: f };
  }
  return { files, views };
}

/** The files of a view that belong to the other side of the unit's split: for an implementing role its check files, for a check-writing role its implementation files. */
export function otherSide(root: string, unit: string, writes: Slot, files: Readonly<Record<string, string>>): string[] {
  const prefix = `gen/${unit}/`;
  return Object.keys(files)
    .filter((p) => p.startsWith(prefix) && slotOf(root, p.slice(prefix.length)) === (writes === 'impl' ? 'check' : 'impl'))
    .sort(cmp);
}

/** What the provenance record says of a unit's split (lock and status --json). */
export interface BlindSplit {
  /** Every implementation and check file covered by an entry with its hash, from a view holding none of the other side's files. */
  recorded: boolean;
  implFiles: number;
  checkFiles: number;
  /** Unit-relative files with no entry. */
  missing: string[];
  /** Files whose entry records another hash: changed since they were collected. */
  changed: string[];
  /** Files whose entry is not of a role that writes their slot, or whose view is absent or does not match its hash. */
  unproven: string[];
  /** Files collected from a view that held files of the other side: the role, and those files. */
  notBlind: { file: string; role: string; held: string[] }[];
  /** gen/<id>/provenance.json is unreadable. */
  invalid: boolean;
}

/** The blind split of unit `id` as its provenance record shows it. */
export function blindSplit(root: string, id: string): BlindSplit {
  const prov = readProvenance(root, id);
  const res: BlindSplit = { recorded: false, implFiles: 0, checkFiles: 0, missing: [], changed: [], unproven: [], notBlind: [], invalid: prov === 'invalid' };
  const p = prov === null || prov === 'invalid' ? { files: {}, views: {} } : prov;
  for (const [rel, abs] of [...unitFiles(root, id)].sort((a, b) => cmp(a[0], b[0]))) {
    const slot: Slot = isImplFile(rel) ? 'impl' : 'check';
    if (slot === 'impl') res.implFiles++;
    else res.checkFiles++;
    const e = p.files[rel];
    if (e === undefined) {
      res.missing.push(rel);
      continue;
    }
    if (e.sha256 !== sha256(fs.readFileSync(abs))) {
      res.changed.push(rel);
      continue;
    }
    const view = p.views[e.view];
    if (ROLES[e.role]?.writes !== slot || view === undefined || viewHash(view.files) !== e.view || view.unit !== id) {
      res.unproven.push(rel);
      continue;
    }
    const held = otherSide(root, id, slot, view.files);
    if (held.length > 0) res.notBlind.push({ file: rel, role: e.role, held });
  }
  res.recorded = !res.invalid && res.missing.length + res.changed.length + res.unproven.length + res.notBlind.length === 0 && res.implFiles + res.checkFiles > 0;
  return res;
}

const list = (xs: readonly string[], n = 6): string => `${xs.slice(0, n).join(', ')}${xs.length > n ? `, … (${xs.length} in all)` : ''}`;

/** What `lock` prints of the split: the line when it is recorded, else the warnings (never a refusal). */
export function blindSplitReport(root: string, id: string): { line: string | null; warnings: string[] } {
  const b = blindSplit(root, id);
  if (b.recorded) return { line: `blind split: recorded (${plural(b.implFiles, 'implementation file')}, ${plural(b.checkFiles, 'check file')}; no view held the other side's files)`, warnings: [] };
  const w: string[] = [];
  const head = 'blind split not recorded:';
  if (b.invalid) w.push(`${head} gen/${id}/${PROVENANCE} is unreadable`);
  if (b.missing.length > 0) w.push(`${head} no provenance for ${list(b.missing)} (made outside workspace and collect)`);
  if (b.changed.length > 0) w.push(`${head} changed since they were collected: ${list(b.changed)}`);
  if (b.unproven.length > 0) w.push(`${head} the provenance of ${list(b.unproven)} names a role that does not write them, or a view it does not hold`);
  for (const n of b.notBlind) w.push(`blind split: the view ${n.role} produced ${n.file} from was not blind: it held ${list(n.held, 4)}`);
  if (w.length === 0) w.push(`${head} gen/${id}/ has no implementation or check file`);
  return { line: null, warnings: w };
}

// ---------------------------------------------------------------------------
// The commands

interface Out {
  json: boolean;
  out: string[];
  err: string[];
}

const done = (o: Out, code: number): RunResult => ({ code, stdout: o.out.length > 0 ? o.out.join('\n') + '\n' : '', stderr: o.err.length > 0 ? o.err.join('\n') + '\n' : '' });

/** `workspace <role> <unit> --out <dir> [--holes <id,...>]` and `collect <role> <unit> --from <dir> [--model <id>] [--brief <file>]`. */
export function workspaceCommand(cmd: 'workspace' | 'collect', spec: Spec, args: string[], options: ReadonlyMap<string, string>, ctx: { json: boolean; cwd: string }): RunResult {
  const o: Out = { json: ctx.json, out: [], err: [] };
  const [role, unit, ...rest] = args;
  const usage = cmd === 'workspace' ? `usage: specgraph workspace <role> <unit> --out <dir> [--holes <id,...>]  (role: ${ROLE_NAMES})` : `usage: specgraph collect <role> <unit> --from <dir> [--model <id>] [--brief <file>]  (role: ${ROLE_NAMES})`;
  const dirOpt = options.get(cmd === 'workspace' ? '--out' : '--from');
  if (role === undefined || unit === undefined || rest.length > 0 || dirOpt === undefined || dirOpt === '') return { code: 2, stdout: '', stderr: `${usage}\n` };
  const v = ROLES[role];
  if (v === undefined) return { code: 2, stdout: '', stderr: `unknown role '${role}'\n${usage}\n` };
  const refuse = (why: string, lines: string[] = []): RunResult => ({ code: 1, stdout: '', stderr: [...lines, `refusing to ${cmd} ${role} ${unit}: ${why}`].join('\n') + '\n' });
  const node = spec.nodes.get(unit);
  if (node === undefined) return refuse(`no behaviour node '${unit}'`);
  if (spec.errors.length > 0) return refuse('the spec graph is invalid', spec.errors.map((e) => fmtIssue('error', e)));
  const dir = path.resolve(ctx.cwd, dirOpt);
  const root = path.resolve(spec.root);
  if (isInside(dir, root) || isInside(root, dir)) return refuse(`${dir} is inside the project or holds it; a workspace lives outside the project, so that nothing of the project is reachable through it`);
  // Paths given on the command line are relative to where it runs.
  const opts = new Map(options);
  const brief = options.get('--brief');
  if (brief !== undefined) opts.set('--brief', path.resolve(ctx.cwd, brief));
  return cmd === 'workspace' ? makeWorkspace(spec, role, unit, dir, opts, o, refuse) : collect(spec, role, unit, dir, opts, o, refuse);
}

function makeWorkspace(spec: Spec, role: string, unit: string, dir: string, options: ReadonlyMap<string, string>, o: Out, refuse: (why: string, lines?: string[]) => RunResult): RunResult {
  if (fs.existsSync(dir) && (!fs.statSync(dir).isDirectory() || fs.readdirSync(dir).length > 0)) return refuse(`${dir} exists and is not an empty directory`);
  const holesOpt = options.get('--holes');
  const holes = holesOpt === undefined ? undefined : holesOpt.split(',').map((x) => x.trim()).filter((x) => x !== '');
  if (holes !== undefined) {
    if (ROLES[role]?.holes !== true) return refuse('--holes is for the adjudication-review role');
    const unknown = holes.filter((h) => !spec.holes.has(h));
    if (unknown.length > 0) return refuse(`no hole record ${unknown.join(', ')}`);
  }
  const files = viewFiles(spec, role, unit, holes === undefined ? {} : { holes });
  fs.mkdirSync(dir, { recursive: true });
  for (const [rel, data] of files) {
    const p = path.join(dir, rel);
    fs.mkdirSync(path.dirname(p), { recursive: true });
    fs.writeFileSync(p, data);
  }
  // What the unit's target needs besides gen/ to run its checks (configuration files, links to installed packages).
  ownTarget(spec, unit).tree?.prepare(spec.root, dir);
  const held = treeFiles(dir);
  const view = viewHash(held);
  const created = new Date().toISOString();
  const target = unitTarget(spec, unit);
  fs.writeFileSync(path.join(dir, MANIFEST), JSON.stringify({ role, unit, target, created, view, files: held }, null, 2) + '\n');
  // The view's graph, as the tool will read it there.
  const ws = loadSpec(dir);
  const writes = ROLES[role]?.writes ?? null;
  const leak = writes === null ? [] : otherSide(spec.root, unit, writes, held);
  if (o.json) {
    o.out.push(JSON.stringify({ role, unit, target, dir, view, created, files: held, viewErrors: ws.errors }, null, 2));
    return done(o, 0);
  }
  const paths = Object.keys(held).sort(cmp);
  o.out.push(`workspace for ${role} of ${unit}: ${dir} (${plural(paths.length, 'file')}, view ${view.slice(0, 12)})`);
  for (const p of paths) o.out.push(`  ${p}`);
  o.out.push(writes === null ? `  ${role} writes nothing in the project; nothing is collected from this workspace` : `  writes: ${writes === 'impl' ? `gen/${unit}/ outside check/` : `gen/${unit}/check/`}; then: collect ${role} ${unit} --from ${dir}`);
  for (const e of ws.errors) o.err.push(`warning: in the view: ${fmtIssue('error', e)}`);
  if (leak.length > 0) o.err.push(`warning: the view holds files of the other side: ${list(leak)}`);
  return done(o, 0);
}

function collect(spec: Spec, role: string, unit: string, dir: string, options: ReadonlyMap<string, string>, o: Out, refuse: (why: string, lines?: string[]) => RunResult): RunResult {
  const v = ROLES[role];
  if (v === undefined || v.writes === null) return refuse(`${role} writes nothing in the project, so there is nothing to collect`);
  const writes = v.writes;
  const mp = path.join(dir, MANIFEST);
  if (!fs.existsSync(mp)) return refuse(`${dir} has no ${MANIFEST}: it was not made by workspace`);
  let m: unknown;
  try {
    m = JSON.parse(fs.readFileSync(mp, 'utf8'));
  } catch {
    m = null;
  }
  const mf = isPlainObject(m) ? strRecord(m['files']) : null;
  if (!isPlainObject(m) || mf === null || !isStr(m['created'])) return refuse(`${mp} is unreadable`);
  if (m['role'] !== role || m['unit'] !== unit) return refuse(`${dir} is the workspace of ${String(m['role'])} for ${String(m['unit'])}, not of ${role} for ${unit}`);
  const view = viewHash(mf);
  const briefOpt = options.get('--brief');
  if (briefOpt !== undefined && !fs.existsSync(path.resolve(spec.root, briefOpt))) return refuse(`no brief file ${briefOpt}`);
  // What changed in the workspace since it was made.
  const now = treeFiles(dir);
  const prefix = `gen/${unit}/`;
  const inSlot = (p: string): boolean => p.startsWith(prefix) && slotOf(spec.root, p.slice(prefix.length)) === writes;
  /** Written by the tool in the unit's directory (its records, a target's evidence): neither collected nor refused. */
  const toolWritten = (p: string): boolean => p.startsWith(prefix) && slotOf(spec.root, p.slice(prefix.length)) === null;
  const changes: string[] = [];
  for (const p of new Set([...Object.keys(mf), ...Object.keys(now)])) {
    const was = mf[p];
    const is = now[p];
    if (was === is || inSlot(p) || toolWritten(p)) continue;
    changes.push(`${p} (${was === undefined ? 'added' : is === undefined ? 'removed' : 'modified'})`);
  }
  if (changes.length > 0) {
    return refuse(`files outside what ${role} writes (${writes === 'impl' ? `gen/${unit}/ outside check/` : `gen/${unit}/check/`}) changed in the workspace; nothing was collected`, changes.sort(cmp).map((c) => `  ${c}`));
  }
  const slotNow = Object.keys(now).filter(inSlot).sort(cmp);
  const links = slotNow.filter((p) => fs.lstatSync(path.join(dir, p)).isSymbolicLink());
  if (links.length > 0) return refuse(`symbolic links in the workspace's ${writes === 'impl' ? 'implementation' : 'checks'}: ${links.join(', ')}`);
  // The project's slot becomes the workspace's.
  const root = spec.root;
  const unitDir = unitDirOf(root, unit);
  const before = [...unitFiles(root, unit).keys()].filter((rel) => (isImplFile(rel) ? 'impl' : 'check') === writes);
  const removed = before.filter((rel) => !slotNow.includes(prefix + rel)).sort(cmp);
  const produced = slotNow.filter((p) => mf[p] !== now[p]).map((p) => p.slice(prefix.length));
  const kept = slotNow.filter((p) => mf[p] === now[p]).map((p) => p.slice(prefix.length));
  fs.mkdirSync(unitDir, { recursive: true });
  for (const rel of removed) fs.rmSync(path.join(unitDir, rel), { force: true });
  for (const p of slotNow) {
    const to = path.join(root, p);
    fs.mkdirSync(path.dirname(to), { recursive: true });
    fs.copyFileSync(path.join(dir, p), to);
  }
  // The record: an entry for each file the role produced, the files it carried over keep theirs.
  const prev = readProvenance(root, unit);
  const prov: Provenance = prev === null || prev === 'invalid' ? { files: {}, views: {} } : prev;
  const at = new Date().toISOString();
  const brief = briefOpt === undefined ? null : sha256(fs.readFileSync(path.resolve(root, briefOpt)));
  const model = options.get('--model') ?? null;
  for (const rel of [...removed, ...produced]) Reflect.deleteProperty(prov.files, rel);
  for (const rel of Object.keys(prov.files)) if ((isImplFile(rel) ? 'impl' : 'check') === writes && !slotNow.includes(prefix + rel)) Reflect.deleteProperty(prov.files, rel);
  for (const rel of produced) prov.files[rel] = { sha256: now[prefix + rel] ?? '', role, model, brief, view, at };
  prov.views[view] = { role, unit, created: m['created'], files: mf };
  // Views no entry refers to any more go, except those of the other side (a workspace made, not yet collected).
  const used = new Set(Object.values(prov.files).map((e) => e.view));
  for (const [k, w] of Object.entries(prov.views)) if (!used.has(k) && ROLES[w.role]?.writes === writes) Reflect.deleteProperty(prov.views, k);
  const sorted: Provenance = {
    files: Object.fromEntries(Object.entries(prov.files).sort((x, y) => cmp(x[0], y[0]))),
    views: Object.fromEntries(Object.entries(prov.views).sort((x, y) => cmp(x[0], y[0]))),
  };
  fs.writeFileSync(path.join(unitDir, PROVENANCE), JSON.stringify(sorted, null, 2) + '\n');
  const leak = otherSide(root, unit, writes, mf);
  if (o.json) {
    o.out.push(JSON.stringify({ role, unit, from: dir, view, produced, kept, removed, model, brief, at, notBlind: leak }, null, 2));
    return done(o, 0);
  }
  const what = writes === 'impl' ? 'implementation file' : 'check file';
  o.out.push(`collected ${plural(produced.length, what)} of ${unit} from ${dir} (${role}): ${produced.join(', ') || 'none'}`);
  if (kept.length > 0) o.out.push(`  unchanged from the view, their provenance kept: ${list(kept)}`);
  if (removed.length > 0) o.out.push(`  removed from gen/${unit}/: ${removed.join(', ')}`);
  o.out.push(`  recorded in gen/${unit}/${PROVENANCE}: view ${view.slice(0, 12)}, model ${model ?? '(not given)'}, brief ${brief === null ? '(not given)' : brief.slice(0, 12)}`);
  if (leak.length > 0) o.err.push(`warning: the view this was produced from held files of the other side: ${list(leak)}`);
  return done(o, 0);
}
