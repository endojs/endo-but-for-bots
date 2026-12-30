// A toy target: units whose implementation is plain text. It is the worked example of
// WRITING-TARGETS.md and the target the tool's own tests drive the core with, so it is small
// on purpose, and it imports nothing of the tool at run time: only types, and the services
// the core lends it through `host`.
//
// A unit of this target:
//   - implementation: the `*.txt` files of gen/<id>/ outside check/;
//   - implementation citations: a line `req: ID, ID` (anywhere in an implementation file), and
//     the none-citation `req-none: ID — why`, which counts only in `main.txt`;
//   - checks: the `check/*.checks` files, one check per line:
//       ID[, ID]: contains <text>     passes when some implementation line contains <text>
//       ID[, ID]: lacks <text>        passes when no implementation line contains <text>
//       ID[, ID]: has <text>          passes when some implementation line is <text>
//       ID[, ID]: agrees <text>       passes when at least two implementation lines start with
//                                     <text> and they are all the same line (a unit restating
//                                     what it uses of a dependency agrees with it)
//       skip ID[, ID]: <anything>     skipped
//       stop                          the checks after it never run (they are `not-run`)
//     blank lines and lines starting with `#` are ignored; any other line is a check that
//     errors (a malformed line, or an unknown verb). The implementation a check reads is the
//     unit's and that of the units it depends on (what its own text may use); citation lines are
//     not part of it, so a check never passes because of a citation.
//   - its constraint library (constraints/text.md): TXT-1, every implementation line is at
//     most 80 characters long.
//
// Capabilities: `tree` (a copy of the project needs nothing besides gen/), `mutation` (one
// operator, `drop`: delete one implementation line), in-place units (a node's `code:` names its
// `*.txt` files where they are, `checks:` its `*.checks` files; a none-citation counts in any of
// its code files), no `comparison`, no contract (the contract is prose), no node keys, no commands.

import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import type {
  CheckResult,
  ChecksRun,
  Citation,
  FileAnalysis,
  Finding,
  Host,
  MutantEdit,
  Target,
  TargetFactory,
  TargetFindings,
  TreeRun,
  UnitView,
} from '../../tools/target-api.ts';

/** The checker, run in a process of its own under the host's supervisor. */
const RUNNER = path.join(path.dirname(fileURLToPath(import.meta.url)), 'run.ts');

/** The longest implementation line TXT-1 allows. */
const MAX_LINE = 80;

const sortedIds = (ids: Iterable<string>): string[] => [...new Set(ids)].sort();

/**
 * The unit's files this target reads, each with whether it is a check and whether a none-citation
 * counts in it: gen/<id>/'s `*.txt` outside check/ (main.txt the place of none-citations) and
 * check/*.checks; for an in-place unit, the `*.txt` files of its code (a none-citation counts in
 * any) and the `*.checks` files of its checks.
 */
function filesOf(host: Host, unit: UnitView): { abs: string; inCheck: boolean; noneHere: boolean }[] {
  const ip = unit.node?.inPlace ?? null;
  if (ip !== null) {
    return [
      ...ip.code.filter((rel) => rel.endsWith('.txt')).map((rel) => ({ abs: path.resolve(unit.root, rel), inCheck: false, noneHere: true })),
      ...ip.checks.filter((rel) => rel.endsWith('.checks')).map((rel) => ({ abs: path.resolve(unit.root, rel), inCheck: true, noneHere: false })),
    ];
  }
  const out: { abs: string; inCheck: boolean; noneHere: boolean }[] = [];
  for (const [rel, abs] of host.unitFiles(unit.root, unit.id)) {
    const inCheck = rel.startsWith('check/');
    if (inCheck ? rel.endsWith('.checks') : rel.endsWith('.txt')) out.push({ abs, inCheck, noneHere: rel === 'main.txt' });
  }
  return out;
}

/** Read a unit's files the way this target reads them: citations, and the per-file findings. */
function analyzeUnit(host: Host, unit: UnitView): FileAnalysis[] {
  const idList = new RegExp(`^(${host.ID_SOURCE}(?:\\s*,\\s*${host.ID_SOURCE})*)\\s*:(.*)$`);
  const out: FileAnalysis[] = [];
  for (const { abs, inCheck, noneHere } of filesOf(host, unit)) {
    const fa: FileAnalysis = { abs, rel: host.relTo(unit.root, abs), inCheck, isTest: inCheck, imports: [], findings: [], citations: [], warnings: [] };
    const lines = fs.readFileSync(abs, 'utf8').split('\n');
    lines.forEach((text, i) => {
      const line = i + 1;
      const t = text.trim();
      if (inCheck) {
        const skip = /^skip\s+(.*)$/.exec(t);
        const m = idList.exec(skip ? (skip[1] ?? '') : t);
        if (m) fa.citations.push({ kind: skip ? 'skipped-test' : 'test', ids: host.parseIdList(m[1] ?? '').ids, line, name: t, note: '' });
        return;
      }
      const none = /^req-none:\s*(.*)$/.exec(t);
      const req = none ? null : /^req:\s*(.*)$/.exec(t);
      const body = none?.[1] ?? req?.[1];
      if (body === undefined) return;
      const { ids, rest } = host.parseIdList(body);
      if (ids.length === 0) {
        fa.findings.push({ req: 'TRACE-3', line, message: `malformed ${none ? 'req-none:' : 'req:'} line: ${t}` });
        return;
      }
      const c: Citation = { kind: none ? 'req-none' : 'req', ids, line, name: '', note: rest.replace(/^[—-]\s*/, '') };
      // A none-citation counts only in main.txt (elsewhere it is a TRACE-2 finding); in an in-place unit, in any code file.
      if (none && !noneHere) c.counts = false;
      fa.citations.push(c);
    });
    out.push(fa);
  }
  return out.sort((a, b) => host.cmp(a.rel, b.rel));
}

/** TXT-1 and the citation placement rule, per unit. */
function findingsOf(host: Host, unit: UnitView): TargetFindings {
  const byRequirement = new Map<string, Finding[]>();
  const add = (req: string, f: Finding): void => {
    byRequirement.set(req, [...(byRequirement.get(req) ?? []), f]);
  };
  for (const fa of unit.analyses ?? analyzeUnit(host, unit)) {
    for (const f of fa.findings) add(f.req, { file: fa.rel, line: f.line, message: f.message });
    for (const c of fa.citations) if (c.kind === 'req-none' && c.counts === false) add('TRACE-2', { file: fa.rel, line: c.line, message: 'req-none: counts only in main.txt' });
    if (fa.inCheck) continue;
    fs.readFileSync(fa.abs, 'utf8').split('\n').forEach((text, i) => {
      if (text.length > MAX_LINE) add('TXT-1', { file: fa.rel, line: i + 1, message: `line is ${text.length} characters (at most ${MAX_LINE})` });
    });
  }
  return { byRequirement, warnings: [] };
}

/** What run.ts prints: one result per check it reached. */
function parseRun(output: string): CheckResult[] | null {
  const line = output.split('\n').find((l) => l.startsWith('{"results":'));
  if (line === undefined) return null;
  try {
    const v: unknown = JSON.parse(line);
    return typeof v === 'object' && v !== null && 'results' in v && Array.isArray(v.results) ? (v.results as CheckResult[]) : null; // narrow: run.ts writes this shape
  } catch {
    return null;
  }
}

/** The runner's arguments for the implementation of unit `id`: `--impl` of an in-place unit's `*.txt` files, else its directory (or `--with` it). */
function implArgs(unit: UnitView, id: string, own: boolean): string[] {
  const ip = unit.spec.nodes.get(id)?.inPlace ?? null;
  if (ip !== null) return ip.code.filter((rel) => rel.endsWith('.txt')).flatMap((rel) => ['--impl', rel]);
  return own ? [path.join('gen', id)] : ['--with', path.join('gen', id)];
}

/** The units `unit` depends on, transitively (their text is what its own may use). */
function dependencies(unit: UnitView): string[] {
  const out = new Set<string>();
  const walk = (id: string): void => {
    for (const d of unit.spec.nodes.get(id)?.depends ?? []) if (!out.has(d)) {
      out.add(d);
      walk(d);
    }
  };
  walk(unit.id);
  return [...out].sort();
}

/** The unit's check files, relative to `root`. */
function checkFiles(host: Host, root: string, id: string): string[] {
  return [...host.unitFiles(root, id)].filter(([rel]) => rel.startsWith('check/') && rel.endsWith('.checks')).map(([, abs]) => host.relTo(root, abs)).sort(host.cmp);
}

function runChecks(host: Host, unit: UnitView, timeoutMs?: number): ChecksRun {
  const ip = unit.node?.inPlace ?? null;
  // An in-place unit's checks are the *.checks files its node names, run from the spec root.
  const files = ip !== null ? ip.checks.filter((rel) => rel.endsWith('.checks')) : checkFiles(host, unit.root, unit.id);
  const none = { results: [], ok: false, files, counts: { tests: 0, pass: 0, fail: 0 }, output: '', failed: [] };
  const missing = ip !== null ? "no *.checks file among the unit's checks" : 'no check/*.checks files';
  if (files.length === 0) return { ...none, stopped: missing, message: missing };
  const deps = dependencies(unit).flatMap((d) => implArgs(unit, d, false));
  const r = host.runSupervised(unit.root, [RUNNER, ...implArgs(unit, unit.id, true), ...deps, ...files], timeoutMs);
  const results = parseRun(r.output);
  if (r.error !== '' || r.status === 124 || results === null) {
    const message = r.status === 124 ? 'timed out' : `could not run the checks: ${r.error || r.output.trim().split('\n').pop() || `exit ${String(r.status)}`}`;
    return { ...none, stopped: message, message, output: r.output };
  }
  // A declared check (a check citation) that reported nothing never ran.
  const reported = new Set(results.map((x) => `${x.file}\0${x.name}`));
  for (const fa of analyzeUnit(host, unit)) {
    for (const c of fa.citations) if (c.kind === 'test' && !reported.has(`${fa.rel}\0${c.name}`)) results.push({ name: c.name, file: fa.rel, ids: sortedIds(c.ids), outcome: 'not-run', error: '' });
  }
  const pass = results.filter((x) => x.outcome === 'pass').length;
  const fail = results.filter((x) => x.outcome === 'assertion' || x.outcome === 'errored').length;
  const notRun = results.filter((x) => x.outcome === 'not-run').length;
  const ran = results.filter((x) => x.outcome !== 'not-run').length;
  return {
    results,
    ok: r.status === 0,
    stopped: null,
    message: `${pass}/${ran} passed, ${fail} failed${notRun > 0 ? `; ${notRun} declared ${notRun === 1 ? 'check' : 'checks'} never ran` : ''}`,
    files,
    counts: { tests: ran, pass, fail },
    output: r.output,
    failed: results.filter((x) => x.outcome !== 'pass' && x.outcome !== 'skipped').map((x) => `${x.outcome} ${x.file}: ${x.name}`),
  };
}

/** The `drop` mutants of the unit's implementation files: each line that is neither blank nor a citation, deleted. */
function mutantsOf(host: Host, sources: Map<string, string>): MutantEdit[] {
  const out: MutantEdit[] = [];
  for (const [file, text] of sources) {
    let start = 0;
    text.split('\n').forEach((line, i) => {
      const end = start + line.length + 1;
      const t = line.trim();
      if (t !== '' && !/^req(-none)?:/.test(t) && end <= text.length) {
        out.push({ id: `drop-${host.sha256(`${file}\0${start}\0${end}`).slice(0, 8)}`, file, line: i + 1, op: 'drop', start, end, original: text.slice(start, end), replacement: '', note: '', problem: '' });
      }
      start = end;
    });
  }
  return out;
}

const factory: TargetFactory = (host, name): Target => ({
  api: 1,
  name,
  description: 'plain text units, checked line by line (the worked example of a target)',
  runner: 'text-checks',
  evidenceDirs: [],
  constraintLibrary: 'constraints',
  inPlace: true,
  mechanised: {
    'TRACE-1': 'check lines',
    'TRACE-2': 'req: and req-none: lines',
    'TRACE-3': 'cited IDs exist',
    'TXT-1': 'line lengths of the implementation',
  },
  analyze: (unit) => analyzeUnit(host, unit),
  citationForms: {
    cites: { req: 'req:', 'req-none': 'req-none:', test: 'check line', 'skipped-test': 'check line', suite: 'check line' },
    missingCheck: 'no check line in gen/{unit}/check/ cites {id}',
    missingImpl: 'no req: {id} in gen/{unit}/ (outside check/) and no req-none: in main.txt',
  },
  findings: (units) => new Map(units.map((u) => [u.id, findingsOf(host, u)])),
  runChecks: (unit, opts) => runChecks(host, unit, opts?.timeoutMs),
  tree: {
    prepare: () => undefined,
    checks(treeRoot, unit) {
      const files = checkFiles(host, treeRoot, unit);
      return files.length > 0 ? { files } : { error: `gen/${unit}/check/ has no *.checks files` };
    },
    async run(treeRoot, files, timeoutMs): Promise<TreeRun> {
      const unitDir = (files[0] ?? '').split('/').slice(0, 2).join('/');
      // A copy of the project holds the unit and the units it depends on: the others are those.
      const others = fs.readdirSync(path.join(treeRoot, 'gen')).filter((d) => `gen/${d}` !== unitDir).sort().flatMap((d) => ['--with', `gen/${d}`]);
      const r = await host.runSupervisedAsync(treeRoot, [RUNNER, unitDir, ...others, ...files], timeoutMs);
      if (r.status === 124) return { status: 'timeout', exit: null, ms: r.ms, failing: [], suspect: false };
      const results = parseRun(r.output);
      const failing = (results ?? []).filter((x) => x.outcome === 'assertion' || x.outcome === 'errored').sort((a, b) => host.cmp(a.file, b.file) || host.cmp(a.name, b.name));
      const status = results !== null && failing.length === 0 && r.status === 0 ? 'pass' : 'fail';
      return { status, exit: r.status, ms: r.ms, failing, suspect: status === 'fail' && failing.length === 0 };
    },
    runHint: (dir, unit) => `run the unit's checks against it: cd ${dir} && node ${RUNNER} gen/${unit} gen/${unit}/check/*.checks`,
  },
  mutation: {
    operators: ['drop'],
    sourceFile: 'an implementation .txt file',
    sources: (root, unit) => new Map([...host.unitFiles(root, unit)].filter(([rel]) => !rel.startsWith('check/') && rel.endsWith('.txt')).sort((a, b) => host.cmp(a[0], b[0])).map(([rel, abs]) => [rel, fs.readFileSync(abs, 'utf8')])),
    mutants: (sources) => mutantsOf(host, sources),
    problem: () => '',
  },
});

export default factory;
