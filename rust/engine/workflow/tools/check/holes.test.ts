// Blocking holes (class default, `blocks` override with `blocks-reason`) and holes that span units (`applied`).
import assert from 'node:assert/strict';
import test from 'node:test';
import { blockingHoles, loadSpec } from '../specgraph.ts';
import { type Fixture, holeMd } from './fixture.ts';
import { makeTextFixture as makeFixture } from './text-fixture.ts';

function withFixture(files: Record<string, string>, fn: (f: Fixture) => void): void {
  const f = makeFixture(files);
  try {
    fn(f);
  } finally {
    f.cleanup();
  }
}

const blocking = (f: Fixture, id: string): string[] => blockingHoles(loadSpec(f.root), id).map((h) => h.id);

test('blocks: the class decides when blocks is absent', () => {
  withFixture(
    {
      'spec/holes/c1.md': holeMd('c1', { cls: 'contradiction' }),
      'spec/holes/c2.md': holeMd('c2', { cls: 'code-fault', about: ['alpha'] }),
      'spec/holes/n1.md': holeMd('n1', { cls: 'clarification' }),
      'spec/holes/n2.md': holeMd('n2', { cls: 'decision' }),
      'spec/holes/n3.md': holeMd('n3', { cls: 'check-gap' }),
      'spec/holes/n4.md': holeMd('n4', { cls: 'outside-contract' }),
      'spec/holes/n5.md': holeMd('n5', { cls: 'upstream-gap' }),
    },
    (f) => {
      const s = JSON.parse(f.run('status', '--json').stdout);
      assert.deepEqual(s.errors, []);
      const by = new Map(s.holes.map((h: { id: string; blocks: boolean; blocksDefault: boolean }) => [h.id, [h.blocks, h.blocksDefault]]));
      assert.deepEqual(Object.fromEntries(by), { c1: [true, true], c2: [true, true], n1: [false, false], n2: [false, false], n3: [false, false], n4: [false, false], n5: [false, false] });
      assert.deepEqual(blocking(f, 'alpha'), ['c1', 'c2']);
      assert.deepEqual(blocking(f, 'beta'), []);
      const r = f.run('lock', 'alpha');
      assert.equal(r.code, 1);
      assert.match(r.stderr, /refusing to lock alpha: blocking hole\(s\) open: c1, c2/);
      assert.match(f.run('status').stdout, /holes: 7 open \(.*\), 2 blocking;/);
      assert.match(f.run('holes').stdout, /^holes: 7 open, 2 blocking$/m);
      assert.match(f.run('holes').stdout, /^ {2}c1 +ALPHA-ADD-2 +BLOCKS +Hole c1$/m);
    },
  );
});

test('blocks: an explicit value equal to the class default needs no reason', () => {
  withFixture(
    {
      'spec/holes/c1.md': holeMd('c1', { cls: 'contradiction', blocks: 'true' }),
      'spec/holes/n1.md': holeMd('n1', { cls: 'clarification', blocks: 'false' }),
    },
    (f) => {
      assert.deepEqual(JSON.parse(f.run('status', '--json').stdout).errors, []);
      assert.deepEqual(blocking(f, 'alpha'), ['c1']);
    },
  );
});

test('blocks: an open hole overriding its class default needs blocks-reason', async (t) => {
  const cases: [string, Record<string, string>, RegExp][] = [
    ['blocking class set to false', { 'spec/holes/h.md': holeMd('h', { cls: 'contradiction', blocks: 'false' }) }, /spec\/holes\/h\.md:1: hole h has blocks: false, but a contradiction blocks by default \(the method's table\); add 'blocks-reason: <one line>' or drop 'blocks'/],
    ['non-blocking class set to true', { 'spec/holes/h.md': holeMd('h', { cls: 'decision', blocks: 'true' }) }, /hole h has blocks: true, but a decision does not block by default/],
    ['empty reason', { 'spec/holes/h.md': holeMd('h', { cls: 'code-fault', blocks: 'false', blocksReason: '' }) }, /hole h has blocks: false, but a code-fault blocks by default/],
  ];
  for (const [name, files, want] of cases) {
    await t.test(name, () => {
      withFixture(files, (f) => {
        const r = f.run('status');
        assert.equal(r.code, 1, r.stdout);
        assert.match(r.stdout, want);
        assert.match(r.stdout, /graph invalid/);
        assert.doesNotMatch(r.stdout, /README/);
      });
    });
  }
});

test('blocks: an override with blocks-reason is valid and uses the explicit value; resolved holes are not checked', () => {
  withFixture(
    {
      'spec/holes/c1.md': holeMd('c1', { cls: 'contradiction', blocks: 'false', blocksReason: 'only our own code can reach it' }),
      'spec/holes/d1.md': holeMd('d1', { cls: 'decision', blocks: 'true', blocksReason: 'security-relevant', about: ['BETA-DBL-1'] }),
      'spec/holes/r1.md': holeMd('r1', { cls: 'code-fault', blocks: 'false', status: 'resolved' }),
    },
    (f) => {
      const s = JSON.parse(f.run('status', '--json').stdout);
      assert.deepEqual(s.errors, []);
      const c1 = s.holes.find((h: { id: string }) => h.id === 'c1');
      assert.equal(c1.blocks, false);
      assert.equal(c1.blocksDefault, true);
      assert.equal(c1.blocksReason, 'only our own code can reach it');
      assert.deepEqual(blocking(f, 'alpha'), []);
      assert.deepEqual(blocking(f, 'beta'), ['d1']);
      const h = f.run('holes');
      assert.match(h.stdout, /^holes: 2 open, 1 blocking$/m);
      assert.match(h.stdout, /^ {2}c1 +ALPHA-ADD-2 +- +Hole c1\n {6}blocks: false \(only our own code can reach it\)$/m);
      assert.match(h.stdout, /^ {2}d1 +BETA-DBL-1 +BLOCKS +Hole d1\n {6}blocks: true \(security-relevant\)$/m);
      assert.match(f.run('status').stdout, /holes: 2 open \(1 contradiction, 1 decision\), 1 blocking; 1 resolved/);
    },
  );
});

test('applied: a blocking hole spanning units blocks only the pending units', () => {
  withFixture(
    {
      'spec/holes/s1.md': holeMd('s1', { cls: 'contradiction', about: ['ALPHA-ADD-1', 'BETA-DBL-1'] }),
      'spec/holes/s2.md': holeMd('s2', { cls: 'code-fault', about: ['alpha', 'beta'], applied: ['alpha'] }),
    },
    (f) => {
      const s = JSON.parse(f.run('status', '--json').stdout);
      assert.deepEqual(s.errors, []);
      const s2 = s.holes.find((h: { id: string }) => h.id === 's2');
      assert.deepEqual([s2.units, s2.applied, s2.pending], [['alpha', 'beta'], ['alpha'], ['beta']]);
      assert.deepEqual(blocking(f, 'alpha'), ['s1']);
      assert.deepEqual(blocking(f, 'beta'), ['s1', 's2']);
      const h = f.run('holes');
      assert.match(h.stdout, /^ {2}s1 +ALPHA-ADD-1, BETA-DBL-1 +BLOCKS +Hole s1\n {6}applied: -; pending: alpha, beta$/m);
      assert.match(h.stdout, /^ {2}s2 +alpha, beta +BLOCKS +Hole s2\n {6}applied: alpha; pending: beta$/m);
      const j = JSON.parse(f.run('holes', '--json').stdout);
      assert.deepEqual(j.holes.find((x: { id: string }) => x.id === 's2').pending, ['beta']);
      assert.match(f.run('status').stdout, /alpha .*\n.*note: cannot be locked while blocking hole\(s\) are open: s1\n/);
      // a hole touching one unit, without applied, shows no applied/pending line
      f.write('spec/holes/one.md', holeMd('one', { about: ['ALPHA-ADD-2'] }));
      assert.match(f.run('holes').stdout, /^ {2}one +ALPHA-ADD-2 +- +Hole one\n\n/m);
    },
  );
});

test('applied: covering every touched unit warns that the hole can be resolved', () => {
  withFixture({ 'spec/holes/s1.md': holeMd('s1', { cls: 'contradiction', about: ['ALPHA-ADD-1', 'beta'], applied: ['beta', 'alpha'] }) }, (f) => {
    const r = f.run('status');
    assert.equal(r.code, 0, r.stdout);
    assert.match(r.stdout, /warning: spec\/holes\/s1\.md:1: hole s1 is applied in every unit it touches \(alpha, beta\); it can be resolved/);
    assert.deepEqual(blocking(f, 'alpha'), []);
    assert.deepEqual(blocking(f, 'beta'), []);
    const h = f.run('holes');
    assert.match(h.stdout, /applied: beta, alpha; pending: -/);
    assert.match(h.stdout, /^warning: hole s1 is applied in every unit it touches \(alpha, beta\); it can be resolved$/m);
    // resolved: no warning
    f.write('spec/holes/s1.md', holeMd('s1', { cls: 'contradiction', about: ['ALPHA-ADD-1', 'beta'], applied: ['beta', 'alpha'], status: 'resolved' }));
    assert.doesNotMatch(f.run('status').stdout, /can be resolved/);
  });
});

test('applied: naming a unit the hole does not touch, or one twice, is a graph error', async (t) => {
  const cases: [string, Record<string, string>, RegExp][] = [
    ['unknown unit', { 'spec/holes/h.md': holeMd('h', { about: ['ALPHA-ADD-1', 'BETA-DBL-1'], applied: ['gamma'] }) }, /'applied' names 'gamma', which is not a unit this hole's 'about' touches \(alpha, beta\)/],
    ['untouched unit', { 'spec/holes/h.md': holeMd('h', { about: ['ALPHA-ADD-1'], applied: ['beta'] }) }, /'applied' names 'beta', which is not a unit this hole's 'about' touches \(alpha\)/],
    ['constraint requirement touches no unit', { 'spec/holes/h.md': holeMd('h', { about: ['TXT-1'], applied: ['alpha'] }) }, /'applied' names 'alpha', .*touches \(none\)/],
    ['twice', { 'spec/holes/h.md': holeMd('h', { about: ['alpha', 'beta'], applied: ['alpha', 'alpha'] }) }, /'applied' lists an entry twice/],
    ['not a list', { 'spec/holes/h.md': holeMd('h', { about: ['alpha', 'beta'], extra: 'applied: alpha\n' }) }, /'applied' must be a list/],
  ];
  for (const [name, files, want] of cases) {
    await t.test(name, () => {
      withFixture(files, (f) => {
        const r = f.run('status');
        assert.equal(r.code, 1, r.stdout);
        assert.match(r.stdout, want);
      });
    });
  }
});
