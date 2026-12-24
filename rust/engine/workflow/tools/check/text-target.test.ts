// End to end on a target that is neither of the reference ones: the example text target
// (workflow/examples/text-target/) is the only target configured, and the core is driven
// through the whole method with it: status, check, lock, hand-edit detection, staleness after a
// node edit, plan, the selective path (red-first, mutation of the changed lines, lock
// --selective), a clarification lock, a contract change and recheck, compare without the
// comparison capability, checks that never run, trace, and a dependency across two instances
// of the same target module.
import assert from 'node:assert/strict';
import { after, describe, test } from 'node:test';
import { loadSpec, readLock } from '../specgraph.ts';
import { gitCommitAll, mutateChanged, runIn } from './fixture.ts';
import { TEXT_E2E_FILES, TEXT_TARGET, makeTextFixture, textConfig } from './text-fixture.ts';

interface Status {
  nodes: { id: string; status: string; reasons: string[]; staleDeps: string[]; patches: number; changes: { changed: string[] } | null; target: string }[];
  errors: { message: string }[];
}

describe('text target, end to end', () => {
  const f = makeTextFixture(TEXT_E2E_FILES, { bare: true });
  // A two-requirement node: one changed requirement is half of it.
  f.write('spec/config.json', textConfig(['text'], { selective: { warnChanged: 1, maxChanged: 1 } }));
  after(() => f.cleanup());
  const status = (): Status => JSON.parse(f.run('--json', 'status').stdout) as Status;
  const of = (id: string): Status['nodes'][number] | undefined => status().nodes.find((n) => n.id === id);
  const editAlpha = (from: string, to: string): void => f.edit('spec/nodes/alpha.md', from, to);

  test('status: the units are missing; the project has only the text target, the default', () => {
    const s = status();
    assert.deepEqual(s.errors, []);
    assert.deepEqual(s.nodes.map((n) => [n.id, n.status, n.target]), [['alpha', 'missing', 'text'], ['beta', 'missing', 'text']]);
    const spec = loadSpec(f.root);
    assert.deepEqual([spec.targetList.map((t) => t.name), spec.defaultTarget], [['text'], 'text']);
  });

  test('check: TRACE-1..3 and TXT-1 pass, the checks run', () => {
    const r = f.run('check');
    assert.equal(r.code, 0, r.stdout);
    for (const row of [/pass {3}TXT-1 {5}text {11}line lengths/, /pass {3}TRACE-1 {3}traceability {3}check lines/, /pass {3}TRACE-2 /, /pass {3}TRACE-3 /, /pass {3}tests {5}text-checks {4}2\/2 passed, 0 failed/]) assert.match(r.stdout, row);
  });

  test('check: a long line fails TXT-1; an uncited requirement fails TRACE-1 and TRACE-2; a misplaced req-none fails TRACE-2', () => {
    f.write('gen/alpha/extra.txt', `${'x'.repeat(81)}\nreq-none: ALPHA-ADD-2 — it is a property\n`);
    f.edit('gen/beta/main.txt', 'req: BETA-DBL-1\n', '');
    f.edit('gen/beta/check/double.checks', 'BETA-DBL-1: ', 'skip BETA-DBL-1: ');
    const r = f.run('--json', 'check');
    assert.equal(r.code, 1);
    const units = (JSON.parse(r.stdout) as { units: { id: string; results: { id: string; status: string; findings: { file: string; message: string }[] }[] }[] }).units;
    const fails = (id: string): string[] => units.find((u) => u.id === id)?.results.filter((x) => x.status === 'fail').flatMap((x) => x.findings.map((g) => `${x.id} ${g.file} ${g.message}`)) ?? [];
    assert.deepEqual(fails('alpha'), ['TXT-1 gen/alpha/extra.txt line is 81 characters (at most 80)', 'TRACE-2 gen/alpha/extra.txt req-none: counts only in main.txt']);
    assert.deepEqual(fails('beta'), [
      'TRACE-1 spec/nodes/beta.md no check line in gen/beta/check/ cites BETA-DBL-1',
      'TRACE-2 spec/nodes/beta.md no req: BETA-DBL-1 in gen/beta/ (outside check/) and no req-none: in main.txt',
    ]);
    f.rm('gen/alpha/extra.txt');
    f.write('gen/beta/main.txt', 'req: BETA-DBL-1\ndouble returns add(x, x)\n');
    f.write('gen/beta/check/double.checks', 'BETA-DBL-1: contains add(x, x)\n');
  });

  test('lock: both units lock and are fresh; the lock records the unit files', () => {
    for (const id of ['alpha', 'beta']) {
      const r = f.run('lock', id);
      assert.equal(r.code, 0, r.stderr);
      assert.match(r.stdout, new RegExp(`locked gen/${id}/ \\(2 files, \\d tests passed; full lock\\)`));
    }
    const lock = readLock(f.root, 'alpha');
    assert.ok(lock !== null && lock !== 'invalid');
    assert.deepEqual(Object.keys(lock.files), ['check/add.checks', 'main.txt']);
    assert.deepEqual(status().nodes.map((n) => n.status), ['fresh', 'fresh']);
    gitCommitAll(f, 'locked');
  });

  test('hand-edit: a changed implementation file fails check and is drift in status', () => {
    const was = f.read('gen/alpha/main.txt');
    f.write('gen/alpha/main.txt', `${was}a hand edit\n`);
    const r = f.run('check', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /FAIL {3}HAND-EDIT -/);
    assert.match(r.stdout, /gen\/alpha\/main\.txt {2}modified/);
    assert.equal(of('alpha')?.status, 'drift');
    f.write('gen/alpha/main.txt', was);
    assert.equal(f.run('check', 'alpha').code, 0);
  });

  test('staleness: editing a requirement makes the unit stale-body with the changed ID; plan offers the selective path', () => {
    editAlpha('`add` is commutative\n  for all finite inputs.', '`add` is commutative\n  for all finite inputs, and associative.');
    const a = of('alpha');
    assert.equal(a?.status, 'stale-body');
    assert.deepEqual(a?.changes?.changed, ['ALPHA-ADD-2']);
    assert.equal(of('beta')?.status, 'recheck', 'a requirement edit is not a contract change: the dependant is rechecked, not stale-dep');
    const p = f.run('plan', 'alpha');
    assert.equal(p.code, 0);
    assert.match(p.stdout, /requirements changed: ALPHA-ADD-2/);
    assert.match(p.stdout, /checks to regenerate \(1\):\n {4}gen\/alpha\/check\/add\.checks:2 {2}ALPHA-ADD-2: contains commutative/);
    assert.match(p.stdout, /code to re-check \(1\):\n {4}gen\/alpha\/main\.txt:3 {2}req: ALPHA-ADD-2/);
    assert.match(p.stdout, /verdict: selective path available/);
  });

  test('selective path: red-first captures the change, the mutation of the changed lines kills, lock --selective counts a patch', async () => {
    f.edit('gen/alpha/check/add.checks', 'ALPHA-ADD-2: contains commutative', 'ALPHA-ADD-2: contains associative');
    const rf = f.run('redfirst', 'alpha');
    assert.equal(rf.code, 0, rf.stdout + rf.stderr);
    assert.match(rf.stdout, /FAIL {2}ALPHA-ADD-2: contains associative {2}\(gen\/alpha\/check\/add\.checks\)/);
    assert.match(rf.stdout, /verdict: captured — ALPHA-ADD-2 is captured by failing tests/);
    const early = f.run('lock', '--selective', 'alpha');
    assert.equal(early.code, 1);
    assert.match(early.stderr, /no implementation file differs from lock\.json/);
    f.edit('gen/alpha/main.txt', 'add is commutative\n', 'add is commutative and associative\n');
    const m = await mutateChanged(f, 'alpha');
    assert.equal(m.code, 0, m.stdout + m.stderr);
    const l = f.run('lock', '--selective', 'alpha');
    assert.equal(l.code, 0, l.stderr);
    assert.match(l.stdout, /mutation of the changed lines \(against HEAD \([0-9a-f]{12}\)\): the one changed-line mutant was killed/);
    assert.match(l.stdout, /locked gen\/alpha\/ \(\d files, 2 tests passed; selective patch 1 since the last full lock\)/);
    const a = of('alpha');
    assert.deepEqual([a?.status, a?.patches], ['fresh', 1]);
    assert.match(f.run('status').stdout, /alpha {2}fresh {7}1 selective patch since full lock/);
    gitCommitAll(f, 'patched');
  });

  test('clarification: a reworded requirement no check captures is locked with --clarification, the generation kept', () => {
    editAlpha('returns the sum of a and b.', 'returns the sum of a and b (a + b).');
    assert.equal(of('alpha')?.status, 'stale-body');
    const rf = f.run('redfirst', 'alpha');
    assert.equal(rf.code, 0, rf.stdout + rf.stderr);
    assert.match(rf.stdout, /verdict: not captured/);
    const l = f.run('lock', '--clarification', 'alpha');
    assert.equal(l.code, 0, l.stderr);
    assert.match(l.stdout, /clarification; generation unchanged: 1 selective patch since the last full lock/);
    assert.deepEqual([of('alpha')?.status, of('alpha')?.patches], ['fresh', 1]);
    gitCommitAll(f, 'clarified');
  });

  test('contract change: the dependant is stale-dep, plan asks for a full regeneration; after the lock, recheck makes it fresh', () => {
    editAlpha('returns a number and never fails.', 'returns a number and never fails; it is total.');
    assert.equal(of('alpha')?.status, 'stale-body');
    const b = of('beta');
    assert.deepEqual([b?.status, b?.staleDeps], ['stale-dep', ['alpha']]);
    const p = f.run('plan', 'alpha');
    assert.match(p.stdout, /verdict: full regeneration required/);
    const l = f.run('lock', 'alpha');
    assert.equal(l.code, 0, l.stderr);
    assert.match(l.stdout, /full lock/);
    assert.equal(of('beta')?.status, 'stale-dep');
    const rc = f.run('recheck', 'beta');
    assert.equal(rc.code, 0, rc.stdout + rc.stderr);
    assert.deepEqual(status().nodes.map((n) => n.status), ['fresh', 'fresh']);
    gitCommitAll(f, 'regenerated');
  });

  test('compare: without the comparison capability, cross-checks B and C run and A is skipped', async () => {
    f.edit('gen/alpha/main.txt', 'add returns the sum of a and b\n', 'add returns the sum of a and b, always\n');
    const r = await runIn(f, ['compare', 'alpha'], { minTimeoutMs: 4000 });
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /target text has no comparison cases: cross-check A and the bench were skipped/);
    f.edit('gen/alpha/main.txt', 'add returns the sum of a and b, always\n', 'add returns the sum of a and b\n');
    f.rm('gen/alpha/compare.json');
  });

  test('checks that never run: a stop line makes the checks after it not-run, and check fails', () => {
    f.write('gen/alpha/check/add.checks', `${f.read('gen/alpha/check/add.checks')}`.replace('ALPHA-ADD-2', 'stop\nALPHA-ADD-2'));
    const r = f.run('check', '--allow-unlocked-changes', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /FAIL {3}tests {5}text-checks {4}1\/1 passed, 0 failed; 1 declared check never ran/);
    assert.match(r.stdout, /not-run gen\/alpha\/check\/add\.checks: ALPHA-ADD-2: contains associative/);
    f.write('gen/alpha/check/add.checks', f.read('gen/alpha/check/add.checks').replace('stop\n', ''));
    assert.equal(f.run('check', 'alpha').code, 0);
  });

  test('trace: a requirement lists its implementation and check citations; a file lists what it cites', () => {
    const t = f.run('trace', 'ALPHA-ADD-2');
    assert.equal(t.code, 0);
    assert.match(t.stdout, /implementation \(1\):\n {2}gen\/alpha\/main\.txt:3\ntests \(1\):\n {2}gen\/alpha\/check\/add\.checks:2 {2}ALPHA-ADD-2: contains associative/);
    const p = f.run('trace', 'gen/alpha/main.txt:4');
    assert.equal(p.code, 0);
    assert.match(p.stdout, /gen\/alpha\/main\.txt:4: 1 requirement ID\(s\)\n {2}ALPHA-ADD-2 /);
  });

  test('two instances of one target module: a dependency across them is a graph error', () => {
    f.write('spec/config.json', textConfig(['text', 'text-b']));
    f.edit('spec/nodes/alpha.md', 'kind: behaviour\n', 'kind: behaviour\ntarget: text-b\n');
    const errors = loadSpec(f.root).errors.map((e) => `${e.file}: ${e.message}`);
    assert.ok(errors.includes("spec/nodes/beta.md: depends on 'alpha', a text-b unit: a text unit may depend on text units only"), errors.join('\n'));
    assert.equal(loadSpec(f.root).targetList.length, 2);
    assert.ok(TEXT_TARGET.endsWith('target.ts'));
  });
});
