// Gates that must hold for `fresh` to mean what it says, on the text target: a full lock over
// hand-edited code (drift), symlinks under a unit, constraint checks without the checks (check
// --no-tests), and the dependants' checks after every lock.
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import test from 'node:test';
import { readLock } from '../specgraph.ts';
import type { Fixture } from './fixture.ts';
import { makeTextFixture as makeFixture } from './text-fixture.ts';

/** beta's check reads alpha's text: beta restates alpha's add, and the two must agree. */
const BETA_USES_ALPHA = {
  'gen/beta/main.txt': 'uses add of alpha\nadd returns a + b\n\nreq: BETA-DBL-1\ndouble returns add(x, x)\n',
  'gen/beta/check/double.checks': 'BETA-DBL-1, TXT-1: agrees add returns\n',
};

function withFixture(fn: (f: Fixture) => void, files: Record<string, string> = {}): void {
  const f = makeFixture({ ...BETA_USES_ALPHA, ...files });
  try {
    fn(f);
  } finally {
    f.cleanup();
  }
}

const statusOf = (f: Fixture, id: string) => JSON.parse(f.run('status', '--json').stdout).nodes.find((n: { id: string }) => n.id === id);

test('drift: a hand edit of a locked unit with the node unchanged shows drift, not fresh; a full lock refuses it', () => {
  withFixture((f) => {
    assert.equal(f.run('lock', 'alpha').code, 0);
    assert.equal(f.run('lock', 'beta').code, 0);
    const before = f.read('gen/alpha/lock.json');
    f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns a + b (a hand edit)');
    const s = statusOf(f, 'alpha');
    assert.equal(s.status, 'drift');
    assert.deepEqual(s.reasons, ['files differ from lock: add.txt (modified)']);
    assert.match(f.run('status').stdout, /alpha\s+drift\s+files differ from lock: add\.txt \(modified\)/);
    assert.match(f.run('status').stdout, /summary: 0 missing, 0 stale-body, 0 stale-dep, 0 recheck, 1 drift, 1 fresh/);
    // check files count too
    f.edit('gen/alpha/add.txt', 'add returns a + b (a hand edit)', 'add returns a + b');
    assert.equal(statusOf(f, 'alpha').status, 'fresh');
    f.edit('gen/alpha/check/add.checks', 'ALPHA-ADD-1: contains a + b\n', 'ALPHA-ADD-1: contains a + b\nALPHA-ADD-1: contains add\n');
    assert.equal(statusOf(f, 'alpha').status, 'drift');
    f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns a + b (a hand edit)');
    const r = f.run('lock', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /^refusing to lock alpha: the node is unchanged since the lock and files differ from it: add\.txt \(modified\), check\/add\.checks \(modified\)\. Code is never fixed by hand; restore the locked files\. If they were regenerated under the unchanged node .*: lock --regenerated "<reason>" alpha\n$/);
    assert.equal(f.read('gen/alpha/lock.json'), before, 'the refused lock leaves the lock, and the patch counter, as they were');
    // a plan says what to do
    assert.match(f.run('plan', 'alpha').stdout, /it is drift \(files differ from lock: .*\), not stale-body: .*lock --regenerated "<reason>"/);
    // recheck does not wave it through either
    assert.match(f.run('recheck', 'alpha').stderr, /refusing to recheck alpha: it is drift/);
  });
});

test('drift: lock --regenerated "<reason>" records the reason, resets the generation, and is needed only under the unchanged node', () => {
  withFixture((f) => {
    assert.equal(f.run('lock', 'alpha').code, 0);
    const lock = JSON.parse(f.read('gen/alpha/lock.json'));
    lock.generation = { patches: 2, changed: ['ALPHA-ADD-1'] };
    f.write('gen/alpha/lock.json', JSON.stringify(lock, null, 2) + '\n');
    f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns a + b, always');
    assert.equal(f.run('lock', '--regenerated', '', 'alpha').code, 2, 'an empty reason is a usage error');
    assert.equal(f.run('lock', '--selective', '--regenerated', 'x', 'alpha').code, 2);
    const r = f.run('lock', '--regenerated', 'code-fault hole H-1: add was regenerated from the node', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /^regenerated under the unchanged node: code-fault hole H-1: add was regenerated from the node\n {2}files replaced since the previous lock: add\.txt \(modified\)\nlocked gen\/alpha\/ \(4 files, 3 tests passed; full lock, regenerated under the unchanged node\)\n/);
    const l = readLock(f.root, 'alpha');
    assert.ok(l !== null && l !== 'invalid');
    assert.equal(l.regenerated, 'code-fault hole H-1: add was regenerated from the node');
    assert.deepEqual(l.generation, { patches: 0, changed: [] });
    assert.equal(statusOf(f, 'alpha').status, 'fresh');
    // a lock without the field (every lock written before it existed) reads as null
    const l2 = JSON.parse(f.read('gen/alpha/lock.json'));
    delete l2.regenerated;
    f.write('gen/alpha/lock.json', JSON.stringify(l2));
    assert.equal((readLock(f.root, 'alpha') as { regenerated: unknown }).regenerated, null);
    f.write('gen/alpha/lock.json', JSON.stringify({ ...l2, regenerated: 3 }));
    assert.equal(readLock(f.root, 'alpha'), 'invalid');
    f.write('gen/alpha/lock.json', JSON.stringify(l2));
    // nothing differs: a plain relock is allowed, and the flag is not recorded
    const n = f.run('lock', '--regenerated', 'nothing to say', 'alpha');
    assert.equal(n.code, 0);
    assert.match(n.stdout, /^note: --regenerated not recorded/);
    assert.equal(JSON.parse(f.read('gen/alpha/lock.json')).regenerated, undefined);
    // the node changed: a full lock needs no declaration
    f.edit('spec/nodes/alpha.md', 'returns the sum of a and b.', 'returns the sum of a and b, exactly.');
    f.edit('gen/alpha/add.txt', 'add returns a + b, always', 'add returns a + b');
    assert.equal(f.run('lock', 'alpha').code, 0);
  });
});

/** Record on alpha's lock one selective patch that changed two requirements. */
function onePatch(f: Fixture): void {
  const lock = JSON.parse(f.read('gen/alpha/lock.json'));
  lock.generation = { patches: 1, changed: ['ALPHA-ADD-1', 'ALPHA-ADD-2'] };
  f.write('gen/alpha/lock.json', JSON.stringify(lock, null, 2) + '\n');
}
const generationOf = (f: Fixture) => JSON.parse(f.read('gen/alpha/lock.json')).generation;

test('drift: lock --regenerated with only check files added keeps the generation (a round of added checks patches no code)', () => {
  withFixture((f) => {
    assert.equal(f.run('lock', 'alpha').code, 0);
    onePatch(f);
    f.write('gen/alpha/check/adv-add.checks', 'ALPHA-ADD-1: contains add returns\n');
    const r = f.run('lock', '--regenerated', 'killing tests of a mutation round', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /^regenerated under the unchanged node: killing tests of a mutation round\n {2}files replaced since the previous lock: check\/adv-add\.checks \(added\)\nlocked gen\/alpha\/ \(5 files, 4 tests passed; full lock, checks changed under the unchanged node; generation unchanged: 1 selective patch since the last full lock\)\n/);
    assert.deepEqual(generationOf(f), { patches: 1, changed: ['ALPHA-ADD-1', 'ALPHA-ADD-2'] });
    assert.equal(JSON.parse(f.read('gen/alpha/lock.json')).regenerated, 'killing tests of a mutation round');
  });
});

test('drift: lock --regenerated with an implementation file changed as well resets the generation', () => {
  withFixture((f) => {
    assert.equal(f.run('lock', 'alpha').code, 0);
    onePatch(f);
    f.write('gen/alpha/check/adv-add.checks', 'ALPHA-ADD-1: contains add returns\n');
    f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns a + b, always');
    const r = f.run('lock', '--regenerated', 'code-fault hole H-1 and its killing test', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /\nlocked gen\/alpha\/ \(5 files, 4 tests passed; full lock, regenerated under the unchanged node\)\n/);
    assert.deepEqual(generationOf(f), { patches: 0, changed: [] });
  });
});

test('lock: a full lock of an unchanged unit with no file changed keeps the generation; an old lock without one still reads as 0', () => {
  withFixture((f) => {
    assert.equal(f.run('lock', 'alpha').code, 0);
    onePatch(f);
    let r = f.run('lock', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /^locked gen\/alpha\/ \(4 files, 3 tests passed; full lock, no file changed under the unchanged node; generation unchanged: 1 selective patch since the last full lock\)\n/);
    assert.deepEqual(generationOf(f), { patches: 1, changed: ['ALPHA-ADD-1', 'ALPHA-ADD-2'] });
    r = f.run('lock', '--regenerated', 'nothing to say', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.deepEqual(generationOf(f), { patches: 1, changed: ['ALPHA-ADD-1', 'ALPHA-ADD-2'] });
    // an old lock (no generation, no per-requirement hashes): the full lock writes generation 0, as before
    const old = JSON.parse(f.read('gen/alpha/lock.json'));
    delete old.generation;
    delete old.requirements;
    delete old.sections;
    f.write('gen/alpha/lock.json', JSON.stringify(old, null, 2) + '\n');
    r = f.run('lock', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /^locked gen\/alpha\/ \(4 files, 3 tests passed; full lock\)\n/);
    assert.deepEqual(generationOf(f), { patches: 0, changed: [] });
    assert.ok(JSON.parse(f.read('gen/alpha/lock.json')).requirements !== undefined);
  });
});

test('symlinks: a symlink under a unit fails the check, so the unit cannot be locked', () => {
  withFixture((f) => {
    const outside = path.join(f.root, 'outside.txt');
    fs.writeFileSync(outside, 'add returns a + b\n');
    f.write('gen/alpha/add.txt', 'req: ALPHA-ADD-1, ALPHA-ADD-2\nadd is in impl.txt\n');
    fs.symlinkSync(outside, path.join(f.root, 'gen/alpha/impl.txt'));
    let r = f.run('check', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /FAIL {3}SYMLINK {3}- {14}a unit holds no symlinks \(they are neither hashed nor checked\)\n {11}gen\/alpha\/impl\.txt {2}symlink\n/);
    assert.match(f.run('lock', 'alpha').stderr, /refusing to lock alpha: check failed/);
    assert.equal(f.exists('gen/alpha/lock.json'), false);
    // a symlinked directory, in check/ too
    fs.rmSync(path.join(f.root, 'gen/alpha/impl.txt'));
    f.write('gen/alpha/add.txt', 'req: ALPHA-ADD-1, ALPHA-ADD-2\nadd returns a + b\n');
    fs.mkdirSync(path.join(f.root, 'elsewhere'));
    fs.symlinkSync(path.join(f.root, 'elsewhere'), path.join(f.root, 'gen/alpha/check/more'), 'dir');
    r = f.run('check', 'alpha', '--no-tests');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /gen\/alpha\/check\/more {2}symlink/);
    fs.rmSync(path.join(f.root, 'gen/alpha/check/more'));
    assert.equal(f.run('check', 'alpha').code, 0);
  });
});

test('check --no-tests: the constraint checks only; nothing in check/ runs and no test name is printed', () => {
  withFixture((f) => {
    f.edit('gen/alpha/check/add.checks', 'ALPHA-ADD-1: contains a + b', 'ALPHA-ADD-1: contains a - b');
    const full = f.run('check', 'alpha');
    assert.equal(full.code, 1);
    assert.match(full.stdout, /ALPHA-ADD-1: contains a - b/);
    const r = f.run('check', 'alpha', '--no-tests');
    assert.equal(r.code, 0, r.stdout);
    assert.doesNotMatch(r.stdout, /ALPHA-ADD-1: contains a - b|assertion/);
    assert.match(r.stdout, /pass {3}tests {5}text-checks {4}skipped/);
    // a constraint failure still fails it
    f.edit('gen/alpha/add.txt', 'add returns a + b', `add returns a + b ${'and so on '.repeat(8)}`);
    const t = f.run('check', 'alpha', '--no-tests');
    assert.equal(t.code, 1);
    assert.match(t.stdout, /FAIL {3}TXT-1/);
  });
});

test('dependants: after a lock, the checks of every locked unit that depends on it run; a failure exits 1 and names it', () => {
  withFixture((f) => {
    assert.equal(f.run('lock', 'alpha').code, 0);
    let r = f.run('lock', 'beta');
    assert.equal(r.code, 0);
    assert.doesNotMatch(r.stdout, /depend on beta/, 'no dependants, nothing run');
    r = f.run('lock', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /checks of the locked units that depend on alpha \(1\):\n {2}beta {2}pass {2}\(1\/1 passed, 0 failed\)\n$/);
    // alpha regenerated under its unchanged node: its own checks pass, beta's do not
    f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns a + b\nadd returns 9 for 4 and 4');
    r = f.run('lock', '--regenerated', 'code-fault hole H-2', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /locked gen\/alpha\//, 'the lock is written');
    assert.match(r.stdout, /checks of the locked units that depend on alpha \(1\):\n {2}beta {2}FAILED {2}\(0\/1 passed, 1 failed\)\n/);
    assert.match(r.stderr, /^lock written, but the checks of 1 dependant of alpha fail against it: beta\. .*run check beta/m);
    assert.equal(statusOf(f, 'alpha').status, 'fresh');
    assert.equal(f.run('check', 'beta').code, 1);
  });
});

test('dependants: transitive, in build order; units without a lock are not run', () => {
  withFixture(
    (f) => {
      assert.equal(f.run('lock', 'alpha').code, 0);
      assert.equal(f.run('lock', 'beta').code, 0);
      // gamma has no lock yet: not run
      let r = f.run('lock', 'alpha');
      assert.match(r.stdout, /depend on alpha \(1\):\n {2}beta /);
      assert.equal(f.run('lock', 'gamma').code, 0);
      r = f.run('lock', 'alpha');
      assert.equal(r.code, 0, r.stdout + r.stderr);
      assert.match(r.stdout, /checks of the locked units that depend on alpha \(2\):\n {2}beta {3}pass .*\n {2}gamma {2}pass /);
    },
    {
      'spec/nodes/gamma.md': `---
id: gamma
kind: behaviour
depends: [beta]
upstream: []
---
# Gamma

Quadruples.

## Contract
\`\`\`ts
export function quad(x: number): number;
\`\`\`

## Requirements
- **GAMMA-Q-1** \`quad(x)\` returns \`double(double(x))\`.

## Vectors
- see tests

## Decisions
None.

## Open questions
None.
`,
      'gen/gamma/main.txt': 'uses double of beta\n\nreq: GAMMA-Q-1\nquad returns double(double(x))\n',
      'gen/gamma/check/quad.checks': 'GAMMA-Q-1, TXT-1: contains double(double(x))\n',
    },
  );
});
