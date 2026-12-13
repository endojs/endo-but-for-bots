import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

import type {
  BehaviourNode, CheckResult, ChecksRun, FileAnalysis, Host, MutantEdit, Spec, TargetFactory, UnitView,
} from '../../.specgraph/workflow/tools/target-api.ts';

import { expectedManifest, manifestMatches, manifestTemplate, unitId } from './profile.ts';
import { retainedStatus, retainedTraceFile, retainedTraceNotes } from './retained.ts';

const directory = dirname(fileURLToPath(import.meta.url));
const runner = join(directory, 'runner.ts');
const compiler = '1.91.1';
const checkFile = 'check/checks.rs';
const adversaryFile = /^check\/adv-[a-z0-9][a-z0-9_-]*\.rs$/;
const isCheckFile = (path: string) => path === checkFile || adversaryFile.test(path);

type CheckGroup = { path: string; names: string[] };
const stamp = 'check/inputs.sha256';
const mandatory = ['Cargo.toml', 'Cargo.lock', 'compiler.txt', 'src/lib.rs'];
const forbidUnsafe = '#![forbid(unsafe_code)]';

function dependencyNodes(spec: Spec, id: string): BehaviourNode[] {
  const visited = new Set([id]);
  const dependencies: BehaviourNode[] = [];
  function visit(unitId: string) {
    for (const id of spec.nodes.get(unitId)?.depends ?? []) {
      const node = spec.nodes.get(id);
      if (!node || visited.has(id)) continue;
      visited.add(id);
      visit(id);
      dependencies.push(node);
    }
  }
  visit(id);
  return dependencies;
}

function constraintScope(spec: Spec, node: BehaviourNode) {
  return [...spec.constraints.values()].filter(rule => rule.targets.includes(node.target) &&
    (rule.scope === 'all' || rule.scope.includes(node.id)));
}

function inputDigest(host: Host, spec: Spec, id: string, fingerprints: ReadonlyMap<string, string>): string {
  const node = spec.nodes.get(id)!;
  const dependencies = dependencyNodes(spec, id);
  const refs = new Set<string>();
  const paths = new Set<string>();
  for (const current of [node, ...dependencies]) {
    refs.add(current.id);
    paths.add(current.file);
    current.requirements.forEach(req => refs.add(req.id));
    for (const rule of constraintScope(spec, current)) {
      paths.add(rule.file);
      refs.add(rule.id);
      rule.requirements.forEach(req => refs.add(req.id));
    }
  }
  const sources = new Set<string>();
  for (const record of [...spec.decisions.values(), ...spec.upstream.values()]) {
    if (!record.affects.some(ref => refs.has(ref))) continue;
    paths.add(record.file);
    for (const source of 'sources' in record ? record.sources : [record.source]) sources.add(source);
  }
  const entries = [...paths].sort().map(path => [path, host.sha256(readFileSync(join(spec.root, path)))]);
  const sourcePins = [...sources].sort().map(name => [name, spec.sources?.get(name) ?? null]);
  const reviews = dependencies.map(dep => [dep.id, fingerprints.get(dep.id)]).sort(([a], [b]) => host.cmp(a!, b!));
  return host.sha256(JSON.stringify([
    entries, sourcePins, compiler, manifestTemplate, reviews,
    host.sha256(readFileSync(join(directory, 'profile.ts'))),
    host.sha256(readFileSync(fileURLToPath(import.meta.url))), host.sha256(readFileSync(runner)),
  ]));
}

function stringRecord(value: unknown): value is Record<string, string> {
  return !!value && typeof value === 'object' && !Array.isArray(value) &&
    Object.values(value).every(hash => typeof hash === 'string');
}

function dependencyEvidence(host: Host, spec: Spec, id: string) {
  const fingerprints = new Map<string, string>();
  for (const dep of dependencyNodes(spec, id)) {
    const unit = { id: dep.id, node: dep, root: spec.root, dir: join(spec.root, 'gen', dep.id), spec };
    const fail = (reason: string) => ({ fingerprints, problem: `Rust dependency ${dep.id}: ${reason}` });
    try {
      const raw = readFileSync(join(unit.dir, 'lock.json'));
      const lock = JSON.parse(raw.toString('utf8'));
      if (lock?.id !== dep.id || lock.nodeHash !== dep.hash || !stringRecord(lock.files) || !stringRecord(lock.constraints)) {
        return fail('lock.json does not match the current reviewed node');
      }
      const constraints = constraintScope(spec, dep);
      if (Object.keys(lock.constraints).length !== constraints.length ||
          constraints.some(rule => lock.constraints[rule.id] !== rule.hash)) {
        return fail('lock.json does not match the applicable constraints');
      }
      if (!lock.deps || typeof lock.deps !== 'object' || Array.isArray(lock.deps) ||
          Object.keys(lock.deps).length !== dep.depends.length ||
          dep.depends.some(id => {
            const current = spec.nodes.get(id);
            return !current || lock.deps[id]?.contract !== current.contractHash || lock.deps[id]?.node !== current.hash;
          })) {
        return fail('lock.json does not match dependency contracts and nodes');
      }
      const files = host.unitFiles(unit.root, unit.id);
      const hashes = [...files].sort(([a], [b]) => host.cmp(a, b))
        .map(([path, abs]) => [path, host.sha256(readFileSync(abs))]);
      if (Object.keys(lock.files).length !== hashes.length || hashes.some(([path, hash]) => lock.files[path!] !== hash)) {
        return fail('files differ from reviewed lock.json');
      }
      const problems = profileProblems(host, unit, true);
      if (problems.length > 0) return fail(problems.join('; '));
      if (readFileSync(files.get(stamp)!, 'utf8') !== `${inputDigest(host, spec, dep.id, fingerprints)}\n`) {
        return fail('scoped Rust inputs differ from the reviewed dependency stamp');
      }
      const implementationHash = host.sha256(JSON.stringify(hashes.filter(([path]) => !path!.startsWith('check/'))));
      fingerprints.set(dep.id, host.sha256(JSON.stringify([implementationHash, host.sha256(raw)])));
    } catch (error) {
      return fail(`could not read reviewed dependency evidence: ${String(error)}`);
    }
  }
  return { fingerprints, problem: '' };
}

function analyze(host: Host, unit: Pick<UnitView, 'root' | 'id'>): FileAnalysis[] {
  const analyses: FileAnalysis[] = [];
  const idsPattern = `${host.ID_SOURCE}(?:\\s*,\\s*${host.ID_SOURCE})*`;
  const checkCitation = new RegExp(`^// check: (${idsPattern})$`);
  const implCitation = new RegExp(`^// req: (${idsPattern})$`);
  const noneCitation = new RegExp(`^// req-none: (${idsPattern}) — (\\S.*)$`);
  for (const [path, abs] of host.unitFiles(unit.root, unit.id)) {
    if (!isCheckFile(path) && !/^src\/.+\.rs$/.test(path)) continue;
    const inCheck = isCheckFile(path);
    const fa: FileAnalysis = {
      abs, rel: host.relTo(unit.root, abs), inCheck, isTest: inCheck,
      imports: [], citations: [], findings: [], warnings: [],
    };
    const lines = readFileSync(abs, 'utf8').split(/\r?\n/);
    lines.forEach((line, index) => {
      const text = line.trim();
      if (inCheck && text.startsWith('// check:')) {
        const ids = checkCitation.exec(text)?.[1];
        const test = /^fn ([a-z][a-z0-9_]*)\(\) -> Result<\(\), &'static str> \{$/.exec(lines[index + 2] ?? '')?.[1];
        if (!ids || line !== text || lines[index + 1] !== '#[test]' || !test) {
          fa.findings.push({ req: 'TRACE-1', line: index + 1, message: 'expected a check citation above a top-level #[test] and its Result-returning function' });
        } else {
          fa.citations.push({ kind: 'test', ids: host.parseIdList(ids).ids, line: index + 1, name: test, note: '' });
        }
      } else if (!inCheck && /^\/\/ req(?:-none)?:/.test(text)) {
        const none = noneCitation.exec(text);
        const ids = none?.[1] ?? implCitation.exec(text)?.[1];
        if (!ids || (none && path !== 'src/lib.rs')) {
          fa.findings.push({ req: 'TRACE-2', line: index + 1, message: 'invalid implementation citation or req-none outside src/lib.rs' });
        } else {
          fa.citations.push({ kind: none ? 'req-none' : 'req', ids: host.parseIdList(ids).ids, line: index + 1, name: '', note: none?.[2] ?? '' });
        }
      }
    });
    analyses.push(fa);
  }
  return analyses;
}

function profileProblems(host: Host, unit: UnitView, all: boolean): string[] {
  const files = host.unitFiles(unit.root, unit.id);
  const errors: string[] = [];
  for (const path of all ? [...mandatory, checkFile, stamp] : mandatory) {
    if (!files.has(path)) errors.push(`missing ${path}`);
  }
  for (const path of files.keys()) {
    if (!mandatory.includes(path) && !isCheckFile(path) && path !== stamp && !/^src\/(?:[a-z0-9_]+\/)*[a-z0-9_]+\.rs$/.test(path)) {
      errors.push(`file outside the isolated Rust profile: ${path}`);
    }
  }
  if (files.has('Cargo.toml') && !manifestMatches(readFileSync(files.get('Cargo.toml')!, 'utf8'), unit.id, unit.node?.depends ?? [])) errors.push('Cargo.toml differs from the Rust profile and declared graph dependencies');
  for (const path of all ? ['src/lib.rs', ...[...files.keys()].filter(isCheckFile)] : ['src/lib.rs']) {
    if (files.has(path) && readFileSync(files.get(path)!, 'utf8').split(/\r?\n/, 1)[0] !== forbidUnsafe) {
      errors.push(`${path} must begin with ${forbidUnsafe}`);
    }
  }
  return errors;
}

function inputProblem(host: Host, unit: UnitView): string {
  if (!unit.node) return 'missing Rust behaviour node';
  const { fingerprints, problem } = dependencyEvidence(host, unit.spec, unit.id);
  if (problem) return problem;
  const path = join(unit.dir, stamp);
  if (!existsSync(path)) return `missing ${stamp}; run rust-inputs ${unit.id}`;
  return readFileSync(path, 'utf8') === `${inputDigest(host, unit.spec, unit.id, fingerprints)}\n`
    ? '' : `scoped Rust inputs changed; review the unit before recording new evidence with rust-inputs ${unit.id}`;
}

function stage(host: Host, root: string, id: string, dependencies: string[], mode: 'impl' | 'checks' | 'lockfile') {
  const dir = mkdtempSync(join(tmpdir(), 'ironhorse-specgraph-'));
  try {
    for (const current of [id, ...dependencies]) {
      for (const [path, abs] of host.unitFiles(root, current)) {
        if (path.startsWith('check/') && (mode !== 'checks' || current !== id || !isCheckFile(path))) continue;
        const dest = join(dir, 'gen', current, path);
        mkdirSync(dirname(dest), { recursive: true });
        copyFileSync(abs, dest);
      }
    }
    return { dir, cwd: join(dir, 'gen', id) };
  } catch (error) {
    rmSync(dir, { recursive: true, force: true });
    throw error;
  }
}

function runArgs(mode: 'impl' | 'checks' | 'lockfile', groups: CheckGroup[], dependencies: string[]) {
  return [runner, mode, compiler, JSON.stringify(groups), JSON.stringify(dependencies)];
}

function invoke(host: Host, unit: UnitView, mode: 'impl' | 'checks' | 'lockfile', groups: CheckGroup[], timeoutMs?: number) {
  const dependencies = dependencyNodes(unit.spec, unit.id).map(dep => dep.id);
  const { dir, cwd } = stage(host, unit.root, unit.id, dependencies, mode);
  try {
    return host.runSupervised(cwd, runArgs(mode, groups, dependencies), timeoutMs);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function declaredChecks(host: Host, unit: Pick<UnitView, 'root' | 'id'>) {
  const groups: CheckGroup[] = [];
  const declared = analyze(host, unit).filter(file => file.inCheck).flatMap(file => {
    const names: string[] = [];
    const path = file.rel.slice(`gen/${unit.id}/`.length);
    groups.push({ path, names });
    return file.citations.filter(c => c.kind === 'test').map(c => {
      names.push(c.name);
      const name = path === checkFile ? c.name : `${path.slice('check/'.length, -'.rs'.length)}::${c.name}`;
      return { name, file: file.rel, ids: [...new Set(c.ids)].sort() };
    });
  });
  return { declared, groups };
}

function readOutcomes(output: string, declared: ReturnType<typeof declaredChecks>['declared']): CheckResult[] | null {
  try {
    const observed: { results: Pick<CheckResult, 'name' | 'outcome' | 'error'>[] } = JSON.parse(output);
    if (observed.results.length !== declared.length) return null;
    return observed.results.map((test, i) => {
      if (test.name !== declared[i]!.name || !['pass', 'assertion', 'errored'].includes(test.outcome) ||
          typeof test.error !== 'string') throw Error('mismatched check result');
      return { ...declared[i]!, outcome: test.outcome, error: test.error };
    });
  } catch {
    return null;
  }
}

function runChecks(host: Host, unit: UnitView, timeoutMs?: number): ChecksRun {
  const { declared, groups } = declaredChecks(host, unit);
  let results: CheckResult[] = declared.map(check => ({ ...check, outcome: 'not-run', error: '' }));
  const errors = profileProblems(host, unit, true);
  const stale = inputProblem(host, unit);
  if (stale) errors.push(stale);
  for (const { path, names } of groups) {
    if (names.length === 0) errors.push(`no cited checks in ${path}`);
    if (new Set(names).size !== names.length) errors.push(`duplicate test names in ${path}`);
  }
  let stopped = errors.length > 0 ? errors.join('; ') : null;
  let output = '';
  if (!stopped) {
    const run = invoke(host, unit, 'checks', groups, timeoutMs);
    output = run.output;
    if (run.status === 0) {
      const observed = readOutcomes(run.output, declared);
      if (observed) results = observed;
      else stopped = 'runner returned an incomplete or mismatched check report';
    } else {
      stopped = run.error || run.output.trim().split('\n').at(-1) || `runner stopped (exit ${run.status})`;
    }
  }
  const pass = results.filter(check => check.outcome === 'pass').length;
  return {
    results, ok: stopped === null, stopped, output,
    files: [...new Set(declared.map(c => c.file))],
    counts: { tests: results.length, pass, fail: results.length - pass },
    message: stopped ?? `${pass}/${results.length} passed`,
    failed: results.filter(c => c.outcome !== 'pass').map(c => `${c.outcome} ${c.file}: ${c.name}: ${c.error}`),
  };
}

const replacements = new Map([
  ['<=', '<'], ['>=', '>'], ['<', '<='], ['>', '>='], ['==', '!='], ['!=', '=='],
  ['-=', '+='], ['+=', '-='], ['true', 'false'], ['false', 'true'],
]);

function mutants(host: Host, sources: Map<string, string>): MutantEdit[] {
  const edits: MutantEdit[] = [];
  for (const [file, source] of sources) {
    let offset = 0;
    for (const [index, line] of source.split('\n').entries()) {
      // Only literal, complete control-flow and arithmetic lines in this profile.
      const guard = /^\s*if [*a-z0-9_]+ (<=|>=|<|>|==|!=) [*a-z0-9_]+ \{\s*$/.exec(line);
      const assignment = /^\s*[*a-z0-9_]+ (-=|\+=) [*a-z0-9_]+;\s*$/.exec(line);
      const boolean = /^\s*(?:return )?(true|false);?\s*$/.exec(line);
      const op = guard ? 'comparison' : assignment ? 'assignment' : 'boolean';
      const original = (guard ?? assignment ?? boolean)?.[1];
      if (original) {
        const replacement = replacements.get(original)!;
        const start = offset + line.indexOf(original);
        const id = host.sha256(JSON.stringify([file, start, original, replacement])).slice(0, 16);
        edits.push({ id, file, line: index + 1, op, start, end: start + original.length,
          original, replacement, note: '', problem: '' });
      }
      offset += line.length + 1;
    }
  }
  return edits;
}

const target: TargetFactory = (host, name) => ({
  api: 1,
  name,
  description: 'Graph-scoped safe Rust libraries and Cargo integration checks',
  runner: 'cargo',
  runnerInRecords: true,
  evidenceDirs: [],
  constraintLibrary: 'constraints',
  mechanised: {
    'TRACE-1': 'literal Rust check citations, reconciled with the Cargo test harness',
    'TRACE-2': 'literal Rust implementation citations',
    'TRACE-3': 'citation IDs exist in the graph',
    'RUST-UNIT-1': 'isolated Cargo profile, unsafe-code lint and pinned compiler',
    'RUST-UNIT-2': 'scoped graph-input digest',
  },
  citationForms: {
    cites: { req: '// req:', 'req-none': '// req-none:', test: '// check:', 'skipped-test': 'skipped check', suite: 'suite' },
    missingCheck: 'no // check: in gen/{unit}/check/ cites {id}',
    missingImpl: 'no // req: or // req-none: in gen/{unit}/src/ cites {id}',
  },
  dependencyError: (dependant, dependency) => dependant.target === name && dependency.target !== name
    ? `${dependant.id} cannot compile against ${dependency.id}: Rust dependencies must also target Rust`
    : null,
  addedChecks: {
    allows: path => adversaryFile.test(path),
    files: 'check/adv-*.rs files',
    added: 'only new check/adv-*.rs files added',
  },
  validateNode(node, _spec, report) {
    if (node.target === name && !unitId.test(node.id)) report('Rust unit IDs must begin with a lowercase letter and contain only lowercase letters, digits and hyphens');
  },
  traceNotes: (_node, id, spec) => retainedTraceNotes(spec.root, id),
  traceFile: (abs, rel) => retainedTraceFile(join(directory, '../..'), abs, rel),
  analyze: unit => analyze(host, unit),
  findings: units => new Map(units.map(unit => {
    const byRequirement = new Map<string, { file: string; line: number; message: string }[]>();
    const add = (req: string, file: string, line: number, message: string) => {
      byRequirement.set(req, [...(byRequirement.get(req) ?? []), { file, line, message }]);
    };
    for (const file of unit.analyses ?? analyze(host, unit)) {
      for (const finding of file.findings) add(finding.req, file.rel, finding.line, finding.message);
    }
    const errors = profileProblems(host, unit, false);
    for (const message of errors) add('RUST-UNIT-1', `gen/${unit.id}`, 0, message);
    const { problem: dependencyProblem } = dependencyEvidence(host, unit.spec, unit.id);
    if (errors.length === 0 && !dependencyProblem) {
      const run = invoke(host, unit, 'impl', []);
      if (run.status !== 0) add('RUST-UNIT-1', `gen/${unit.id}`, 0, run.error || run.output.trim());
    }
    const problem = inputProblem(host, unit);
    if (problem) add('RUST-UNIT-2', `gen/${unit.id}/${stamp}`, 0, problem);
    return [unit.id, { byRequirement, warnings: [] }];
  })),
  runChecks: (unit, opts) => runChecks(host, unit, opts?.timeoutMs),
  statusFields: (node, spec) => ({
    retained: retainedStatus(spec.root, node.requirements.map(req => req.id)),
  }),
  statusNotes: (node, spec) => {
    if (node.target !== name) return { notes: [] };
    if (!existsSync(join(spec.root, 'gen', node.id))) {
      const mapped = retainedStatus(spec.root, node.requirements.map(req => req.id));
      return { notes: mapped ? [
        `retained code: ${mapped.paths.length} paths, ${mapped.checks.length} check files. ${mapped.command}`,
      ] : [] };
    }
    const problem = inputProblem(host, { id: node.id, node, spec, root: spec.root, dir: join(spec.root, 'gen', node.id) });
    return { notes: problem ? [problem] : [] };
  },
  tree: {
    prepare() {},
    checks(root, id) {
      const { groups } = declaredChecks(host, { root, id });
      return groups.length === 0
        ? { error: 'no Rust check files' }
        : { files: groups.map(group => `gen/${id}/${group.path}`) };
    },
    async run(root, files, timeoutMs) {
      const id = files[0]!.split('/')[1]!;
      const unit = { root, id };
      const { declared, groups } = declaredChecks(host, unit);
      // The core places only this unit and its graph closure in the mutation tree.
      const dependencies = readdirSync(join(root, 'gen')).filter(name => name !== id);
      const { dir, cwd } = stage(host, root, id, dependencies, 'checks');
      try {
        const run = await host.runSupervisedAsync(cwd, runArgs('checks', groups, dependencies), timeoutMs);
        const results = run.status === 0 ? readOutcomes(run.output, declared) : null;
        const failing = results?.filter(test => test.outcome === 'assertion') ?? [];
        const suspect = results === null || results.some(test => test.outcome === 'errored');
        return {
          status: run.status === 124 ? 'timeout' : suspect || failing.length > 0 ? 'fail' : 'pass',
          exit: run.status,
          ms: run.ms,
          failing,
          suspect,
        };
      } finally {
        rmSync(dir, { recursive: true, force: true });
      }
    },
    runHint: (root, unit) => `Rust sources and checks are in "${join(root, 'gen', unit)}"`,
  },
  mutation: {
    operators: ['comparison', 'assignment', 'boolean'],
    sourceFile: 'a Rust source file under src/',
    sources: (root, unit) => new Map([...host.unitFiles(root, unit)]
      .filter(([path]) => /^src\/.+\.rs$/.test(path))
      .map(([path, abs]) => [path, readFileSync(abs, 'utf8')])),
    mutants: sources => mutants(host, sources),
    problem: () => '',
    async loads() {
      // The pinned core calls this for suspect runs. A non-verdict failure
      // cannot kill a mutant, even when its library compiles.
      return 'mutant produced no valid test verdict';
    },
  },
  commands: {
    'worker-check': {
      usage: 'worker-check                build and test the retained Rust worker and boot bundles',
      async: false,
      run(ctx, _extra, readSpec) {
        const spec = readSpec();
        if (ctx.args.length || ctx.json || spec.errors.length ||
            spec.nodes.get('worker-checkpoint-recovery')?.target !== name) {
          return { code: 1, stdout: '', stderr: 'worker-check needs a valid recovery node and no options\n' };
        }
        const run = spawnSync('python3', ['-B', 'rust/engine/targets/native/workflow.py', 'worker-check'], {
          cwd: join(spec.root, '../..'), encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
        });
        return { code: run.status ?? 1, stdout: run.stdout ?? '', stderr: run.error?.message ?? run.stderr ?? '' };
      },
    },
    'rust-manifest': {
      usage: 'rust-manifest <unit>        print its canonical generated Cargo manifest',
      async: false,
      run(ctx, _extra, readSpec) {
        const spec = readSpec();
        const [id, ...rest] = ctx.args;
        const node = id ? spec.nodes.get(id) : undefined;
        if (!node || rest.length || spec.errors.length || node.target !== name) {
          return { code: 1, stdout: '', stderr: 'rust-manifest needs one Rust unit in a valid graph\n' };
        }
        return { code: 0, stdout: expectedManifest(node.id, node.depends), stderr: '' };
      },
    },
    'rust-lockfile': {
      usage: 'rust-lockfile <unit>        print its standalone Cargo.lock, generated offline',
      async: false,
      run(ctx, _extra, readSpec) {
        const spec = readSpec();
        const [id, ...rest] = ctx.args;
        const node = id ? spec.nodes.get(id) : undefined;
        if (!node || rest.length || spec.errors.length || node.target !== name) {
          return { code: 1, stdout: '', stderr: 'rust-lockfile needs one Rust unit in a valid graph\n' };
        }
        const { problem } = dependencyEvidence(host, spec, node.id);
        if (problem) return { code: 1, stdout: '', stderr: `${problem}\n` };
        const unit = { id: node.id, node, spec, root: spec.root, dir: join(spec.root, 'gen', node.id) };
        const files = host.unitFiles(unit.root, unit.id);
        const path = files.get('Cargo.toml');
        if (!path || !manifestMatches(readFileSync(path, 'utf8'), unit.id, node.depends)) {
          return { code: 1, stdout: '', stderr: 'Cargo.toml differs from the Rust profile and declared graph dependencies\n' };
        }
        const run = invoke(host, unit, 'lockfile', []);
        return run.status === 0
          ? { code: 0, stdout: run.output, stderr: '' }
          : { code: 1, stdout: '', stderr: run.error || run.output };
      },
    },
    'rust-inputs': {
      usage: 'rust-inputs <unit>          print the reviewed Rust graph-input digest',
      async: false,
      run(ctx, _extra, readSpec) {
        const spec = readSpec();
        const [id, ...rest] = ctx.args;
        if (!id || rest.length || spec.errors.length || spec.nodes.get(id)?.target !== name) {
          return { code: 1, stdout: '', stderr: 'rust-inputs needs one Rust unit in a valid graph\n' };
        }
        const { fingerprints, problem } = dependencyEvidence(host, spec, id);
        if (problem) return { code: 1, stdout: '', stderr: `${problem}\n` };
        return { code: 0, stdout: `${inputDigest(host, spec, id, fingerprints)}\n`, stderr: '' };
      },
    },
  },
});

export default target;
