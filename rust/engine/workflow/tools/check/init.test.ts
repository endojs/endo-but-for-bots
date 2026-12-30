// init and doctor (tools/init.ts), on the example text target: the two layouts of the adopting
// guide (spec root `.` in a new repository, a subdirectory of an existing one), idempotence,
// never overwriting what differs, the refusal of a module under node_modules, the target hooks
// (through a wrapper of the text target that adds them), and doctor's line for each failure.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import test from 'node:test';
import { MIN_NODE, nodeAtLeast } from '../init.ts';
import { relTo, run } from '../specgraph.ts';
import { ALPHA_MD, REPO } from './fixture.ts';
import { TEXT_TARGET } from './text-fixture.ts';

const TOOL = path.join(REPO, 'tools', 'specgraph.ts');

interface Repo {
  dir: string;
  write(rel: string, content: string): void;
  read(rel: string): string;
  exists(rel: string): boolean;
  /** Every file under the repository but .git, with its content. */
  snapshot(): Map<string, string>;
  cleanup(): void;
}

/** A fresh directory, optionally a git repository with a package.json. */
function repo(o: { git?: boolean; pkg?: boolean } = {}): Repo {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'specgraph-init-')));
  if (o.git !== false) spawnSync('git', ['init', '-q'], { cwd: dir });
  if (o.pkg !== false) fs.writeFileSync(path.join(dir, 'package.json'), '{\n  "name": "app",\n  "version": "1.0.0"\n}\n');
  const abs = (rel: string): string => path.join(dir, rel);
  const snapshot = (): Map<string, string> => {
    const out = new Map<string, string>();
    const walk = (d: string): void => {
      for (const e of fs.readdirSync(d, { withFileTypes: true })) {
        if (e.name === '.git') continue;
        const p = path.join(d, e.name);
        if (e.isDirectory()) {
          out.set(relTo(dir, p) + '/', '');
          walk(p);
        } else out.set(relTo(dir, p), fs.readFileSync(p, 'utf8'));
      }
    };
    walk(dir);
    return out;
  };
  return {
    dir,
    write(rel, content) {
      fs.mkdirSync(path.dirname(abs(rel)), { recursive: true });
      fs.writeFileSync(abs(rel), content);
    },
    read: (rel) => fs.readFileSync(abs(rel), 'utf8'),
    exists: (rel) => fs.existsSync(abs(rel)),
    snapshot,
    cleanup: () => fs.rmSync(dir, { recursive: true, force: true }),
  };
}

const textArg = `text=${TEXT_TARGET}`;

test('init: spec root . in a new repository', (t) => {
  const r = repo();
  t.after(() => r.cleanup());
  const res = run(['--root', '.', 'init', '--target', textArg], r.dir);
  assert.equal(res.code, 0, res.stdout + res.stderr);
  for (const d of ['spec/nodes', 'spec/constraints', 'spec/decisions', 'gen']) assert.ok(r.exists(d), d);
  assert.equal(r.read('spec/constraints/traceability.md'), fs.readFileSync(path.join(REPO, 'constraints', 'traceability.md'), 'utf8'));
  assert.equal(r.read('spec/constraints/text.md'), fs.readFileSync(path.join(REPO, 'examples', 'text-target', 'constraints', 'text.md'), 'utf8'));
  assert.deepEqual(JSON.parse(r.read('spec/config.json')), { targets: { text: relTo(r.dir, TEXT_TARGET) }, defaultTarget: 'text' });
  const pkg = JSON.parse(r.read('package.json')) as { name: string; scripts: Record<string, string> }; // narrow: the file init wrote
  assert.equal(pkg.name, 'app');
  assert.equal(pkg.scripts['spec'], `node ${relTo(r.dir, TOOL)} --root .`);
  assert.equal(r.read('.gitignore'), 'node_modules/\n.upstream/\n');
  assert.match(res.stdout, /^init: spec root \.$/m);
  assert.match(res.stdout, /created spec\/nodes\//);
  assert.match(res.stdout, /copied .*traceability\.md to spec\/constraints\/traceability\.md/);
  assert.match(res.stdout, /added script "spec" to package\.json/);
  assert.match(res.stdout, /added to \.gitignore: node_modules\/ \.upstream\//);
  assert.match(res.stdout, /^init: 9 changes$/m);
  // ends with status
  assert.match(res.stdout, /constraints: 2 \(text: TXT-1; traceability: TRACE-1 TRACE-2 TRACE-3\)\nbehaviour nodes: 0/);
  assert.equal(res.stderr, '');
});

test('init: spec root in a subdirectory of an existing repository; a second run changes nothing', (t) => {
  const r = repo();
  t.after(() => r.cleanup());
  r.write('.gitignore', 'dist');
  r.write('src/app.js', 'module.exports = 1;\n');
  const res = run(['--root', 'specgraph', 'init', '--target', textArg], r.dir);
  assert.equal(res.code, 0, res.stdout + res.stderr);
  assert.ok(r.exists('specgraph/spec/constraints/text.md'));
  assert.deepEqual(JSON.parse(r.read('specgraph/spec/config.json')), { targets: { text: relTo(path.join(r.dir, 'specgraph'), TEXT_TARGET) }, defaultTarget: 'text' });
  assert.match(r.read('specgraph/spec/config.json'), /"text": "\.\.\//);
  const pkg = JSON.parse(r.read('package.json')) as { scripts: Record<string, string> }; // narrow: the file init wrote
  assert.equal(pkg.scripts['spec'], `node ${relTo(r.dir, TOOL)} --root specgraph`);
  assert.equal(r.read('.gitignore'), 'dist\nnode_modules/\n.upstream/\n');
  assert.equal(r.read('src/app.js'), 'module.exports = 1;\n');
  // run from another directory too: paths stay relative to where init is run
  const before = r.snapshot();
  const again = run(['--root', 'specgraph', 'init', '--target', textArg], r.dir);
  assert.equal(again.code, 0, again.stdout + again.stderr);
  assert.match(again.stdout, /^init: nothing to do: the project is already set up$/m);
  assert.doesNotMatch(again.stdout, /^ {2}/m);
  assert.deepEqual(r.snapshot(), before);
  // with no --target, init redoes the setup of the targets the config names
  const bare = run(['--root', 'specgraph', 'init'], r.dir);
  assert.equal(bare.code, 0, bare.stdout + bare.stderr);
  assert.match(bare.stdout, /nothing to do/);
  assert.deepEqual(r.snapshot(), before);
});

test('init: an existing file that differs is reported and kept, never overwritten', (t) => {
  const r = repo();
  t.after(() => r.cleanup());
  const narrowed = fs.readFileSync(path.join(REPO, 'examples', 'text-target', 'constraints', 'text.md'), 'utf8') + '\nA local note.\n';
  r.write('spec/constraints/text.md', narrowed);
  r.write('spec/config.json', JSON.stringify({ selective: { warnPatches: 2 }, targets: { text: relTo(r.dir, TEXT_TARGET) }, defaultTarget: 'text' }));
  const pkg = { name: 'app', scripts: { spec: 'node elsewhere/specgraph.ts' } };
  r.write('package.json', JSON.stringify(pkg));
  const res = run(['--root', '.', 'init', '--target', textArg], r.dir);
  assert.equal(res.code, 0, res.stdout + res.stderr);
  assert.equal(r.read('spec/constraints/text.md'), narrowed);
  assert.match(res.stdout, /kept spec\/constraints\/text\.md: it differs from .*text\.md \(not overwritten\)/);
  assert.match(res.stdout, /kept package\.json: script "spec" is 'node elsewhere\/specgraph\.ts'/);
  assert.deepEqual(JSON.parse(r.read('package.json')), pkg);
  // the config's other keys are kept, and it is not rewritten when it already says it all
  assert.deepEqual(JSON.parse(r.read('spec/config.json'))['selective'], { warnPatches: 2 });
  assert.doesNotMatch(res.stdout, /spec\/config\.json/);
  assert.match(res.stdout, /2 kept as they are/);
  // another path for a configured target, or another default, is kept and reported
  const other = run(['--root', '.', 'init', '--target', `text=${path.join(REPO, 'examples', 'text-target', 'run.ts')}`, '--default', 'text'], r.dir);
  assert.equal(other.code, 0, other.stdout + other.stderr);
  assert.match(other.stdout, /kept spec\/config\.json: target 'text' is .*target\.ts, not .*run\.ts/);
});

test('init: refuses a target module under node_modules, malformed arguments and an unknown default, writing nothing', (t) => {
  const r = repo();
  t.after(() => r.cleanup());
  r.write('node_modules/text-target/target.ts', fs.readFileSync(TEXT_TARGET, 'utf8'));
  const before = r.snapshot();
  const nm = run(['--root', '.', 'init', '--target', 'text=node_modules/text-target/target.ts'], r.dir);
  assert.equal(nm.code, 1);
  assert.match(nm.stderr, /^init: target 'text': node_modules\/text-target\/target\.ts is under node_modules, where Node does not run TypeScript: copy the target directory into the repository/);
  const cases: [string[], RegExp, number][] = [
    [[], /name at least one target/, 2],
    [['--target', 'text'], /--target takes <name>=<path of the target's module>/, 2],
    [['--target', textArg, '--default', 'other'], /--default names 'other', which is not a target \(text\)/, 2],
    [['--target', 'text=missing/target.ts'], /target 'text': missing\/target\.ts does not exist/, 1],
    [['--target', `Bad=${TEXT_TARGET}`], /a target name is lowercase letters/, 1],
    [['--target', textArg, '--jobs', '2'], /unknown option --jobs for 'init'/, 2],
  ];
  for (const [args, re, code] of cases) {
    const res = run(['--root', '.', 'init', ...args], r.dir);
    assert.equal(res.code, code, `${args.join(' ')}: ${res.stdout}${res.stderr}`);
    assert.match(res.stderr, re);
  }
  assert.deepEqual(r.snapshot(), before);
  r.write('spec/config.json', '{ not json');
  const bad = run(['--root', '.', 'init', '--target', textArg], r.dir);
  assert.equal(bad.code, 1);
  assert.match(bad.stderr, /spec\/config\.json is not valid JSON/);
});

/** A target module wrapping the text target with `init` and `doctor` hooks, as a reference target has them. */
function hookedTarget(r: Repo): string {
  r.write('tools/hooked/package.json', '{ "type": "module" }\n');
  r.write(
    'tools/hooked/target.ts',
    `import * as fs from 'node:fs';
import text from ${JSON.stringify(TEXT_TARGET)};
const factory = (host, name) => {
  const t = text(host, name);
  if ('errors' in t) return t;
  return {
    ...t,
    constraintLibrary: ${JSON.stringify(path.join(path.dirname(TEXT_TARGET), 'constraints'))},
    init: (ctx) => ({
      files: [{ path: 'hooked.json', content: '{ "strict": true }\\n' }],
      json: [{ path: 'package.json', fields: { type: 'module' }, create: { private: true } }, { path: 'settings.json', fields: { mode: 'a', level: 2 } }],
      ignore: ['.hooked/', 'node_modules/'],
      notes: ['fetch the tools of ' + ctx.moduleDir.split('/').pop()],
    }),
    doctor: (ctx) => [
      { status: 'ok', message: 'runtime found' },
      { status: fs.existsSync(ctx.root + '/hooked.json') ? 'ok' : 'fail', message: 'hooked.json' },
    ],
  };
};
export default factory;
`,
  );
  return 'tools/hooked/target.ts';
}

test('init: a target hook writes files, sets JSON fields, adds ignore lines and prints notes', (t) => {
  const r = repo();
  t.after(() => r.cleanup());
  const mod = hookedTarget(r);
  r.write('specgraph/settings.json', '{ "mode": "b" }\n');
  const res = run(['--root', 'specgraph', 'init', '--target', `text=${mod}`], r.dir);
  assert.equal(res.code, 0, res.stdout + res.stderr);
  assert.equal(r.read('specgraph/hooked.json'), '{ "strict": true }\n');
  // created where absent (in the subdirectory spec root), field kept where it differs
  assert.deepEqual(JSON.parse(r.read('specgraph/package.json')), { private: true, type: 'module' });
  assert.deepEqual(JSON.parse(r.read('specgraph/settings.json')), { mode: 'b', level: 2 });
  assert.match(res.stdout, /wrote specgraph\/hooked\.json \(target text\)/);
  assert.match(res.stdout, /wrote specgraph\/package\.json: "type": "module" \(target text\)/);
  assert.match(res.stdout, /set "level": 2 in specgraph\/settings\.json \(target text\)/);
  assert.match(res.stdout, /kept specgraph\/settings\.json: "mode" is "b", not "a" as target text asks/);
  assert.match(res.stdout, /^note: text: fetch the tools of hooked$/m);
  assert.equal(r.read('.gitignore'), 'node_modules/\n.upstream/\n.hooked/\n');
  // the root package.json (the nearest from where init runs) gets the script, not the spec root's
  assert.match(r.read('package.json'), /"spec": "node .* --root specgraph"/);
  const before = r.snapshot();
  const again = run(['--root', 'specgraph', 'init', '--target', `text=${mod}`], r.dir);
  assert.match(again.stdout, /nothing to do: the project is already set up \(1 kept as they are, above\)/);
  assert.deepEqual(r.snapshot(), before);
  const doc = run(['--root', 'specgraph', 'doctor'], r.dir);
  assert.equal(doc.code, 0, doc.stdout);
  assert.match(doc.stdout, /^ok {4}text: runtime found$/m);
  assert.match(doc.stdout, /^ok {4}text: hooked\.json$/m);
  fs.rmSync(path.join(r.dir, 'specgraph', 'hooked.json'));
  const failed = run(['--root', 'specgraph', 'doctor'], r.dir);
  assert.equal(failed.code, 1);
  assert.match(failed.stdout, /^FAIL {2}text: hooked\.json$/m);
});

test('init: without a package.json, a note says how to run the tool', (t) => {
  const r = repo({ pkg: false });
  t.after(() => r.cleanup());
  const res = run(['--root', '.', 'init', '--target', textArg], r.dir);
  assert.equal(res.code, 0, res.stdout + res.stderr);
  assert.match(res.stdout, /note: no package\.json: run the tool as node/);
  assert.ok(!r.exists('package.json'));
});

test('doctor: a healthy project passes every check', (t) => {
  const r = repo();
  t.after(() => r.cleanup());
  run(['--root', 'specgraph', 'init', '--target', textArg], r.dir);
  const res = run(['--root', 'specgraph', 'doctor'], r.dir);
  assert.equal(res.code, 0, res.stdout);
  const lines = res.stdout.trimEnd().split('\n');
  assert.equal(lines[0], 'doctor: spec root specgraph');
  assert.match(lines[1] ?? '', /^ok {4}node v\d+\.\d+\.\d+ \(22\.18 or later\)$/);
  assert.match(lines[2] ?? '', /^ok {4}git version .*; specgraph is inside the repository at \.$/);
  assert.equal(lines[3], 'ok    specgraph/spec/config.json names text; its module loads');
  assert.equal(lines[4], 'ok    default target text');
  assert.equal(lines[5], 'ok    2 constraint copies match their libraries');
  assert.equal(lines[6], 'doctor: all checks passed');
  const json = run(['--root', 'specgraph', '--json', 'doctor'], r.dir);
  const parsed = JSON.parse(json.stdout) as { ok: boolean; checks: { status: string }[] }; // narrow: doctor --json
  assert.equal(parsed.ok, true);
  assert.equal(parsed.checks.length, 5);
});

test('doctor: each failure is one line, and exit 1', (t) => {
  const r = repo();
  t.after(() => r.cleanup());
  // no config at all
  r.write('spec/nodes/.keep', '');
  let res = run(['--root', '.', 'doctor'], r.dir);
  assert.equal(res.code, 1);
  assert.match(res.stdout, /^FAIL {2}no spec\/config\.json: run init --target <name>=<path of the target's module>$/m);
  run(['--root', '.', 'init', '--target', textArg], r.dir);

  // a module that does not load: the loader's error
  const good = r.read('spec/config.json');
  r.write('spec/config.json', JSON.stringify({ targets: { text: 'missing/target.ts' }, defaultTarget: 'text' }));
  res = run(['--root', '.', 'doctor'], r.dir);
  assert.equal(res.code, 1);
  assert.match(res.stdout, /^FAIL {2}spec\/config\.json: target 'text': missing\/target\.ts does not exist$/m);
  r.write('spec/config.json', '{ "targets": ');
  res = run(['--root', '.', 'doctor'], r.dir);
  assert.match(res.stdout, /^FAIL {2}spec\/config\.json is not valid JSON/m);

  // no default target, while a node and the protocol's constraint need one
  r.write('spec/config.json', JSON.stringify({ targets: { text: relTo(r.dir, TEXT_TARGET) } }));
  r.write('spec/nodes/alpha.md', ALPHA_MD);
  res = run(['--root', '.', 'doctor'], r.dir);
  assert.equal(res.code, 1);
  assert.match(res.stdout, /^FAIL {2}no "defaultTarget" in spec\/config\.json, and 2 files name no target \(spec\/nodes\/alpha\.md, spec\/constraints\/traceability\.md\)$/m);
  r.write('spec/config.json', good);

  // a constraint naming a target the config does not configure
  r.write('spec/constraints/model.md', '---\nid: model\nkind: constraint\nscope: all\ntargets: [model]\ncheck: model\n---\n# Model\n\n## Requirements\n- **MODEL-1** x.\n');
  res = run(['--root', '.', 'doctor'], r.dir);
  assert.equal(res.code, 1);
  assert.match(res.stdout, /^FAIL {2}spec\/constraints\/model\.md names target 'model', which spec\/config\.json does not configure \(text\): remove the file, or configure the target$/m);
  fs.rmSync(path.join(r.dir, 'spec', 'constraints', 'model.md'));

  // a constraint copy that differs from its library: a note, not a failure
  r.write('spec/constraints/text.md', r.read('spec/constraints/text.md').replace('scope: all', 'scope: [alpha]'));
  res = run(['--root', '.', 'doctor'], r.dir);
  assert.equal(res.code, 0, res.stdout);
  assert.match(res.stdout, /^note {2}spec\/constraints\/text\.md differs from .*constraints\/text\.md/m);
  assert.match(res.stdout, /^doctor: all checks passed \(1 note\)$/m);
});

test('doctor: outside a git repository, and without git', (t) => {
  const r = repo({ git: false });
  t.after(() => r.cleanup());
  run(['--root', '.', 'init', '--target', textArg], r.dir);
  let res = run(['--root', '.', 'doctor'], r.dir);
  assert.equal(res.code, 1);
  // the temporary directory may itself sit inside a repository; then that is what doctor reports
  if (spawnSync('git', ['rev-parse'], { cwd: r.dir }).status !== 0) assert.match(res.stdout, /^FAIL {2}git version .*; but \. is not inside a git repository \(git init\)$/m);
  const c = spawnSync(process.execPath, [TOOL, '--root', '.', 'doctor'], { cwd: r.dir, encoding: 'utf8', env: { PATH: '' } });
  assert.equal(c.status, 1, c.stdout + c.stderr);
  assert.match(c.stdout, /^FAIL {2}git is not on the PATH/m);
  res = run(['--root', '.', 'doctor', '--target', textArg], r.dir);
  assert.equal(res.code, 2);
  assert.match(res.stderr, /unknown option --target for 'doctor'/);
});

test('doctor: the Node version check', () => {
  assert.ok(nodeAtLeast('v22.18.0', '22.18'));
  assert.ok(nodeAtLeast('v22.23.5', '22.18'));
  assert.ok(nodeAtLeast('v24.0.0', '22.18'));
  assert.ok(!nodeAtLeast('v22.17.9', '22.18'));
  assert.ok(!nodeAtLeast('v20.19.0', '22.18'));
  // the same minimum as the workflow's package.json
  const engines = (JSON.parse(fs.readFileSync(path.join(REPO, 'package.json'), 'utf8')) as { engines: { node: string } }).engines.node; // narrow: the workflow's package.json
  assert.equal(engines, `>=${MIN_NODE}`);
});

test('init and doctor appear in the usage text', () => {
  const r = run(['-h']);
  assert.match(r.stdout, /^ {2}init --target <name>=<module path>/m);
  assert.match(r.stdout, /^ {2}doctor {2,}/m);
});
