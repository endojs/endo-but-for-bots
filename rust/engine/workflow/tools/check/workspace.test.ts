// Workspaces and provenance (tools/workspace.ts), on the example text target: what each role's
// view holds and lacks, what collect accepts and refuses, the provenance record it writes, what
// lock and status --json say of the blind split, and a round trip over a two-unit project.
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { after, describe, test } from 'node:test';
import { sha256 } from '../specgraph.ts';
import { MANIFEST, readProvenance, treeFiles, viewHash } from '../workspace.ts';
import { type Fixture, REPO, decisionMd, holeMd, workDir } from './fixture.ts';
import { TEXT_E2E_FILES, makeTextFixture, textConfig } from './text-fixture.ts';

/** The directories the workspaces of this file were made in, removed at the end. */
const made: string[] = [];
after(() => {
  for (const d of made) fs.rmSync(d, { recursive: true, force: true });
});

/** A fresh directory outside the fixture project, for a workspace (it must not exist yet). */
function outside(name: string): string {
  const d = workDir();
  made.push(d);
  return path.join(d, name);
}

const held = (dir: string): string[] => Object.keys(treeFiles(dir)).sort();
const read = (dir: string, rel: string): string => fs.readFileSync(path.join(dir, rel), 'utf8');
const write = (dir: string, rel: string, text: string): void => {
  fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true });
  fs.writeFileSync(path.join(dir, rel), text);
};

interface Split {
  recorded: boolean;
  missing: string[];
  changed: string[];
  notBlind: { file: string; role: string; held: string[] }[];
}
const splitOf = (f: Fixture, id: string): Split | null => {
  const s = JSON.parse(f.run('--json', 'status').stdout) as { nodes: { id: string; blindSplit: Split | null }[] };
  return s.nodes.find((n) => n.id === id)?.blindSplit ?? null;
};

/** Make the workspace of `role` for `unit`, asserting it was made. */
function workspace(f: Fixture, role: string, unit: string, ...more: string[]): string {
  const dir = outside(role);
  const r = f.run('workspace', role, unit, '--out', dir, ...more);
  assert.equal(r.code, 0, r.stderr);
  assert.equal(r.stderr, '');
  return dir;
}

describe('workspace: what each role may read', () => {
  const f = makeTextFixture({
    'spec/decisions/beta-doubling.md': decisionMd('beta-doubling', { affects: ['BETA-DBL-1'] }),
    'spec/decisions/alpha-only.md': decisionMd('alpha-only', { affects: ['ALPHA-ADD-1'] }),
    'spec/holes/beta-0001.md': holeMd('beta-0001', { about: ['BETA-DBL-1'], status: 'resolved', evidence: ['spec/holes/evidence/beta/probe.checks'] }),
    'spec/holes/alpha-0001.md': holeMd('alpha-0001', { about: ['ALPHA-ADD-2'], status: 'resolved' }),
    'spec/holes/evidence/beta/probe.checks': 'BETA-DBL-1: contains add\n',
    'gen/beta/mutation.json': '{}\n',
  });
  after(() => f.cleanup());

  test('implementer: the node, its dependency\'s contract, the constraints, linked decisions, the dependency\'s implementation; nothing of the unit', () => {
    const ws = workspace(f, 'implementer', 'beta');
    assert.deepEqual(held(ws), [
      'context/README.md',
      'context/briefs/implementer.md',
      'context/decisions/beta-doubling.md',
      'context/method/README.md',
      'context/target/README.md',
      'gen/alpha/add.txt',
      'gen/alpha/main.txt',
      'gen/alpha/types.txt',
      'spec/config.json',
      'spec/constraints/text.md',
      'spec/constraints/traceability.md',
      'spec/nodes/alpha.md',
      'spec/nodes/beta.md',
    ]);
    assert.equal(read(ws, 'spec/nodes/beta.md'), f.read('spec/nodes/beta.md'));
    // The dependency's node: its contract, not its requirements.
    const alpha = read(ws, 'spec/nodes/alpha.md');
    assert.match(alpha, /## Contract\n```ts\nexport function add/);
    assert.doesNotMatch(alpha, /ALPHA-ADD-1/);
    // The manifest records what the view held; the tool runs there on a valid graph.
    const m = JSON.parse(read(ws, MANIFEST)) as { role: string; unit: string; view: string; files: Record<string, string> };
    assert.deepEqual([m.role, m.unit, Object.keys(m.files).sort()], ['implementer', 'beta', held(ws)]);
    assert.equal(m.view, viewHash(m.files));
    const st = f.run('--root', ws, 'status');
    assert.equal(st.code, 0, st.stdout + st.stderr);
    assert.match(st.stdout, /beta +missing/);
  });

  test('check writer: the same spec material and the unit\'s checks; none of its implementation', () => {
    const ws = workspace(f, 'check-writer', 'beta');
    const files = held(ws);
    assert.ok(files.includes('gen/beta/check/double.checks'));
    assert.ok(files.includes('spec/nodes/alpha.md') && files.includes('context/decisions/beta-doubling.md') && files.includes('context/briefs/check-writer.md'));
    assert.deepEqual(files.filter((p) => p.startsWith('gen/beta/') && !p.startsWith('gen/beta/check/')), []);
    assert.ok(!files.includes('gen/alpha/check/add.checks'));
  });

  test('selective implementer: the unit\'s implementation, never its checks; port-tests: the checks and the unit\'s hole evidence', () => {
    const sc = held(workspace(f, 'selective-code', 'beta'));
    assert.ok(sc.includes('gen/beta/main.txt'));
    assert.deepEqual(sc.filter((p) => p.startsWith('gen/beta/check/') || p === 'gen/beta/mutation.json'), []);
    const pt = held(workspace(f, 'port-tests', 'beta'));
    assert.ok(pt.includes('gen/beta/check/double.checks') && pt.includes('context/spec/holes/evidence/beta/probe.checks'));
    assert.ok(!pt.includes('gen/beta/main.txt'));
  });

  test('adversaries: everything about the unit; adjudication: the node, the hole records and mutation.json, no other generated file', () => {
    const adv = held(workspace(f, 'adversary-code', 'beta'));
    for (const p of ['gen/beta/main.txt', 'gen/beta/check/double.checks', 'gen/beta/mutation.json', 'gen/alpha/check/add.checks', 'spec/holes/alpha-0001.md', 'spec/decisions/alpha-only.md']) assert.ok(adv.includes(p), p);
    const adj = workspace(f, 'adjudication-review', 'beta');
    const files = held(adj);
    assert.deepEqual(files.filter((p) => p.startsWith('gen/')), ['gen/beta/mutation.json']);
    assert.ok(files.includes('context/holes/beta-0001.md') && files.includes('context/spec/holes/evidence/beta/probe.checks'));
    assert.ok(!files.includes('context/holes/alpha-0001.md'));
    assert.ok(files.includes('context/decisions/beta-doubling.md') && !files.includes('context/decisions/upstream'));
    // --holes narrows the hole records to those given.
    const narrow = held(workspace(f, 'adjudication-review', 'alpha', '--holes', 'alpha-0001'));
    assert.deepEqual(narrow.filter((p) => p.startsWith('context/holes/')), ['context/holes/alpha-0001.md']);
  });

  test('refusals: a directory inside the project, a non-empty one, an unknown role or unit', () => {
    assert.match(f.run('workspace', 'implementer', 'beta', '--out', path.join(f.root, 'ws')).stderr, /inside the project/);
    const full = outside('full');
    write(full, 'x', 'x');
    assert.match(f.run('workspace', 'implementer', 'beta', '--out', full).stderr, /not an empty directory/);
    assert.equal(f.run('workspace', 'writer', 'beta', '--out', outside('w')).code, 2);
    assert.match(f.run('workspace', 'implementer', 'gamma', '--out', outside('w')).stderr, /no behaviour node 'gamma'/);
    assert.match(f.run('workspace', 'implementer', 'beta', '--out', outside('w'), '--holes', 'beta-0001').stderr, /--holes is for the adjudication-review role/);
  });
});

describe('workspace: a target\'s briefs, addendum or replacement', () => {
  const f = makeTextFixture();
  after(() => f.cleanup());
  // The text target, copied into the project with briefs of its own.
  const tdir = path.join(f.root, 'targets', 'text');
  fs.cpSync(path.join(REPO, 'examples', 'text-target'), tdir, { recursive: true });
  write(tdir, 'briefs/implementer.md', '# Addendum for target `text`: IMPLEMENTER\n');
  write(tdir, 'briefs/maker.md', '# Brief: CHECK MAKER\n\n**Replaces** `check-writer.md` (and, narrowed,\n`selective-checks.md`) for this target.\n');
  f.write('spec/config.json', JSON.stringify({ targets: { text: 'targets/text/target.ts' }, defaultTarget: 'text' }));

  test('an addendum joins the general brief; a replacement takes its place; the config names the module by its absolute path', () => {
    const impl = workspace(f, 'implementer', 'alpha');
    assert.deepEqual(held(impl).filter((p) => p.includes('briefs/')), ['context/briefs/implementer.md', 'context/target/briefs/implementer.md']);
    for (const role of ['check-writer', 'selective-checks']) {
      assert.deepEqual(held(workspace(f, role, 'alpha')).filter((p) => p.includes('briefs/')), ['context/target/briefs/maker.md'], role);
    }
    assert.deepEqual(JSON.parse(read(impl, 'spec/config.json')), { targets: { text: path.join(tdir, 'target.ts') }, defaultTarget: 'text' });
  });
});

describe('collect: only what the role writes, and its provenance', () => {
  const f = makeTextFixture();
  after(() => f.cleanup());
  const brief = outside('brief.md');
  fs.writeFileSync(brief, 'the filled-in brief\n');

  test('a change outside the role\'s files refuses the collection, and lists every one', () => {
    const ws = workspace(f, 'implementer', 'beta');
    write(ws, 'gen/beta/main.txt', 'req: BETA-DBL-1\ndouble returns add(x, x)\n');
    write(ws, 'gen/beta/check/peek.checks', 'BETA-DBL-1: contains add\n');
    fs.appendFileSync(path.join(ws, 'spec/nodes/beta.md'), '\nedited\n');
    fs.rmSync(path.join(ws, 'gen/alpha/types.txt'));
    const was = f.read('gen/beta/main.txt');
    const r = f.run('collect', 'implementer', 'beta', '--from', ws);
    assert.equal(r.code, 1);
    assert.deepEqual(r.stderr.split('\n').slice(0, 3), ['  gen/alpha/types.txt (removed)', '  gen/beta/check/peek.checks (added)', '  spec/nodes/beta.md (modified)']);
    assert.match(r.stderr, /refusing to collect implementer beta: files outside what implementer writes \(gen\/beta\/ outside check\/\) changed in the workspace; nothing was collected/);
    assert.equal(f.read('gen/beta/main.txt'), was);
    assert.equal(f.exists('gen/beta/provenance.json'), false);
  });

  test('the workspace of another role or unit, a role that writes nothing, a directory not made by workspace: refused', () => {
    const ws = workspace(f, 'check-writer', 'beta');
    assert.match(f.run('collect', 'implementer', 'beta', '--from', ws).stderr, /is the workspace of check-writer for beta, not of implementer for beta/);
    assert.match(f.run('collect', 'check-writer', 'alpha', '--from', ws).stderr, /not of check-writer for alpha/);
    assert.match(f.run('collect', 'adversary-code', 'beta', '--from', ws).stderr, /adversary-code writes nothing in the project/);
    assert.match(f.run('collect', 'implementer', 'beta', '--from', outside('none')).stderr, /has no specgraph-workspace\.json/);
  });

  test('the record: per file its hash, the role, the model, the brief\'s hash, the view and the time; a later collect of the other role adds to it', () => {
    const impl = workspace(f, 'implementer', 'beta');
    const text = 'req: BETA-DBL-1\ndouble returns add(x, x)\n';
    write(impl, 'gen/beta/main.txt', text);
    write(impl, 'gen/beta/notes.txt', 'nothing\n');
    const before = Date.now();
    const r = f.run('collect', 'implementer', 'beta', '--from', impl, '--model', 'model-a', '--brief', brief);
    assert.equal(r.code, 0, r.stderr);
    assert.match(r.stdout, /^collected 2 implementation files of beta from .* \(implementer\): main\.txt, notes\.txt$/m);
    assert.equal(f.read('gen/beta/notes.txt'), 'nothing\n');
    const p = readProvenance(f.root, 'beta');
    assert.ok(p !== null && p !== 'invalid');
    const m = JSON.parse(read(impl, MANIFEST)) as { files: Record<string, string>; created: string };
    const e = p.files['main.txt'];
    assert.ok(e !== undefined);
    assert.deepEqual({ ...e, at: '' }, { sha256: sha256(text), role: 'implementer', model: 'model-a', brief: sha256('the filled-in brief\n'), view: viewHash(m.files), at: '' });
    assert.ok(Date.parse(e.at) >= before - 1000 && Date.parse(e.at) <= Date.now());
    assert.deepEqual(p.views[e.view], { role: 'implementer', unit: 'beta', created: m.created, files: m.files });
    assert.deepEqual(Object.keys(p.views[e.view]?.files ?? {}).filter((x) => x.startsWith('gen/beta/')), []);
    // The check writer's collect adds its files; the implementer's entries stay.
    const chk = workspace(f, 'check-writer', 'beta');
    write(chk, 'gen/beta/check/double.checks', 'BETA-DBL-1: contains add(x, x)\n');
    write(chk, 'gen/beta/check/more.checks', 'BETA-DBL-1: has double returns add(x, x)\n');
    const c = f.run('collect', 'check-writer', 'beta', '--from', chk, '--model', 'model-b');
    assert.equal(c.code, 0, c.stderr);
    const q = readProvenance(f.root, 'beta');
    assert.ok(q !== null && q !== 'invalid');
    assert.deepEqual(Object.entries(q.files).map(([k, x]) => [k, x.role, x.model, x.brief]), [
      ['check/double.checks', 'check-writer', 'model-b', null],
      ['check/more.checks', 'check-writer', 'model-b', null],
      ['main.txt', 'implementer', 'model-a', sha256('the filled-in brief\n')],
      ['notes.txt', 'implementer', 'model-a', sha256('the filled-in brief\n')],
    ]);
    assert.equal(Object.keys(q.views).length, 2);
    // A selective implementer that removes a file and keeps another: the kept one keeps its entry.
    const sel = workspace(f, 'selective-code', 'beta');
    fs.rmSync(path.join(sel, 'gen/beta/notes.txt'));
    const s = f.run('collect', 'selective-code', 'beta', '--from', sel);
    assert.equal(s.code, 0, s.stderr);
    assert.match(s.stdout, /removed from gen\/beta\/: notes\.txt/);
    assert.equal(f.exists('gen/beta/notes.txt'), false);
    const after2 = readProvenance(f.root, 'beta');
    assert.ok(after2 !== null && after2 !== 'invalid');
    assert.deepEqual(Object.keys(after2.files), ['check/double.checks', 'check/more.checks', 'main.txt']);
    assert.equal(after2.files['main.txt']?.role, 'implementer');
  });
});

describe('lock: the blind split, recorded, missing or not blind; never a refusal', () => {
  test('a project without provenance locks as before, with a warning naming the files', () => {
    const f = makeTextFixture();
    try {
      const r = f.run('lock', 'alpha');
      assert.equal(r.code, 0, r.stderr);
      assert.match(r.stderr, /^warning: blind split not recorded: no provenance for add\.txt, check\/add\.checks, main\.txt, types\.txt \(made outside workspace and collect\)$/m);
      assert.doesNotMatch(r.stdout, /blind split/);
      const s = splitOf(f, 'alpha');
      assert.deepEqual([s?.recorded, s?.missing], [false, ['add.txt', 'check/add.checks', 'main.txt', 'types.txt']]);
      assert.equal(splitOf(f, 'beta')?.recorded, false);
    } finally {
      f.cleanup();
    }
  });

  test('a view that held the other side\'s files is reported, by file and role; a file changed since collected too', () => {
    const f = makeTextFixture();
    try {
      const ws = workspace(f, 'implementer', 'alpha');
      // A view prepared by hand: the unit's check file put in, and the manifest made to say so.
      write(ws, 'gen/alpha/check/add.checks', f.read('gen/alpha/check/add.checks'));
      const m = JSON.parse(read(ws, MANIFEST)) as { files: Record<string, string> };
      m.files['gen/alpha/check/add.checks'] = sha256(f.read('gen/alpha/check/add.checks'));
      write(ws, MANIFEST, JSON.stringify(m));
      for (const x of ['add.txt', 'main.txt', 'types.txt']) write(ws, `gen/alpha/${x}`, f.read(`gen/alpha/${x}`));
      const c = f.run('collect', 'implementer', 'alpha', '--from', ws);
      assert.equal(c.code, 0, c.stderr);
      assert.match(c.stderr, /warning: the view this was produced from held files of the other side: gen\/alpha\/check\/add\.checks/);
      const cw = workspace(f, 'check-writer', 'alpha');
      assert.equal(f.run('collect', 'check-writer', 'alpha', '--from', cw).code, 0);
      // The check writer carried its file over unchanged: it has no entry of its own.
      const r = f.run('lock', 'alpha');
      assert.equal(r.code, 0, r.stderr);
      assert.match(r.stderr, /warning: blind split not recorded: no provenance for check\/add\.checks/);
      for (const x of ['add.txt', 'main.txt', 'types.txt']) assert.match(r.stderr, new RegExp(`warning: blind split: the view implementer produced ${x.replace('.', '\\.')} from was not blind: it held gen/alpha/check/add\\.checks`));
      const s = splitOf(f, 'alpha');
      assert.deepEqual(s?.notBlind.map((n) => [n.file, n.role, n.held]), [['add.txt', 'implementer', ['gen/alpha/check/add.checks']], ['main.txt', 'implementer', ['gen/alpha/check/add.checks']], ['types.txt', 'implementer', ['gen/alpha/check/add.checks']]]);
      f.write('gen/alpha/types.txt', 'Pair is two numbers, edited\n');
      assert.deepEqual(splitOf(f, 'alpha')?.changed, ['types.txt']);
    } finally {
      f.cleanup();
    }
  });
});

describe('round trip: workspaces for both roles, collect both, check, lock, over a unit and its dependant', () => {
  const f = makeTextFixture({ 'spec/nodes/alpha.md': TEXT_E2E_FILES['spec/nodes/alpha.md'] ?? '', 'spec/nodes/beta.md': TEXT_E2E_FILES['spec/nodes/beta.md'] ?? '' }, { bare: true });
  f.write('spec/config.json', textConfig());
  after(() => f.cleanup());

  for (const unit of ['alpha', 'beta']) {
    test(`${unit}: blind workspaces, collected, checked and locked: blind split recorded`, () => {
      const impl = workspace(f, 'implementer', unit);
      const chk = workspace(f, 'check-writer', unit);
      for (const [rel, text] of Object.entries(TEXT_E2E_FILES)) {
        if (!rel.startsWith(`gen/${unit}/`)) continue;
        // Each agent writes only into its own workspace, and only its own side.
        write(rel.includes('/check/') ? chk : impl, rel, text);
      }
      if (unit === 'beta') {
        // The dependant's implementer sees alpha's implementation as collected, not alpha's checks.
        assert.ok(held(impl).includes('gen/alpha/main.txt'));
        assert.ok(!held(impl).some((p) => p.startsWith('gen/alpha/check/')));
      }
      // The implementer runs the constraint checks in its workspace (the checks are not there).
      const own = f.run('--root', impl, 'check', unit, '--no-tests', '--allow-unlocked-changes');
      assert.match(own.stdout, /pass {3}TRACE-2 /);
      assert.match(own.stdout, /FAIL {3}TRACE-1 /);
      for (const [role, dir] of [['implementer', impl], ['check-writer', chk]] as const) {
        const c = f.run('collect', role, unit, '--from', dir, '--model', `model-${role}`);
        assert.equal(c.code, 0, c.stderr);
      }
      const ck = f.run('check', unit);
      assert.equal(ck.code, 0, ck.stdout);
      const l = f.run('lock', unit);
      assert.equal(l.code, 0, l.stderr);
      assert.match(l.stdout, /^blind split: recorded \(1 implementation file, 1 check file; no view held the other side's files\)$/m);
      assert.doesNotMatch(l.stderr, /blind split/);
      assert.equal(splitOf(f, unit)?.recorded, true);
      // The record is outside the lock's hashes.
      assert.ok(!f.read(`gen/${unit}/lock.json`).includes('provenance.json'));
    });
  }

  test('both units fresh; check passes over the project', () => {
    const s = JSON.parse(f.run('--json', 'status').stdout) as { nodes: { id: string; status: string }[] };
    assert.deepEqual(s.nodes.map((n) => [n.id, n.status]), [['alpha', 'fresh'], ['beta', 'fresh']]);
    assert.equal(f.run('check').code, 0);
  });
});
