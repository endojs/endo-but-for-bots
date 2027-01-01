// compare — the previous generation of a unit against the new one: the `compare` command of
// specgraph.
//
// The OLD generation is the unit's files as committed at a git ref (default HEAD); the NEW one
// is the working tree. Both run against the working tree's versions of the units they depend
// on. Three cross-checks show whether the difference in behaviour is exactly the difference in
// the spec: A runs the comparison cases of the new generation (the target's comparison
// capability: its cases file) against both and compares canonical outcomes; B runs
// the old checks on the new code; C runs the new checks on the old code.
// The evidence goes to gen/<unit>/compare.json. Agents keep the judgment: every unexplained
// difference and every B or C finding is ruled on as a hole.
//
// The cases run in a process of the target's, where the
// canonical serialisation of outcomes lives.

import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import {
  type CommandContext,
  type FailingTest,
  type RunResult,
  TEST_TIMEOUT_MS,
  isUnitRecord,
  ownTarget,
  cmp,
  copyUnitTree,
  filesHash,
  firstLine,
  fmtIssue,
  git,
  gitBlobs,
  isImplFile,
  isPlainObject,
  loadSpec,
  plural,
  relTo,
  runSupervisedAsync,
  unitDirOf,
} from './specgraph.ts';

/** What the comparison runs write (see the target's comparison capability). */
interface CaseResult {
  name: string;
  ids: string[];
  out: unknown;
}

interface BenchResult {
  name: string;
  sizes: number[];
  /** CPU time per size in microseconds, min of 5 runs after a warm-up; null where the run threw. */
  cpuUs: (number | null)[];
}

// ---------------------------------------------------------------------------
// Old generation from git

interface OldGeneration {
  commit: string;
  /** Unit-relative path → content; the records excluded. */
  impl: Map<string, Buffer>;
  check: Map<string, Buffer>;
  lock: unknown;
}

function oldGeneration(root: string, unit: string, ref: string): OldGeneration | { error: string } | 'none' {
  const top = git(['rev-parse', '--show-toplevel'], root);
  if (!top.ok) return { error: `${root} is not inside a git repository (compare reads the old generation from git)` };
  const commit = git(['rev-parse', '--verify', '--quiet', `${ref}^{commit}`], root);
  if (!commit.ok || commit.out === '') return { error: `'${ref}' is not a commit in the repository` };
  const rel = relTo(fs.realpathSync(top.out), fs.realpathSync(unitDirOf(root, unit)));
  const ls = git(['ls-tree', '-r', '--full-tree', commit.out, '--', `${rel}/`], root);
  if (!ls.ok) return { error: `git ls-tree failed: ${ls.out}` };
  const entries: { file: string; id: string }[] = [];
  for (const line of ls.out.split('\n')) {
    const m = /^\d+ blob ([0-9a-f]+)\t(.*)$/.exec(line);
    if (m) entries.push({ id: m[1] ?? '', file: (m[2] ?? '').slice(rel.length + 1) });
  }
  const blobs = gitBlobs(root, [...new Set(entries.map((e) => e.id))]);
  if (typeof blobs === 'string') return { error: blobs };
  const impl = new Map<string, Buffer>();
  const check = new Map<string, Buffer>();
  let lock: unknown = null;
  for (const e of entries) {
    const data = blobs.get(e.id) ?? Buffer.alloc(0);
    if (e.file === 'lock.json') {
      try {
        lock = JSON.parse(data.toString('utf8'));
      } catch {
        lock = null;
      }
    }
    if (isUnitRecord(root, e.file)) continue;
    (isImplFile(e.file) ? impl : check).set(e.file, data);
  }
  if (impl.size === 0) return 'none';
  return { commit: commit.out, impl, check, lock };
}

// ---------------------------------------------------------------------------
// The command

/** gen/<unit>/compare.json. */
export interface CompareRecord {
  oldRef: string;
  oldCommit: string;
  nodeHash: string;
  /** The hash of the new implementation files (`lock` looks for a record of the implementation as it stands). */
  implHash: string;
  changed: string[];
  /** The old generation's lock had no per-requirement hashes: every requirement counts as possibly changed. */
  allChanged: boolean;
  a: {
    /** Why cross-check A did not run; '' when it ran. */
    skipped: string;
    cases: number;
    same: number;
    explainedTotal: number;
    unexplainedTotal: number;
    explained: string[];
    unexplained: { name: string; ids: string[]; old: unknown; new: unknown }[];
  };
  b: { expected: FailingTest[]; findings: FailingTest[] };
  c: { expected: FailingTest[]; findings: FailingTest[] };
  bench: { name: string; sizes: number[]; oldCpuUs: (number | null)[]; newCpuUs: (number | null)[]; ratio: number | null; slowdown: boolean }[];
  verdict: 'clean' | 'differences to rule on';
}

const LIST_MAX = 50;

const USAGE = 'usage: specgraph compare <unit> [--ref <ref>] [--cases <n>] [--seed <s>]';

interface CompareArgs {
  unit: string;
  ref: string;
  cases: number;
  seed: number;
}

function parseArgs(argv: string[]): CompareArgs | string {
  const a: CompareArgs = { unit: '', ref: 'HEAD', cases: 2000, seed: 1 };
  const pos: string[] = [];
  for (let i = 0; i < argv.length; i++) {
    const raw = argv[i] ?? '';
    if (!raw.startsWith('--')) {
      pos.push(raw);
      continue;
    }
    const eq = raw.indexOf('=');
    const name = eq > 0 ? raw.slice(0, eq) : raw;
    const v = eq > 0 ? raw.slice(eq + 1) : argv[++i];
    if (name === '--ref') {
      if (v === undefined || v === '') return '--ref needs a git ref';
      a.ref = v;
    } else if (name === '--cases' || name === '--seed') {
      if (v === undefined || !/^-?\d+$/.test(v) || (name === '--cases' && Number(v) < 1)) return `${name} needs an integer${name === '--cases' ? ' >= 1' : ''}`;
      if (name === '--cases') a.cases = Number(v);
      else a.seed = Number(v);
    } else return `unknown option ${name} for 'compare'`;
  }
  if (pos.length !== 1 || pos[0] === undefined) return 'compare takes exactly one unit';
  a.unit = pos[0];
  return a;
}

/** Options for tests: a short run timeout and where the temporary trees go. */
export interface CompareOptions {
  timeoutMs?: number;
  workDir?: string;
}

const jsonOf = (v: unknown): string => firstLine(JSON.stringify(v), 200);

export async function compareCommand(ctx: CommandContext, extra: Record<string, unknown> = {}): Promise<RunResult> {
  const timeoutMs = typeof extra['timeoutMs'] === 'number' ? extra['timeoutMs'] : TEST_TIMEOUT_MS;
  const workDir = typeof extra['workDir'] === 'string' ? extra['workDir'] : os.tmpdir();
  const out: string[] = [];
  const err: string[] = [];
  const done = (code: number): RunResult => ({ code, stdout: out.length ? out.join('\n') + '\n' : '', stderr: err.length ? err.join('\n') + '\n' : '' });
  const parsed = parseArgs(ctx.args);
  if (typeof parsed === 'string') return { code: 2, stdout: '', stderr: `${parsed}\n${USAGE}\n` };
  const { unit, ref } = parsed;
  const { root } = ctx;
  const fail = (why: string): RunResult => {
    err.push(`compare ${unit}: ${why}`);
    return done(1);
  };
  const spec = loadSpec(root);
  const node = spec.nodes.get(unit);
  if (!node) return fail(`no behaviour node '${unit}'`);
  if (!fs.existsSync(unitDirOf(root, unit))) return fail(`gen/${unit}/ does not exist`);
  if (spec.errors.length > 0) {
    err.push(...spec.errors.map((e) => fmtIssue('error', e)));
    return fail('the spec graph is invalid');
  }
  const target = ownTarget(spec, unit);
  if (target.tree === undefined) return { code: 2, stdout: '', stderr: `compare ${unit}: compare is not yet supported for target ${target.name}\n` };
  const tree = target.tree;
  const old = oldGeneration(root, unit, ref);
  if (old === 'none') {
    const msg = `compare ${unit}: gen/${unit}/ has no implementation at ${ref}: this is the first generation, there is nothing to compare`;
    if (ctx.json) out.push(JSON.stringify({ unit, oldRef: ref, firstGeneration: true }, null, 2));
    else out.push(msg);
    return done(0);
  }
  if ('error' in old) return fail(old.error);

  // Changed requirements: the old generation's lock against the current node.
  const nowReqs = node.requirementHashes;
  const oldReqs = isPlainObject(old.lock) && isPlainObject(old.lock['requirements']) ? old.lock['requirements'] : null;
  const allChanged = oldReqs === null;
  const changed = allChanged
    ? Object.keys(nowReqs).sort(cmp)
    : [...new Set([...Object.keys(nowReqs).filter((id) => oldReqs[id] !== nowReqs[id]), ...Object.keys(oldReqs).filter((id) => nowReqs[id] === undefined)])].sort(cmp);
  const changedSet = new Set(changed);
  const expectedOf = (f: FailingTest): boolean => f.ids.some((x) => changedSet.has(x));

  const base = fs.mkdtempSync(path.join(workDir, 'specgraph-compare-'));
  try {
    const wsNew = path.join(base, 'new');
    const wsB = path.join(base, 'old-checks-new-code');
    const wsC = path.join(base, 'new-checks-old-code');
    copyUnitTree(spec, unit, wsNew);
    copyUnitTree(spec, unit, wsB, { check: old.check });
    copyUnitTree(spec, unit, wsC, { impl: old.impl });
    const cmp_ = target.comparison;
    const hasCompare = cmp_ !== undefined && fs.existsSync(path.join(wsNew, 'gen', unit, cmp_.casesFile));
    const runRunner = async (ws: string, mode: 'cases' | 'bench', label: string): Promise<{ value: Record<string, unknown> } | { error: string }> => {
      const outFile = path.join(base, `${label}-${mode}.json`);
      const job = mode === 'cases' ? cmp_?.cases(ws, unit, parsed.seed, parsed.cases, outFile) : cmp_?.bench?.(ws, unit, parsed.seed, parsed.cases, outFile);
      if (job === undefined) return { value: { bench: null } };
      const r = await runSupervisedAsync(ws, job.args, timeoutMs);
      if (r.status === 124) return { error: `the ${label} generation's run timed out after ${Math.round(timeoutMs / 1000)} s (its process group was killed)` };
      let v: unknown = null;
      try {
        v = JSON.parse(fs.readFileSync(outFile, 'utf8'));
      } catch {
        v = null;
      }
      if (isPlainObject(v) && typeof v['error'] === 'string') return { error: `the ${label} generation: ${v['error']}` };
      if (r.status !== 0 || !isPlainObject(v)) return { error: `the ${label} generation's run failed (exit ${r.status ?? 'none'}): ${firstLine(r.output.trim().split('\n').slice(-3).join(' '), 300)}` };
      return { value: v };
    };

    // A — behaviour.
    const a: CompareRecord['a'] = { skipped: '', cases: 0, same: 0, explainedTotal: 0, unexplainedTotal: 0, explained: [], unexplained: [] };
    if (cmp_ === undefined) a.skipped = `target ${target.name} has no comparison cases: cross-check A and the bench were skipped`;
    else if (!hasCompare) a.skipped = `no gen/${unit}/${cmp_.casesFile} (the check writer provides it): cross-check A and the bench were skipped`;
    else {
      ctx.progress(`compare ${unit}: cross-check A, ${parsed.cases} cases against each generation`);
      const [ro, rn] = await Promise.all([runRunner(wsC, 'cases', 'old'), runRunner(wsNew, 'cases', 'new')]);
      for (const r of [ro, rn]) if ('error' in r) return fail(`cross-check A could not run: ${r.error}`);
      const list = (r: typeof ro): CaseResult[] => {
        const cs = 'value' in r ? r.value['cases'] : null;
        return Array.isArray(cs) ? cs.filter(isPlainObject).map((c) => ({ name: String(c['name']), ids: Array.isArray(c['ids']) ? c['ids'].map(String) : [], out: c['out'] })) : [];
      };
      const oc = list(ro);
      const nc = list(rn);
      if (oc.length !== nc.length || oc.some((c, i) => c.name !== nc[i]?.name)) {
        const i = oc.findIndex((c, k) => c.name !== nc[k]?.name);
        return fail(`${cmp_?.casesFile ?? ''} produced different cases for the two generations (${i < 0 ? `${oc.length} versus ${nc.length} cases` : `case ${i + 1}: '${oc[i]?.name ?? ''}' versus '${nc[i]?.name ?? ''}'`}): cases(seed, count) must depend on its arguments only`);
      }
      a.cases = nc.length;
      for (const [i, n] of nc.entries()) {
        const o = oc[i];
        if (o === undefined) continue;
        if (JSON.stringify(o.out) === JSON.stringify(n.out)) {
          a.same++;
          continue;
        }
        if (n.ids.some((x) => changedSet.has(x))) {
          a.explainedTotal++;
          if (a.explained.length < LIST_MAX) a.explained.push(n.name);
        } else {
          a.unexplainedTotal++;
          if (a.unexplained.length < LIST_MAX) a.unexplained.push({ name: n.name, ids: n.ids, old: o.out, new: n.out });
        }
      }
    }

    // B and C — each generation's checks on the other's code.
    ctx.progress(`compare ${unit}: cross-checks B and C (old checks on new code, new checks on old code)`);
    const crossRun = async (ws: string): Promise<{ expected: FailingTest[]; findings: FailingTest[] }> => {
      const found = tree.checks(ws, unit);
      if ('error' in found) return { expected: [], findings: [] };
      const r = await tree.run(ws, found.files, timeoutMs);
      const failing: FailingTest[] = r.status === 'pass' ? [] : r.failing.map(({ name, file, ids }) => ({ name, file, ids }));
      if (r.status === 'timeout') failing.push({ name: `(the test run timed out after ${Math.round(timeoutMs / 1000)} s)`, file: '', ids: [] });
      else if (r.status !== 'pass' && failing.length === 0) failing.push({ name: `(the test run failed without a failing test, exit ${r.exit ?? 'none'})`, file: '', ids: [] });
      return { expected: failing.filter(expectedOf), findings: failing.filter((f) => !expectedOf(f)) };
    };
    const [b, c] = await Promise.all([crossRun(wsB), crossRun(wsC)]);

    // Bench, old then new, alone.
    const bench: CompareRecord['bench'] = [];
    const benchNotes: string[] = [];
    if (hasCompare) {
      ctx.progress(`compare ${unit}: bench`);
      const bo = await runRunner(wsC, 'bench', 'old');
      const bn = 'error' in bo ? bo : await runRunner(wsNew, 'bench', 'new');
      if ('error' in bo || 'error' in bn) benchNotes.push(`bench not run: ${'error' in bo ? bo.error : 'error' in bn ? bn.error : ''}`);
      else {
        const items = (r: { value: Record<string, unknown> }): BenchResult[] => {
          const xs = r.value['bench'];
          return Array.isArray(xs) ? xs.filter(isPlainObject).map((x) => ({ name: String(x['name']), sizes: Array.isArray(x['sizes']) ? x['sizes'].map(Number) : [], cpuUs: Array.isArray(x['cpuUs']) ? x['cpuUs'].map((t) => (typeof t === 'number' ? t : null)) : [] })) : [];
        };
        const olds = items(bo);
        for (const nb of items(bn)) {
          const ob = olds.find((x) => x.name === nb.name);
          const oLast = ob?.cpuUs[ob.cpuUs.length - 1] ?? null;
          const nLast = nb.cpuUs[nb.cpuUs.length - 1] ?? null;
          const ratio = oLast !== null && nLast !== null ? nLast / Math.max(oLast, 1) : null;
          bench.push({ name: nb.name, sizes: nb.sizes, oldCpuUs: ob?.cpuUs ?? [], newCpuUs: nb.cpuUs, ratio, slowdown: ratio !== null && ratio > 2 });
        }
      }
    }

    const clean = a.unexplainedTotal === 0 && b.findings.length === 0 && c.findings.length === 0;
    const rec: CompareRecord = {
      oldRef: ref,
      oldCommit: old.commit,
      nodeHash: node.hash,
      implHash: filesHash(root, unit, 'impl'),
      changed,
      allChanged,
      a,
      b,
      c,
      bench,
      verdict: clean ? 'clean' : 'differences to rule on',
    };
    fs.writeFileSync(path.join(unitDirOf(root, unit), 'compare.json'), JSON.stringify(rec, null, 2) + '\n');
    if (ctx.json) {
      out.push(JSON.stringify(rec, null, 2));
      return done(clean ? 0 : 1);
    }
    out.push(`compare ${unit}: the generation at ${ref} (${old.commit.slice(0, 12)}) versus the working tree`);
    out.push(allChanged
      ? `changed requirements: all ${changed.length} count as possibly changed (the old generation's lock has no per-requirement hashes)`
      : `changed requirements: ${changed.length > 0 ? changed.join(', ') : '(none)'}`);
    if (a.skipped !== '') out.push(`A. behaviour: skipped — ${a.skipped}`);
    else {
      out.push(`A. behaviour: ${plural(a.cases, 'case')}, ${a.same} same, ${a.explainedTotal} explained, ${a.unexplainedTotal} unexplained`);
      for (const u of a.unexplained.slice(0, 10)) {
        out.push(`  UNEXPLAINED  ${u.name}  [${u.ids.join(', ')}]`);
        out.push(`    old: ${jsonOf(u.old)}`);
        out.push(`    new: ${jsonOf(u.new)}`);
      }
      if (a.unexplainedTotal > 10) out.push(`  ... ${a.unexplainedTotal - 10} more unexplained (compare.json lists up to ${LIST_MAX})`);
      for (const e of a.explained.slice(0, 10)) out.push(`  explained    ${e}`);
      if (a.explainedTotal > 10) out.push(`  ... ${a.explainedTotal - 10} more explained`);
    }
    for (const [label, what, finding, x] of [
      ['B', 'old checks on new code', 'cites only unchanged requirements: the new code broke something that was pinned', b],
      ['C', 'new checks on old code', 'cites only unchanged requirements: the new suite asserts something the spec did not promise, or the old code had a fault nobody caught', c],
    ] as const) {
      out.push(`${label}. ${what}: ${plural(x.expected.length, 'expected failure')}, ${plural(x.findings.length, 'finding')}`);
      for (const f of x.findings) out.push(`  FINDING   ${f.name}${f.file !== '' ? `  (${f.file})` : ''} — ${finding}`);
      for (const f of x.expected) out.push(`  expected  ${f.name}${f.file !== '' ? `  (${f.file})` : ''}`);
    }
    for (const bb of bench) {
      const last = bb.sizes[bb.sizes.length - 1];
      out.push(`bench ${bb.name}: at n = ${last ?? '?'}, old ${bb.oldCpuUs[bb.oldCpuUs.length - 1] ?? '-'} µs, new ${bb.newCpuUs[bb.newCpuUs.length - 1] ?? '-'} µs CPU${bb.ratio !== null ? ` (× ${bb.ratio.toFixed(2)})` : ''}`);
      if (bb.slowdown) out.push(`  note: slowdown — the new generation takes ${bb.ratio?.toFixed(1) ?? '?'}× the CPU time of the old at the largest size (reported, never a failure)`);
    }
    out.push(...benchNotes.map((n) => `note: ${n}`));
    out.push(`wrote gen/${unit}/compare.json`);
    if (clean) out.push('verdict: clean — the behaviour differs only where the spec changed');
    else {
      out.push(`verdict: differences to rule on — ${a.unexplainedTotal} unexplained, ${plural(b.findings.length, 'B finding')}, ${plural(c.findings.length, 'C finding')}: record each as a hole (pin the behaviour with a requirement and a vector, or declare it outside the contract)`);
    }
    return done(clean ? 0 : 1);
  } finally {
    fs.rmSync(base, { recursive: true, force: true });
  }
}
