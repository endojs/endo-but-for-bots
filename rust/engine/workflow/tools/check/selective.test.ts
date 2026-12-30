// The selective-patch counter (lock.json `generation.patches`) and its thresholds.
import assert from 'node:assert/strict';
import test from 'node:test';
import { DEFAULT_SELECTIVE, readLock } from '../specgraph.ts';
import { type Fixture, gitCommitAll, mutateChanged } from './fixture.ts';
import { makeTextFixture as makeFixture, textConfig } from './text-fixture.ts';

/**
 * beta promises 2x, computed with alpha's add: when add changes behind its contract, beta's code
 * is what must change. beta's text restates alpha's add, and its check needs the two to agree.
 */
const BETA_2X = {
  'gen/beta/main.txt': 'uses add of alpha\nadd returns a + b\n\nreq: BETA-DBL-1\ndouble returns add(x, x)\n',
  'gen/beta/check/double.checks': 'BETA-DBL-1, TXT-1: agrees add returns\n',
  'spec/nodes/beta.md': `---
id: beta
kind: behaviour
depends: [alpha]
upstream: []
---
# Beta

Doubles numbers using alpha.

## Contract
\`\`\`ts
export function double(x: number): number;
\`\`\`

## Requirements
- **BETA-DBL-1** \`double(x)\` returns \`2 * x\`, computed with alpha's \`add\`.

## Vectors
- see tests

## Decisions
None.

## Open questions
None.
`,
};

async function withFixture(fn: (f: Fixture) => void | Promise<void>, files: Record<string, string> = {}): Promise<void> {
  const f = makeFixture({ ...BETA_2X, ...files });
  try {
    await fn(f);
  } finally {
    f.cleanup();
  }
}

/**
 * The steps before a selective lock of beta with its node unchanged: the locked generations
 * committed; alpha's add changed behind its unchanged contract (a node edit, its code and check
 * regenerated, a full lock), so beta's check fails; the failing recheck of beta recorded; beta's
 * code regenerated; the mutation of its changed lines.
 */
async function readyForSelective(f: Fixture): Promise<void> {
  gitCommitAll(f, 'locked');
  const k = Number(/plus (\d+)\./.exec(f.read('spec/nodes/alpha.md'))?.[1] ?? '0') + 1;
  f.write('spec/nodes/alpha.md', f.read('spec/nodes/alpha.md').replace(/- \*\*ALPHA-ADD-1\*\* .*\n/, `- **ALPHA-ADD-1** \`add(a, b)\` returns the sum of a and b plus ${k}.\n`));
  f.write('gen/alpha/add.txt', `req: ALPHA-ADD-1, ALPHA-ADD-2\nadd returns a + b + ${k}\n`);
  const l = f.run('lock', 'alpha');
  assert.equal(l.code, 1, 'the lock is written; beta fails against it');
  assert.match(l.stderr, /lock written, but the checks of 1 dependant of alpha fail against it: beta/);
  assert.equal(f.run('recheck', 'beta').code, 1);
  assert.ok(f.exists('gen/beta/recheck.json'));
  f.write('gen/beta/main.txt', f.read('gen/beta/main.txt').replace(/^add returns .*$/m, `add returns a + b + ${k}`));
  const r = await mutateChanged(f, 'beta');
  assert.equal(r.code, 0, r.stdout + r.stderr);
}

/** Lock alpha and beta (full locks). */
function lockBoth(f: Fixture): void {
  assert.equal(f.run('lock', 'alpha').code, 0);
  assert.equal(f.run('lock', 'beta').code, 0);
}

const patchesOf = (f: Fixture, id: string): number => {
  const l = readLock(f.root, id);
  assert.ok(l !== null && l !== 'invalid');
  return l.generation.patches;
};

/** Set the recorded count directly (lock.json is not one of the unit's hashed files). */
function setPatches(f: Fixture, id: string, n: number | undefined): void {
  const lock = JSON.parse(f.read(`gen/${id}/lock.json`));
  if (n === undefined) delete lock.generation;
  else lock.generation = { ...(lock.generation ?? {}), patches: n };
  f.write(`gen/${id}/lock.json`, JSON.stringify(lock, null, 2) + '\n');
}

const betaStatus = (f: Fixture) => JSON.parse(f.run('status', '--json').stdout).nodes.find((n: { id: string }) => n.id === 'beta');

test('selective: a full lock writes patches 0, --selective increments, a full lock of regenerated code resets', async () => {
  await withFixture(async (f) => {
    assert.equal(f.run('lock', 'alpha').code, 0);
    let r = f.run('lock', 'beta');
    assert.equal(r.code, 0, r.stderr);
    assert.match(r.stdout, /; full lock\)/);
    assert.deepEqual(JSON.parse(f.read('gen/beta/lock.json')).generation, { patches: 0, changed: [] });
    await readyForSelective(f);
    r = f.run('lock', '--selective', 'beta');
    assert.equal(r.code, 0, r.stderr);
    assert.match(r.stdout, /^mutation of the changed lines \(against HEAD \([0-9a-f]{12}\)\): .*killed\nlocked gen\/beta\/ .*; selective patch 1 since the last full lock\)\n {2}removed gen\/beta\/recheck\.json\n/);
    assert.equal(patchesOf(f, 'beta'), 1);
    let s = betaStatus(f);
    assert.equal(s.patches, 1);
    assert.equal(s.status, 'fresh');
    assert.match(f.run('status').stdout, /beta\s+fresh\s+1 selective patch since full lock/);
    // a full lock that changes no implementation file keeps the count
    assert.equal(f.run('lock', 'beta').code, 0);
    assert.equal(patchesOf(f, 'beta'), 1);
    f.edit('gen/beta/main.txt', 'double returns add(x, x)', 'double returns add(x, x), always');
    assert.equal(f.run('lock', '--regenerated', 'regenerated fully', 'beta').code, 0);
    assert.equal(patchesOf(f, 'beta'), 0);
    assert.doesNotMatch(f.run('status').stdout, /selective patch/);
    s = betaStatus(f);
    assert.equal(s.patches, 0);
  });
});

test('selective: --selective refuses when nothing the unit was locked against changed', async () => {
  await withFixture((f) => {
    lockBoth(f);
    const before = f.read('gen/alpha/lock.json');
    let r = f.run('lock', '--selective', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to lock alpha --selective: nothing it was locked against changed \(it is fresh\): a selective lock follows a captured red-first run \(redfirst alpha\) after a node edit, or a failing recheck \(recheck alpha\) after a constraint change/);
    assert.equal(f.read('gen/alpha/lock.json'), before);
    // a hand edit does not change that (the unit is in drift)
    f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns a + b, always');
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /nothing it was locked against changed \(it is drift\)/);
    f.edit('gen/alpha/add.txt', 'add returns a + b, always', 'add returns a + b');
    // a dependant whose dependency's contract changed is rechecked, never patched
    f.edit('spec/nodes/alpha.md', '`add` never throws.', '`add` never throws, ever.');
    assert.equal(f.run('lock', 'alpha').code, 0);
    r = f.run('lock', '--selective', 'beta');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to lock beta --selective: the node is unchanged and a dependency's contract changed: recheck beta; if its check fails, regenerate it fully/);
  });
});

test('selective: a lock.json without generation counts as 0', async () => {
  await withFixture(async (f) => {
    lockBoth(f);
    setPatches(f, 'beta', undefined);
    assert.equal(patchesOf(f, 'beta'), 0);
    assert.equal(betaStatus(f).status, 'fresh');
    await readyForSelective(f);
    assert.equal(f.run('lock', '--selective', 'beta').code, 0);
    assert.equal(patchesOf(f, 'beta'), 1);
    // a malformed generation makes the lock unreadable
    f.write('gen/beta/lock.json', f.read('gen/beta/lock.json').replace('"patches": 1', '"patches": -1'));
    assert.equal(readLock(f.root, 'beta'), 'invalid');
  });
});

test('selective: --selective refuses without a previous lock, and above maxPatches; status warns at warnPatches', async () => {
  await withFixture(async (f) => {
    assert.deepEqual(DEFAULT_SELECTIVE, { warnPatches: 3, maxPatches: 5, warnChanged: 0.25, maxChanged: 0.4 });
    assert.equal(f.run('lock', 'alpha').code, 0);
    let r = f.run('lock', '--selective', 'beta');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to lock beta --selective: gen\/beta\/ has no lock\.json; the first lock of a unit is a full lock/);
    assert.equal(f.exists('gen/beta/lock.json'), false);
    assert.equal(f.run('lock', 'beta').code, 0);

    setPatches(f, 'beta', 2);
    assert.doesNotMatch(f.run('status').stdout, /warning: gen\/beta/);
    await readyForSelective(f);
    r = f.run('lock', '--selective', 'beta');
    assert.equal(r.code, 0);
    assert.match(r.stdout, /warning: beta has taken 3 selective patches since its last full lock \(warn at 3, refused above 5\)/);
    const st = f.run('status');
    assert.match(st.stdout, /beta\s+fresh\s+3 selective patches since full lock/);
    assert.match(st.stdout, /warning: gen\/beta\/lock\.json: beta has taken 3 selective patches since its last full lock \(warn at 3, refused above 5\); regenerate it fully/);
    assert.equal(st.code, 0, 'a warning, not an error');
    const j = JSON.parse(f.run('status', '--json').stdout);
    assert.match(j.warnings.map((w: { message: string }) => w.message).join('\n'), /beta has taken 3 selective patches/);

    setPatches(f, 'beta', 4);
    await readyForSelective(f);
    assert.equal(f.run('lock', '--selective', 'beta').code, 0, 'patch 5 is allowed');
    const before = f.read('gen/beta/lock.json');
    r = f.run('lock', '--selective', 'beta');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to lock beta --selective: it would be selective patch 6 since the last full lock \(maxPatches 5\); regenerate the unit fully and lock it with: lock beta/);
    assert.equal(f.read('gen/beta/lock.json'), before);
    // the full lock is always allowed; it resets once the code is regenerated
    assert.equal(f.run('lock', 'beta').code, 0);
    assert.equal(patchesOf(f, 'beta'), 5);
    f.edit('gen/beta/main.txt', 'double returns add(x, x)', 'double returns add(x, x), always');
    assert.equal(f.run('lock', '--regenerated', 'regenerated fully', 'beta').code, 0);
    assert.equal(patchesOf(f, 'beta'), 0);
    assert.equal(f.run('lock', '--frobnicate', 'beta').code, 2);
  });
});

test('selective: spec/config.json overrides the thresholds', async () => {
  await withFixture(
    async (f) => {
      const s = JSON.parse(f.run('status', '--json').stdout);
      assert.deepEqual(s.selective, { warnPatches: 1, maxPatches: 2, warnChanged: 0.25, maxChanged: 0.5 });
      assert.deepEqual(s.errors, []);
      lockBoth(f);
      await readyForSelective(f);
      assert.match(f.run('lock', '--selective', 'beta').stdout, /warning: beta has taken 1 selective patch since its last full lock \(warn at 1, refused above 2\)/);
      setPatches(f, 'beta', 2);
      assert.match(f.run('lock', '--selective', 'beta').stderr, /selective patch 3 .*\(maxPatches 2\)/);
    },
    { 'spec/config.json': textConfig(['text'], { selective: { warnPatches: 1, maxPatches: 2, maxChanged: 0.5 } }) },
  );
});

test('selective: spec/config.json validation errors', async (t) => {
  const cases: [string, string, RegExp][] = [
    ['not JSON', '{', /spec\/config\.json: not valid JSON/],
    ['not an object', '[1]', /spec\/config\.json: must be an object/],
    ['unknown top-level key', '{"selectiv": {}}', /spec\/config\.json: unknown key 'selectiv'/],
    ['selective not an object', '{"selective": 3}', /'selective' must be an object/],
    ['unknown threshold', '{"selective": {"maxPatch": 3}}', /selective\.maxPatch: unknown key/],
    ['negative patches', '{"selective": {"warnPatches": -1}}', /selective\.warnPatches: must be an integer >= 0 \(got -1\)/],
    ['fractional patches', '{"selective": {"maxPatches": 2.5}}', /selective\.maxPatches: must be an integer >= 0/],
    ['fraction above 1', '{"selective": {"maxChanged": 1.5}}', /selective\.maxChanged: must be a fraction in \(0, 1\] \(got 1\.5\)/],
    ['zero fraction', '{"selective": {"warnChanged": 0}}', /selective\.warnChanged: must be a fraction in \(0, 1\] \(got 0\)/],
    ['fraction as string', '{"selective": {"warnChanged": "0.1"}}', /selective\.warnChanged: must be a fraction in \(0, 1\]/],
    ['warn above max', '{"selective": {"warnPatches": 6}}', /selective\.warnPatches \(6\) is above selective\.maxPatches \(5\)/],
    ['warnChanged above maxChanged', '{"selective": {"warnChanged": 0.5}}', /selective\.warnChanged \(0\.5\) is above selective\.maxChanged \(0\.4\)/],
  ];
  for (const [name, content, want] of cases) {
    await t.test(name, async () => {
      await withFixture(
        (f) => {
          const r = f.run('status');
          assert.equal(r.code, 1, r.stdout);
          assert.match(r.stdout, want);
          assert.match(r.stdout, /graph invalid/);
        },
        { 'spec/config.json': content },
      );
    });
  }
});
