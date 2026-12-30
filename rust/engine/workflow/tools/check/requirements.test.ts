// Per-requirement and per-section hashes: what lock.json records, what `status` and `plan` report.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import test from 'node:test';
import { loadSpec, normaliseText, readLock } from '../specgraph.ts';
import type { Fixture } from './fixture.ts';
import { TEXT_ALPHA5_FILES as ALPHA5_FILES, makeTextFixture as makeFixture } from './text-fixture.ts';

const sha = (s: string): string => createHash('sha256').update(s).digest('hex');

function withLocked(fn: (f: Fixture) => void, files: Record<string, string> = {}): void {
  const f = makeFixture({ ...ALPHA5_FILES, ...files });
  try {
    assert.equal(f.run('lock', 'alpha').code, 0);
    assert.equal(f.run('lock', 'beta').code, 0);
    fn(f);
  } finally {
    f.cleanup();
  }
}

const hashes = (f: Fixture) => {
  const n = loadSpec(f.root).nodes.get('alpha');
  assert.ok(n);
  return { node: n.hash, reqs: n.requirementHashes, sections: n.sectionHashes };
};

/** Which per-requirement and per-section hashes differ between two snapshots. */
function diff(a: ReturnType<typeof hashes>, b: ReturnType<typeof hashes>): string[] {
  const out: string[] = [];
  for (const k of new Set([...Object.keys(a.reqs), ...Object.keys(b.reqs)])) if (a.reqs[k] !== b.reqs[k]) out.push(k);
  for (const k of ['contract', 'vectors', 'other'] as const) if (a.sections[k] !== b.sections[k]) out.push(k);
  return out.sort();
}

const statusOf = (f: Fixture, id = 'alpha') => JSON.parse(f.run('status', '--json').stdout).nodes.find((n: { id: string }) => n.id === id);
const planOf = (f: Fixture, id = 'alpha') => JSON.parse(f.run('plan', id, '--json').stdout);

/** Make the lock an old one: as written before per-requirement hashes. */
function makeOldLock(f: Fixture, id: string): void {
  const lock = JSON.parse(f.read(`gen/${id}/lock.json`));
  delete lock.requirements;
  delete lock.sections;
  lock.generation = { patches: lock.generation.patches };
  f.write(`gen/${id}/lock.json`, JSON.stringify(lock, null, 2) + '\n');
}

function setGeneration(f: Fixture, id: string, g: { patches: number; changed: string[] }): void {
  const lock = JSON.parse(f.read(`gen/${id}/lock.json`));
  lock.generation = g;
  f.write(`gen/${id}/lock.json`, JSON.stringify(lock, null, 2) + '\n');
}

test('hashes: normaliseText ignores trailing whitespace and runs of blank lines', () => {
  assert.equal(normaliseText(['', 'a  ', '', '', '', 'b\t', '', '']), 'a\n\nb');
  assert.equal(normaliseText(['  a']), '  a');
  assert.equal(normaliseText([]), '');
});

test('hashes: lock.json records each requirement and the contract, vectors and other sections', () => {
  withLocked((f) => {
    const lock = readLock(f.root, 'alpha');
    assert.ok(lock !== null && lock !== 'invalid');
    const spec = loadSpec(f.root);
    const n = spec.nodes.get('alpha');
    assert.ok(n);
    assert.deepEqual(Object.keys(lock.requirements ?? {}), ['ALPHA-ADD-1', 'ALPHA-ADD-2', 'ALPHA-MUL-1', 'ALPHA-MUL-2', 'ALPHA-NEG-1']);
    assert.deepEqual(lock.requirements, n.requirementHashes);
    assert.deepEqual(lock.sections, n.sectionHashes);
    // The contract hash is the one dependants record; a requirement's text starts at its bold ID.
    assert.equal(lock.sections?.contract, n.contractHash);
    const beta = readLock(f.root, 'beta');
    assert.ok(beta !== null && beta !== 'invalid');
    assert.equal(lock.sections?.contract, beta.deps['alpha']?.contract);
    assert.equal(lock.nodeHash, beta.deps['alpha']?.node);
    assert.equal(lock.requirements?.['ALPHA-ADD-2'], sha('**ALPHA-ADD-2** `add` is commutative\n  for all finite inputs.'));
    assert.equal(lock.requirements?.['ALPHA-MUL-2'], sha('**ALPHA-MUL-2** `mul(a, 0)` is 0 for every positive a.'));
    assert.equal(lock.sections?.vectors, sha('## Vectors\n- `add(2, 3)` = 5; `neg(2)` = -2; `mul(2, 3)` = 6'));
    assert.deepEqual(lock.generation, { patches: 0, changed: [] });
    assert.deepEqual(Object.keys(JSON.parse(f.read('gen/alpha/lock.json'))), ['id', 'nodeHash', 'requirements', 'sections', 'deps', 'constraints', 'files', 'generation']);
  });
});

test('hashes: each edit changes exactly the part it is in; whitespace and Open questions change none', () => {
  withLocked((f) => {
    const base = hashes(f);
    const md = f.read('spec/nodes/alpha.md');
    const cases: [string, string, string, string[]][] = [
      ['a requirement line', 'returns the negation of x.', 'returns minus x.', ['ALPHA-NEG-1']],
      ['a continuation line', '  for all finite inputs.', '  for all finite inputs a and b.', ['ALPHA-ADD-2']],
      ['the last requirement', 'for every positive a.', 'for every a > 0.', ['ALPHA-MUL-2']],
      ['prose after the last bullet, before the next heading', 'for every positive a.\n', 'for every positive a.\n\nSee the vectors.\n', ['ALPHA-MUL-2']],
      ['a subheading in Requirements, and text under it', 'for every positive a.\n', 'for every positive a.\n\n### Notes\n\nNothing here.\n', ['other']],
      ['text in Requirements before the first bullet', '## Requirements\n', '## Requirements\n\nAll inputs are finite.\n\n', ['other']],
      ['the introduction', 'Arithmetic on numbers.', 'Arithmetic on finite numbers.', ['other']],
      ['the title', '# Alpha', '# Alpha arithmetic', ['other']],
      ['frontmatter', 'upstream: [none]', 'upstream: [none, other]', ['other']],
      ['Decisions', '## Decisions\nNone.', '## Decisions\nWe chose floats.', ['other']],
      ['Vectors', '`mul(2, 3)` = 6', '`mul(2, 3)` = 6; `mul(1, 1)` = 1', ['vectors']],
      ['Contract prose', 'never throw.', 'never throw or allocate.', ['contract']],
      ['an added requirement', 'for every positive a.\n', 'for every positive a.\n- **ALPHA-MUL-3** `mul` is commutative.\n', ['ALPHA-MUL-3']],
      ['a removed requirement', '- **ALPHA-NEG-1** `neg(x)` returns the negation of x.\n', '', ['ALPHA-NEG-1']],
      ['trailing spaces and blank-line runs', '- **ALPHA-ADD-2** `add` is commutative\n', '- **ALPHA-ADD-2** `add` is commutative   \n', []],
      ['blank lines between requirements and before a section', '- **ALPHA-NEG-1**', '\n\n- **ALPHA-NEG-1**', []],
      ['Open questions', '## Open questions\nNone.', '## Open questions\nShould mul saturate?\n\n- Maybe.', []],
    ];
    for (const [what, from, to, want] of cases) {
      assert.ok(md.includes(from), what);
      f.write('spec/nodes/alpha.md', md.replace(from, to));
      const now = hashes(f);
      assert.deepEqual(diff(base, now), want, what);
      if (what === 'Open questions') assert.equal(now.node, base.node, 'Open questions are outside the node hash too');
      f.write('spec/nodes/alpha.md', md);
    }
    // a fenced block in a requirement is part of it, even when a line in it looks like a bullet
    f.write('spec/nodes/alpha.md', md.replace('returns the negation of x.\n', 'returns the negation of x:\n\n  ```\n  - **ALPHA-NEG-9** not a requirement\n  ```\n'));
    assert.deepEqual(diff(base, hashes(f)), ['ALPHA-NEG-1']);
  });
});

test('status: a stale-body unit names the requirement IDs and sections that changed, in text and JSON', () => {
  withLocked((f) => {
    f.edit('spec/nodes/alpha.md', 'returns the product of a and b.', 'returns the product of a and b, truncated toward zero.');
    f.edit('spec/nodes/alpha.md', '- **ALPHA-NEG-1** `neg(x)` returns the negation of x.\n', '');
    f.edit('spec/nodes/alpha.md', 'for every positive a.\n', 'for every positive a.\n- **ALPHA-MUL-3** `mul` is commutative.\n');
    f.edit('spec/nodes/alpha.md', '`mul(2, 3)` = 6', '`mul(2, 3)` = 6; `mul(1.5, 3)` = 4');
    f.edit('spec/nodes/alpha.md', 'Arithmetic on numbers.', 'Arithmetic on finite numbers.');
    const s = statusOf(f);
    assert.equal(s.status, 'stale-body');
    assert.deepEqual(s.reasons, ['node changed since lock']);
    assert.deepEqual(s.changes, {
      available: true,
      changed: ['ALPHA-MUL-1'],
      added: ['ALPHA-MUL-3'],
      removed: ['ALPHA-NEG-1'],
      sections: ['vectors', 'other'],
      ids: ['ALPHA-MUL-1', 'ALPHA-MUL-3', 'ALPHA-NEG-1'],
      cumulative: ['ALPHA-MUL-1', 'ALPHA-MUL-3', 'ALPHA-NEG-1'],
      total: 5,
      fraction: 0.6,
    });
    assert.match(f.run('status').stdout, /alpha\s+stale-body\s+node changed since lock: requirements changed ALPHA-MUL-1; added ALPHA-MUL-3; removed ALPHA-NEG-1; sections changed: vectors, other$/m);
    // a fresh unit reports nothing changed
    assert.deepEqual(statusOf(f, 'beta').changes.ids, []);
  });
});

test('status: whitespace-only edits and edits outside the requirements', () => {
  withLocked((f) => {
    f.edit('spec/nodes/alpha.md', 'returns the negation of x.', 'returns the negation of x.   ');
    assert.match(f.run('status').stdout, /alpha\s+stale-body\s+node changed since lock: no requirement changed \(whitespace only\)/);
    f.edit('spec/nodes/alpha.md', 'Arithmetic on numbers.', 'Arithmetic on finite numbers.');
    assert.match(f.run('status').stdout, /alpha\s+stale-body\s+node changed since lock: no requirement changed; sections changed: other$/m);
  });
});

test('status: an old lock is fresh while its node is unchanged, and says what it cannot tell once it changed', () => {
  withLocked((f) => {
    makeOldLock(f, 'alpha');
    const lock = readLock(f.root, 'alpha');
    assert.ok(lock !== null && lock !== 'invalid');
    assert.equal(lock.requirements, null);
    assert.equal(lock.sections, null);
    assert.deepEqual(lock.generation, { patches: 0, changed: [] });
    assert.equal(statusOf(f).status, 'fresh');
    assert.equal(f.run('check', 'alpha').code, 0);
    f.edit('spec/nodes/alpha.md', 'returns the negation of x.', 'returns minus x.');
    const s = statusOf(f);
    assert.equal(s.status, 'stale-body');
    assert.equal(s.changes.available, false);
    assert.deepEqual(s.changes.ids, []);
    assert.match(f.run('status').stdout, /alpha\s+stale-body\s+node changed since lock; the lock predates per-requirement hashes, so what changed is unknown: regenerate fully/);
    // The first full lock writes the new fields.
    f.edit('spec/nodes/alpha.md', 'returns minus x.', 'returns the negation of x.');
    makeOldLock(f, 'alpha');
    assert.equal(f.run('lock', 'alpha').code, 0);
    const l2 = readLock(f.root, 'alpha');
    assert.ok(l2 !== null && l2 !== 'invalid' && l2.requirements !== null && l2.sections !== null);
  });
});

test('status: malformed new lock fields make the lock unreadable', () => {
  withLocked((f) => {
    const good = JSON.parse(f.read('gen/alpha/lock.json'));
    const bad: [string, (l: Record<string, unknown>) => void][] = [
      ['requirements without sections', (l) => delete l['sections']],
      ['sections without requirements', (l) => delete l['requirements']],
      ['a section missing', (l) => (l['sections'] = { contract: 'x', vectors: 'y' })],
      ['an extra section', (l) => (l['sections'] = { contract: 'x', vectors: 'y', other: 'z', more: 'w' })],
      ['a requirement hash not a string', (l) => (l['requirements'] = { 'ALPHA-ADD-1': 1 })],
      ['changed not a list', (l) => (l['generation'] = { patches: 0, changed: 'ALPHA-ADD-1' })],
      ['changed with a non-string', (l) => (l['generation'] = { patches: 0, changed: [1] })],
    ];
    for (const [what, mutate] of bad) {
      const l = structuredClone(good);
      mutate(l);
      f.write('gen/alpha/lock.json', JSON.stringify(l));
      assert.equal(readLock(f.root, 'alpha'), 'invalid', what);
    }
    const l = structuredClone(good);
    l.generation = { patches: 1, changed: ['ALPHA-NEG-1', 'ALPHA-ADD-1', 'ALPHA-NEG-1'] };
    f.write('gen/alpha/lock.json', JSON.stringify(l));
    const r = readLock(f.root, 'alpha');
    assert.ok(r !== null && r !== 'invalid');
    assert.deepEqual(r.generation.changed, ['ALPHA-ADD-1', 'ALPHA-NEG-1'], 'a set, sorted');
  });
});

test('status: the cumulative changed fraction warns at warnChanged, for stale and fresh units', () => {
  withLocked((f) => {
    // 1 of 5 now: 20%, below 25%
    f.edit('spec/nodes/alpha.md', 'returns the product of a and b.', 'returns the product of a and b, truncated toward zero.');
    let st = f.run('status');
    assert.doesNotMatch(st.stdout, /requirements changed since the last full lock/);
    // with one requirement changed by an earlier selective patch: 2 of 5, 40%
    setGeneration(f, 'alpha', { patches: 1, changed: ['ALPHA-ADD-1'] });
    st = f.run('status');
    assert.equal(st.code, 0, 'a warning, not an error');
    assert.match(st.stdout, /warning: gen\/alpha\/lock\.json: alpha: 2 of 5 requirements changed since the last full lock, counting this change \(40%\) \(warn at 25%, refused above 40%\); regenerate it fully/);
    const s = statusOf(f);
    assert.deepEqual(s.changes.cumulative, ['ALPHA-ADD-1', 'ALPHA-MUL-1']);
    assert.equal(s.changes.fraction, 0.4);
    const j = JSON.parse(f.run('status', '--json').stdout);
    assert.match(j.warnings.map((w: { message: string }) => w.message).join('\n'), /alpha: 2 of 5 requirements changed/);
    // an ID changed again counts once
    setGeneration(f, 'alpha', { patches: 1, changed: ['ALPHA-MUL-1'] });
    assert.doesNotMatch(f.run('status').stdout, /requirements changed since the last full lock/);
    // a fresh unit whose earlier patches changed 2 of 5
    f.edit('spec/nodes/alpha.md', 'returns the product of a and b, truncated toward zero.', 'returns the product of a and b.');
    setGeneration(f, 'alpha', { patches: 2, changed: ['ALPHA-ADD-1', 'ALPHA-MUL-1'] });
    assert.equal(statusOf(f).status, 'fresh');
    assert.match(f.run('status').stdout, /warning: gen\/alpha\/lock\.json: alpha: 2 of 5 requirements changed since the last full lock/);
  });
});

test('plan: selective path available, with the checks and code citing the changed IDs', () => {
  withLocked((f) => {
    f.edit('spec/nodes/alpha.md', 'returns the product of a and b.', 'returns the product of a and b, truncated toward zero.');
    const r = f.run('plan', 'alpha');
    assert.equal(r.code, 0, r.stderr);
    assert.equal(r.stdout, [
      'plan alpha: stale-body',
      '  requirements changed: ALPHA-MUL-1',
      '  requirements added:   -',
      '  requirements removed: -',
      '  sections changed:     -',
      '  1 of 5 requirements changed since the last full lock, counting this change (20%); warn at 25%, refused above 40%',
      '  checks to regenerate (1):',
      '    gen/alpha/check/more.checks:2  ALPHA-MUL-1: contains a * b',
      '  code to re-check (1):',
      '    gen/alpha/mul.txt:1  req: ALPHA-MUL-1',
      'verdict: selective path available',
      'next: regenerate the checks for ALPHA-MUL-1 (briefs/selective-checks.md), then: redfirst alpha',
      '',
    ].join('\n'));
    const j = planOf(f);
    assert.equal(j.verdict, 'selective');
    assert.deepEqual(j.fullReasons, []);
    assert.deepEqual(j.checks, [{ file: 'gen/alpha/check/more.checks', line: 2, name: 'ALPHA-MUL-1: contains a * b', kind: 'test', ids: ['ALPHA-MUL-1'] }]);
    assert.deepEqual(j.code, [{ file: 'gen/alpha/mul.txt', line: 1, kind: 'req', ids: ['ALPHA-MUL-1'] }]);
    assert.equal(j.vectorsChanged, false);
    assert.equal(j.changes.fraction, 0.2);
    // read-only
    assert.equal(statusOf(f).status, 'stale-body');
  });
});

test('plan: added and removed IDs, re-extracted vectors, and the warning at warnChanged', () => {
  withLocked((f) => {
    f.edit('spec/nodes/alpha.md', '- **ALPHA-NEG-1** `neg(x)` returns the negation of x.\n', '');
    f.edit('spec/nodes/alpha.md', 'for every positive a.\n', 'for every positive a.\n- **ALPHA-MUL-3** `mul` is commutative.\n');
    f.edit('spec/nodes/alpha.md', '`mul(2, 3)` = 6', '`mul(2, 3)` = 6 = `mul(3, 2)`');
    const r = f.run('plan', 'alpha');
    assert.equal(r.code, 0);
    assert.match(r.stdout, /requirements added: {3}ALPHA-MUL-3\n {2}requirements removed: ALPHA-NEG-1\n {2}sections changed: {5}vectors\n/);
    assert.match(r.stdout, /checks to regenerate \(1\):\n {4}gen\/alpha\/check\/more\.checks:1 {2}ALPHA-NEG-1: contains -x\n {4}and new tests for ALPHA-MUL-3\n/);
    assert.match(r.stdout, /code to re-check \(1\):\n {4}gen\/alpha\/neg\.txt:1 {2}req: ALPHA-NEG-1\n/);
    assert.match(r.stdout, /vector data must be re-extracted \(the ## Vectors section changed\)/);
    assert.match(r.stdout, /warning: 2 of 5 requirements changed since the last full lock, counting this change \(40%\) is at or above warnChanged \(25%\): a full regeneration is advised/);
    assert.match(r.stdout, /verdict: selective path available/, '40% is at maxChanged, not above it');
    assert.equal(planOf(f).vectorsChanged, true);
  });
});

test('plan: a vectors-only edit warns that no requirement ID can capture it', () => {
  withLocked((f) => {
    f.edit('spec/nodes/alpha.md', '`mul(2, 3)` = 6', '`mul(2, 3)` = 6; `mul(2, 2)` = 4');
    const j = planOf(f);
    assert.equal(j.verdict, 'selective');
    assert.match(j.warnings.join('\n'), /the ## Vectors section changed but no requirement did/);
  });
});

test('plan: only text outside the requirements changed is a clarification, not a reason for full regeneration', () => {
  withLocked((f) => {
    f.edit('spec/nodes/alpha.md', '## Decisions\nNone.', '## Decisions\nWe chose floats.');
    const r = f.run('plan', 'alpha');
    assert.match(r.stdout, /sections changed: {5}other\n/);
    assert.match(r.stdout, /verdict: selective path available\nnext: no requirement changed; if no promised behaviour changed this is a clarification: lock --clarification alpha\n$/);
  });
});

test('plan: full regeneration required, with every reason that applies', async (t) => {
  await t.test('the contract changed: names the dependants to recheck', () => {
    withLocked((f) => {
      f.edit('spec/nodes/alpha.md', 'never throw.', 'never throw or allocate.');
      const r = f.run('plan', 'alpha');
      assert.equal(r.code, 0);
      assert.match(r.stdout, /sections changed: {5}contract\n/);
      assert.match(r.stdout, /verdict: full regeneration required\n {2}- the ## Contract section changed; after the lock, recheck the dependants: beta\n$/);
      const j = planOf(f);
      assert.equal(j.verdict, 'full');
      assert.deepEqual(j.dependants, ['beta']);
      // beta, with no dependants of its own
      f.edit('spec/nodes/beta.md', '## Contract', '## Contract\nPure.');
      assert.match(f.run('plan', 'beta').stdout, /- the ## Contract section changed \(no unit depends on it\)/);
    });
  });
  await t.test('an old lock', () => {
    withLocked((f) => {
      makeOldLock(f, 'alpha');
      f.edit('spec/nodes/alpha.md', 'returns the negation of x.', 'returns minus x.');
      const r = f.run('plan', 'alpha');
      assert.equal(r.code, 0);
      assert.match(r.stdout, /^plan alpha: stale-body\n {2}the lock predates per-requirement hashes \(an old lock\): the per-requirement comparison is unavailable\nverdict: full regeneration required\n {2}- the lock predates per-requirement hashes \(an old lock\): what changed is unknown\n$/);
      assert.equal(planOf(f).changes.available, false);
    });
  });
  await t.test('the patch counter at maxPatches, and the changed fraction above maxChanged, together', () => {
    withLocked((f) => {
      setGeneration(f, 'alpha', { patches: 5, changed: ['ALPHA-ADD-1', 'ALPHA-ADD-2'] });
      f.edit('spec/nodes/alpha.md', 'returns the product of a and b.', 'returns the product of a and b, truncated toward zero.');
      f.edit('spec/nodes/alpha.md', 'never throw.', 'never throw or allocate.');
      const j = planOf(f);
      assert.equal(j.verdict, 'full');
      assert.deepEqual(j.fullReasons, [
        'the ## Contract section changed; after the lock, recheck the dependants: beta',
        'the patch counter is at maxPatches (5 of 5)',
        '3 of 5 requirements changed since the last full lock, counting this change (60%) exceeds maxChanged (40%)',
      ]);
    });
  });
});

test('plan: units that are not stale-body, unknown units, an invalid graph and usage', () => {
  withLocked((f) => {
    let r = f.run('plan', 'alpha');
    assert.equal(r.code, 0);
    assert.equal(r.stdout, 'plan alpha: it is fresh, not stale-body: there is no requirement change to plan; nothing to do\n');
    assert.equal(planOf(f).verdict, null);
    f.edit('spec/nodes/alpha.md', 'never throw.', 'never throw or allocate.');
    r = f.run('plan', 'beta');
    assert.equal(r.code, 0);
    assert.match(r.stdout, /plan beta: it is stale-dep \(alpha: contract changed\), not stale-body: .*run recheck once its dependencies are fresh/);
    f.rm('gen/beta/lock.json');
    assert.match(f.run('plan', 'beta').stdout, /it is missing \(no lock\.json\), not stale-body: .*generate it fully/);
    r = f.run('plan', 'gamma');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /plan: no behaviour node 'gamma'/);
    assert.equal(f.run('plan').code, 2);
    assert.equal(f.run('plan', 'alpha', 'beta').code, 2);
    f.edit('spec/nodes/beta.md', 'depends: [alpha]', 'depends: [alpha, nope]');
    r = f.run('plan', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /plan: the spec graph is invalid/);
  });
});
