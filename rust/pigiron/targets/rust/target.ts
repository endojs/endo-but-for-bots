import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

import type {
  CheckResult, ChecksRun, FileAnalysis, Host, MutantEdit, Spec, TargetFactory, UnitView,
} from '../../.specgraph/workflow/tools/target-api.ts';

const directory = dirname(fileURLToPath(import.meta.url));
const runner = join(directory, 'runner.ts');
const compiler = '1.91.1';
const manifest = readFileSync(join(directory, 'Cargo.toml.template'), 'utf8');
const checkFile = 'check/checks.rs';
const adversaryFile = /^check\/adv-[a-z0-9][a-z0-9_-]*\.rs$/;
const isCheckFile = (path: string) => path === checkFile || adversaryFile.test(path);

type CheckGroup = { path: string; names: string[] };
const stamp = 'check/inputs.sha256';
const mandatory = ['Cargo.toml', 'Cargo.lock', 'compiler.txt', 'src/lib.rs'];
const forbidUnsafe = '#![forbid(unsafe_code)]';

function inputDigest(host: Host, spec: Spec, id: string): string {
  const refs = new Set<string>();
  const paths = new Set<string>();
  function visit(nodeId: string) {
    const node = spec.nodes.get(nodeId);
    if (!node || refs.has(nodeId)) return;
    refs.add(nodeId);
    paths.add(node.file);
    node.requirements.forEach(req => refs.add(req.id));
    node.depends.forEach(visit);
  }
  visit(id);
  for (const rule of spec.constraints.values()) {
    const applies = [...refs].some(ref => {
      const node = spec.nodes.get(ref);
      return node && rule.targets.includes(node.target) &&
        (rule.scope === 'all' || rule.scope.includes(ref));
    });
    if (!applies) continue;
    paths.add(rule.file);
    refs.add(rule.id);
    rule.requirements.forEach(req => refs.add(req.id));
  }
  const sources = new Set<string>();
  for (const record of [...spec.decisions.values(), ...spec.upstream.values()]) {
    if (!record.affects.some(ref => refs.has(ref))) continue;
    paths.add(record.file);
    for (const source of 'sources' in record ? record.sources : [record.source]) sources.add(source);
  }
  const entries = [...paths].sort().map(path => [path, host.sha256(readFileSync(join(spec.root, path)))]);
  const sourcePins = [...sources].sort().map(name => [name, spec.sources?.get(name) ?? null]);
  return host.sha256(JSON.stringify([
    entries, sourcePins, compiler, manifest,
    host.sha256(readFileSync(fileURLToPath(import.meta.url))), host.sha256(readFileSync(runner)),
  ]));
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
  if (files.has('Cargo.toml') && readFileSync(files.get('Cargo.toml')!, 'utf8') !== manifest.replace('<unit>', unit.id)) errors.push('Cargo.toml differs from the Rust profile template');
  for (const path of all ? ['src/lib.rs', ...[...files.keys()].filter(isCheckFile)] : ['src/lib.rs']) {
    if (files.has(path) && readFileSync(files.get(path)!, 'utf8').split(/\r?\n/, 1)[0] !== forbidUnsafe) {
      errors.push(`${path} must begin with ${forbidUnsafe}`);
    }
  }
  return errors;
}

function inputProblem(host: Host, unit: UnitView): string {
  const path = join(unit.dir, stamp);
  if (!existsSync(path)) return `missing ${stamp}; run rust-inputs ${unit.id}`;
  return readFileSync(path, 'utf8') === `${inputDigest(host, unit.spec, unit.id)}\n`
    ? '' : `scoped Rust inputs changed; review the unit before recording new evidence with rust-inputs ${unit.id}`;
}

function stage(host: Host, unit: Pick<UnitView, 'root' | 'id'>, mode: 'impl' | 'checks'): string {
  const dir = mkdtempSync(join(tmpdir(), 'pigiron-specgraph-'));
  try {
    for (const [path, abs] of host.unitFiles(unit.root, unit.id)) {
      if (path.startsWith('check/') && (mode === 'impl' || !isCheckFile(path))) continue;
      const dest = join(dir, path);
      mkdirSync(dirname(dest), { recursive: true });
      copyFileSync(abs, dest);
    }
    return dir;
  } catch (error) {
    rmSync(dir, { recursive: true, force: true });
    throw error;
  }
}

function invoke(host: Host, unit: UnitView, mode: 'impl' | 'checks', groups: CheckGroup[], timeoutMs?: number) {
  const dir = stage(host, unit, mode);
  try {
    return host.runSupervised(dir, [runner, mode, compiler, JSON.stringify(groups)], timeoutMs);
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
  description: 'Isolated safe Rust library and Cargo integration checks',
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
  dependencyError: (dependant, dependency) => dependant.target === name
    ? `${dependant.id} cannot compile against ${dependency.id}: Rust units use the dependency-free profile`
    : null,
  addedChecks: {
    allows: path => adversaryFile.test(path),
    files: 'check/adv-*.rs files',
    added: 'only new check/adv-*.rs files added',
  },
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
    if (errors.length === 0) {
      const run = invoke(host, unit, 'impl', []);
      if (run.status !== 0) add('RUST-UNIT-1', `gen/${unit.id}`, 0, run.error || run.output.trim());
    }
    const problem = inputProblem(host, unit);
    if (problem) add('RUST-UNIT-2', `gen/${unit.id}/${stamp}`, 0, problem);
    return [unit.id, { byRequirement, warnings: [] }];
  })),
  runChecks: (unit, opts) => runChecks(host, unit, opts?.timeoutMs),
  statusNotes: (node, spec) => {
    if (node.target !== name || !existsSync(join(spec.root, 'gen', node.id))) return { notes: [] };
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
      const dir = stage(host, unit, 'checks');
      try {
        const run = await host.runSupervisedAsync(dir, [runner, 'checks', compiler, JSON.stringify(groups)], timeoutMs);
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
    async loads(root, id) {
      // The pinned core calls this for suspect runs. Treat every non-verdict
      // failure as invalid evidence, including a compiling mutant that panics.
      const run = await host.runSupervisedAsync(join(root, 'gen', id), [runner, 'impl', compiler]);
      return run.status === 0 ? 'mutant produced no valid test verdict' : run.output.trim() || run.error || 'mutant did not compile';
    },
  },
  commands: {
    'rust-inputs': {
      usage: 'rust-inputs <unit>          print the reviewed Rust graph-input digest',
      async: false,
      run(ctx, _extra, readSpec) {
        const spec = readSpec();
        const [id, ...rest] = ctx.args;
        if (!id || rest.length || spec.errors.length || spec.nodes.get(id)?.target !== name) {
          return { code: 1, stdout: '', stderr: 'rust-inputs needs one Rust unit in a valid graph\n' };
        }
        return { code: 0, stdout: `${inputDigest(host, spec, id)}\n`, stderr: '' };
      },
    },
  },
});

export default target;
