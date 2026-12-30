import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import * as path from 'node:path';
import test from 'node:test';
import { ALPHA_MD, type Fixture, REPO } from './fixture.ts';
import { TEXT_GOOD_FILES, makeTextFixture as makeFixture } from './text-fixture.ts';

test('status: no behaviour nodes is valid and says so', () => {
  const f = makeFixture({}, { bare: true });
  try {
    const r = f.run('status');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /behaviour nodes: 0/);
    assert.match(r.stdout, /build order: \(none\)/);
    const j = f.run('status', '--json');
    assert.equal(j.code, 0);
    const parsed: unknown = JSON.parse(j.stdout);
    assert.deepEqual(parsed !== null && typeof parsed === 'object' && 'nodes' in parsed ? parsed.nodes : null, []);
  } finally {
    f.cleanup();
  }
});

test('status: missing (no dir / no lock), fresh, stale-body, stale-dep', () => {
  const f = makeFixture();
  try {
    f.rm('gen/beta');
    let r = f.run('status', '--json');
    let s = JSON.parse(r.stdout);
    assert.equal(r.code, 0);
    assert.deepEqual(s.order, ['alpha', 'beta']);
    assert.equal(s.nodes[0].status, 'missing');
    assert.deepEqual(s.nodes[0].reasons, ['no lock.json']);
    assert.equal(s.nodes[1].status, 'missing');
    assert.deepEqual(s.nodes[1].reasons, ['no gen/beta/']);

    // regenerate beta and lock both
    f.write('gen/beta/main.txt', TEXT_GOOD_FILES['gen/beta/main.txt'] ?? '');
    f.write('gen/beta/check/double.checks', TEXT_GOOD_FILES['gen/beta/check/double.checks'] ?? '');
    assert.equal(f.run('lock', 'alpha').code, 0);
    assert.equal(f.run('lock', 'beta').code, 0);
    s = JSON.parse(f.run('status', '--json').stdout);
    assert.deepEqual(s.nodes.map((n: { status: string }) => n.status), ['fresh', 'fresh']);

    // alpha body change outside the contract: alpha stale-body, beta to be rechecked, not stale-dep
    f.edit('spec/nodes/alpha.md', 'Adds numbers.', 'Adds two numbers.');
    s = JSON.parse(f.run('status', '--json').stdout);
    assert.equal(s.nodes[0].status, 'stale-body');
    assert.equal(s.nodes[1].status, 'recheck');
    assert.deepEqual(s.nodes[1].staleDeps, []);
    assert.deepEqual(s.nodes[1].recheckDeps, ['alpha']);

    // alpha contract change: beta stale-dep naming alpha
    f.edit('spec/nodes/alpha.md', '`add` never throws.', '`add` never throws and never allocates.');
    r = f.run('status', '--json');
    s = JSON.parse(r.stdout);
    assert.equal(s.nodes[0].status, 'stale-body');
    assert.equal(s.nodes[1].status, 'stale-dep');
    assert.deepEqual(s.nodes[1].staleDeps, ['alpha']);
    const text = f.run('status').stdout;
    assert.match(text, /beta\s+stale-dep\s+alpha: contract changed/);
    assert.match(text, /to \(re\)generate, in order: alpha$/m);
    assert.match(text, /to recheck once their dependencies are fresh \(a dependency's contract changed; run recheck, regenerate what fails\): beta/);

    // hand edits to a locked unit are reported as a note
    f.write('gen/beta/extra.txt', 'more\n');
    s = JSON.parse(f.run('status', '--json').stdout);
    assert.match(s.nodes[1].notes.join('\n'), /extra\.txt \(added\)/);
  } finally {
    f.cleanup();
  }
});

test('status: whitespace after the contract does not make dependents stale-dep (they are only rechecked)', () => {
  const f = makeFixture();
  try {
    assert.equal(f.run('lock', 'alpha').code, 0);
    assert.equal(f.run('lock', 'beta').code, 0);
    f.edit('spec/nodes/alpha.md', '`add` never throws.\n', '`add` never throws.\n\n\n');
    const s = JSON.parse(f.run('status', '--json').stdout);
    assert.equal(s.nodes[0].status, 'stale-body');
    assert.equal(s.nodes[1].status, 'recheck');
    assert.deepEqual(s.nodes[1].staleDeps, []);
  } finally {
    f.cleanup();
  }
});

test('status: graph validation errors exit non-zero', async (t) => {
  const cases: [string, (f: Fixture) => void, RegExp][] = [
    ['unknown depends', (f) => f.edit('spec/nodes/beta.md', 'depends: [alpha]', 'depends: [alpha, gamma]'), /depends on 'gamma', which is unknown/],
    ['cycle', (f) => f.edit('spec/nodes/alpha.md', 'depends: []', 'depends: [beta]'), /dependency cycle: alpha -> beta -> alpha/],
    [
      'duplicate id',
      (f) => f.write('spec/nodes/alpha2.md', ALPHA_MD.replace('ALPHA-ADD-1', 'ALPHA-ADD-7').replace('ALPHA-ADD-2', 'ALPHA-ADD-8')),
      /duplicate id 'alpha'/,
    ],
    ['duplicate requirement ID', (f) => f.edit('spec/nodes/alpha.md', '**ALPHA-ADD-2**', '**ALPHA-ADD-1**'), /duplicate requirement ID ALPHA-ADD-1/],
    ['duplicate with a constraint ID', (f) => f.edit('spec/nodes/alpha.md', '**ALPHA-ADD-2**', '**TXT-1**'), /duplicate requirement ID TXT-1/],
    ['missing section', (f) => f.edit('spec/nodes/beta.md', '## Vectors', '## Examples'), /missing required section '## Vectors'/],
    ['bad requirement ID', (f) => f.edit('spec/nodes/alpha.md', '**ALPHA-ADD-2**', '**alpha-add-3**'), /'alpha-add-3' is not a valid requirement ID/],
  ];
  for (const [name, mutate, want] of cases) {
    await t.test(name, () => {
      const f = makeFixture();
      try {
        mutate(f);
        const r = f.run('status');
        assert.equal(r.code, 1, r.stdout);
        assert.match(r.stdout, want);
        assert.match(r.stdout, /graph invalid/);
      } finally {
        f.cleanup();
      }
    });
  }
});

test('status: CLI entry point runs under plain node with --root', () => {
  const f = makeFixture();
  try {
    const r = spawnSync(process.execPath, [path.join(REPO, 'tools', 'specgraph.ts'), '--root', f.root, 'status'], { encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
    assert.match(r.stdout, /alpha\s+missing/);
    const bad = spawnSync(process.execPath, [path.join(REPO, 'tools', 'specgraph.ts'), '--root', f.root, 'frobnicate'], { encoding: 'utf8' });
    assert.equal(bad.status, 2);
  } finally {
    f.cleanup();
  }
});

test('status: frontmatter accepts inline lists, YAML block lists and # comments', () => {
  const f = makeFixture();
  try {
    f.edit('spec/nodes/beta.md', 'depends: [alpha]\nupstream: []', 'depends:   # block form\n  - alpha\nupstream:\n  - a.md\n  - b.md');
    const s = JSON.parse(f.run('status', '--json').stdout);
    assert.deepEqual(s.errors, []);
    assert.deepEqual(s.nodes[1].depends, ['alpha']);
    assert.deepEqual(s.order, ['alpha', 'beta']);
  } finally {
    f.cleanup();
  }
});
