import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import test from 'node:test';
import { loadSpec, readLock } from '../specgraph.ts';
import { makeTextFixture as makeFixture } from './text-fixture.ts';

const sha = (s: string): string => createHash('sha256').update(s).digest('hex');

test('lock: writes node, dependency contract and node, constraint and file hashes', () => {
  const f = makeFixture();
  try {
    const r = f.run('lock', 'beta');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /locked gen\/beta\//);
    const lock = readLock(f.root, 'beta');
    assert.ok(lock !== null && lock !== 'invalid');
    const spec = loadSpec(f.root);
    assert.equal(lock.id, 'beta');
    assert.equal(lock.nodeHash, spec.nodes.get('beta')?.hash);
    // Open questions are not normative: editing them leaves the hash alone.
    const nodeText = f.read('spec/nodes/beta.md');
    assert.ok(nodeText.includes('## Open questions'));
    writeFileSync(join(f.root, 'spec/nodes/beta.md'), nodeText.replace('## Open questions', '## Open questions\n\n- A new question.'));
    assert.equal(loadSpec(f.root).nodes.get('beta')?.hash, lock.nodeHash);
    writeFileSync(join(f.root, 'spec/nodes/beta.md'), nodeText.replace('## Requirements', '## Requirements\n\nChanged.'));
    assert.notEqual(loadSpec(f.root).nodes.get('beta')?.hash, lock.nodeHash);
    writeFileSync(join(f.root, 'spec/nodes/beta.md'), nodeText);
    // alpha has no lock yet, so its node hash is the current one
    assert.deepEqual(lock.deps, { alpha: { contract: spec.nodes.get('alpha')?.contractHash, node: spec.nodes.get('alpha')?.hash } });
    assert.deepEqual(JSON.parse(f.read('gen/beta/lock.json')).deps, { alpha: { contract: spec.nodes.get('alpha')?.contractHash, node: spec.nodes.get('alpha')?.hash } });
    assert.deepEqual(Object.keys(lock.constraints), ['text', 'traceability']);
    assert.equal(lock.constraints['text'], sha(f.read('spec/constraints/text.md')));
    assert.deepEqual(lock.files, {
      'check/double.checks': sha(f.read('gen/beta/check/double.checks')),
      'main.txt': sha(f.read('gen/beta/main.txt')),
    });
    // The contract hash covers exactly the ## Contract section.
    const alpha = f.read('spec/nodes/alpha.md');
    const contract = alpha.slice(alpha.indexOf('## Contract'), alpha.indexOf('## Requirements')).trimEnd() + '\n';
    assert.equal(lock.deps['alpha']?.contract, sha(contract));
    // Re-locking is stable and lock.json is never hashed into itself.
    const before = f.read('gen/beta/lock.json');
    assert.equal(f.run('lock', 'beta').code, 0);
    assert.equal(f.read('gen/beta/lock.json'), before);
  } finally {
    f.cleanup();
  }
});

test('lock: refuses when check fails, and writes nothing', () => {
  const f = makeFixture();
  try {
    f.edit('gen/alpha/add.txt', 'add returns a + b', `add returns a + b ${'and so on '.repeat(8)}`);
    const r = f.run('lock', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to lock alpha: check failed/);
    assert.match(r.stdout, /FAIL {3}TXT-1/);
    assert.equal(f.exists('gen/alpha/lock.json'), false);
  } finally {
    f.cleanup();
  }
});

test('lock: refuses when unit tests fail', () => {
  const f = makeFixture();
  try {
    f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns a - b');
    const r = f.run('lock', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /FAIL {3}tests/);
    assert.equal(f.exists('gen/alpha/lock.json'), false);
  } finally {
    f.cleanup();
  }
});

test('lock: refuses unknown nodes, missing units and an invalid graph', () => {
  const f = makeFixture();
  try {
    assert.match(f.run('lock', 'gamma').stderr, /no behaviour node 'gamma'/);
    f.rm('gen/beta');
    assert.match(f.run('lock', 'beta').stderr, /gen\/beta\/ does not exist/);
    f.edit('spec/nodes/beta.md', 'depends: [alpha]', 'depends: [alpha, nope]');
    const r = f.run('lock', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /spec graph is invalid/);
    assert.equal(f.exists('gen/alpha/lock.json'), false);
    assert.equal(f.run('lock').code, 2);
  } finally {
    f.cleanup();
  }
});
