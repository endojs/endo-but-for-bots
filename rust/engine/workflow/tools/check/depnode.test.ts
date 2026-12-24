// A dependency that changes behind an unchanged contract: lock.json records each dependency's
// node hash beside its contract hash, the dependant goes to `recheck`, and `recheck` settles it
// (or prints what failed). Old locks without node hashes read as matching.
import assert from 'node:assert/strict';
import test from 'node:test';
import { loadSpec, readLock, type Lock } from '../specgraph.ts';
import { type Fixture, gitCommitAll, mutateChanged } from './fixture.ts';
import { makeTextFixture as makeFixture, textConfig } from './text-fixture.ts';

const SECTIONS = `## Vectors
- see tests

## Decisions
None.

## Open questions
None.
`;

/**
 * beta promises 2x (it computes it with alpha's add); gamma promises 4x with beta's double. Their
 * checks read the text of the units they depend on: each needs alpha's `add returns a + b`.
 */
const CHAIN: Record<string, string> = {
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

${SECTIONS}`,
  'spec/nodes/gamma.md': `---
id: gamma
kind: behaviour
depends: [beta]
upstream: []
---
# Gamma

Quadruples numbers using beta.

## Contract
\`\`\`ts
export function quad(x: number): number;
\`\`\`

## Requirements
- **GAMMA-QUAD-1** \`quad(x)\` returns \`4 * x\`, computed with beta's \`double\`.

${SECTIONS}`,
  'gen/beta/check/double.checks': `BETA-DBL-1, TXT-1: has add returns a + b
`,
  'gen/gamma/main.txt': `uses double of beta

req: GAMMA-QUAD-1
quad returns double(double(x))
`,
  'gen/gamma/check/quad.checks': `GAMMA-QUAD-1, TXT-1: has add returns a + b
`,
};

function withChain(fn: (f: Fixture) => void | Promise<void>): Promise<void> {
  const f = makeFixture(CHAIN);
  return (async () => {
    try {
      for (const id of ['alpha', 'beta', 'gamma']) assert.equal(f.run('lock', id).code, 0, id);
      await fn(f);
    } finally {
      f.cleanup();
    }
  })();
}

type St = { id: string; status: string; reasons: string[]; notes: string[]; staleDeps: string[]; recheckDeps: string[] };
const statuses = (f: Fixture): St[] => JSON.parse(f.run('status', '--json').stdout).nodes;
const st = (f: Fixture, id: string): St | undefined => statuses(f).find((s) => s.id === id);
const lockOf = (f: Fixture, id: string): Lock => {
  const l = readLock(f.root, id);
  assert.ok(l !== null && l !== 'invalid');
  return l;
};
const hashes = (f: Fixture, id: string): { contract: string; node: string } => {
  const n = loadSpec(f.root).nodes.get(id);
  assert.ok(n);
  return { contract: n.contractHash, node: n.hash };
};

/** A clarification of alpha's text: its node hash changes, its contract and code do not. */
const clarifyAlpha = (f: Fixture): void => f.edit('spec/nodes/alpha.md', 'returns the sum of a and b.', 'returns the sum of a and b (`a + b`).');
/** A behaviour change of alpha behind its unchanged contract, with its regenerated check and code. */
function changeAlphaBehaviour(f: Fixture): void {
  f.edit('spec/nodes/alpha.md', 'returns the sum of a and b.', 'returns the sum of a and b, plus one.');
  f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns a + b + 1');
  f.edit('gen/alpha/check/add.checks', 'ALPHA-ADD-1: contains a + b', 'ALPHA-ADD-1: has add returns a + b + 1');
}
/** A clarification lock: the red-first run that shows nothing captured, then the lock. */
function clarify(f: Fixture, id: string) {
  const rf = f.run('redfirst', id);
  assert.match(rf.stdout, /verdict: not captured/, rf.stdout + rf.stderr);
  return f.run('lock', '--clarification', id);
}
const loosen = (f: Fixture): void => f.edit('spec/constraints/text.md', '# Text units', '# Text units\n\nA sentence added.');

test('lock: deps records each dependency contract hash and node hash', async () => {
  await withChain((f) => {
    const raw = JSON.parse(f.read('gen/beta/lock.json'));
    assert.deepEqual(raw.deps, { alpha: hashes(f, 'alpha') });
    assert.deepEqual(Object.keys(raw.deps.alpha), ['contract', 'node']);
    assert.deepEqual(lockOf(f, 'gamma').deps, { beta: hashes(f, 'beta') });
    assert.deepEqual(lockOf(f, 'alpha').deps, {});
    assert.deepEqual(statuses(f).map((s) => s.status), ['fresh', 'fresh', 'fresh']);
  });
});

test('status: a dependency changed behind its contract puts the dependant in recheck; precedence missing > stale-body > stale-dep > recheck', async () => {
  await withChain((f) => {
    clarifyAlpha(f);
    let s = statuses(f);
    assert.deepEqual(s.map((x) => x.status), ['stale-body', 'recheck', 'fresh']);
    assert.deepEqual(s[1]?.reasons, ["dependency alpha changed without changing its contract: re-run this unit's checks"]);
    assert.deepEqual(s[1]?.recheckDeps, ['alpha']);
    assert.deepEqual(s[1]?.staleDeps, []);
    assert.equal(s[2]?.recheckDeps.length, 0, 'gamma records beta, whose node did not change');
    const text = f.run('status').stdout;
    assert.match(text, /beta\s+recheck\s+dependency alpha changed without changing its contract: re-run this unit's checks/);
    assert.match(text, /summary: 0 missing, 1 stale-body, 0 stale-dep, 1 recheck, 0 drift, 1 fresh/);
    assert.match(text, /to recheck \(a constraint changed, or a dependency changed behind an unchanged contract; run recheck, regenerate what fails\): beta/);
    // with a constraint change too: both reasons
    loosen(f);
    assert.deepEqual(st(f, 'beta')?.reasons, ["dependency alpha changed without changing its contract: re-run this unit's checks", 'constraint text changed since lock']);
    // a contract change of the dependency: stale-dep, and the node change is not reported apart
    f.edit('spec/nodes/alpha.md', '`add` never throws.', '`add` never throws, ever.');
    let b = st(f, 'beta');
    assert.equal(b?.status, 'stale-dep');
    assert.deepEqual(b?.reasons, ['alpha: contract changed']);
    assert.deepEqual(b?.recheckDeps, []);
    f.edit('spec/nodes/alpha.md', '`add` never throws, ever.', '`add` never throws.');
    // the dependant's own node changed: stale-body, the dependency's change kept as a note
    f.edit('spec/nodes/beta.md', 'Doubles numbers using alpha.', 'Doubles a number using alpha.');
    b = st(f, 'beta');
    assert.equal(b?.status, 'stale-body');
    assert.match(b?.notes.join('\n') ?? '', /dependency alpha changed without changing its contract/);
    f.rm('gen/beta/lock.json');
    assert.equal(st(f, 'beta')?.status, 'missing');
    s = statuses(f);
    assert.equal(s[2]?.status, 'recheck', "gamma: beta's node changed and the constraint did");
  });
});

test('lock: every lock form ends with the dependants it put in recheck, and the command', async () => {
  await withChain((f) => {
    clarifyAlpha(f);
    let r = clarify(f, 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /\ndependants to recheck because alpha changed \(1\):\n {2}beta {2}recheck: alpha changed without changing its contract\nnext: recheck beta\n/);
    // a full lock with the contract changed: the dependant is stale-dep
    f.edit('spec/nodes/alpha.md', '`add` never throws.', '`add` never throws, ever.');
    r = f.run('lock', 'alpha');
    assert.equal(r.code, 0);
    assert.match(r.stdout, /\ndependants to recheck because alpha changed \(1\):\n {2}beta {2}stale-dep: alpha's contract changed\nnext: recheck beta\n/);
    // a lock that changes nothing for any dependant lists none
    assert.equal(f.run('recheck').code, 0);
    r = f.run('lock', 'alpha');
    assert.doesNotMatch(r.stdout, /dependants/);
    r = f.run('lock', 'gamma');
    assert.doesNotMatch(r.stdout, /dependants/);
  });
});

test('recheck: a pass rewrites only the dependency hashes; the dependant is fresh', async () => {
  await withChain((f) => {
    const before = lockOf(f, 'beta');
    const beforeText = f.read('gen/beta/lock.json');
    clarifyAlpha(f);
    // refused, and passed over by default, while alpha is not fresh
    let r = f.run('recheck', 'beta');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to recheck beta: its dependency alpha \(stale-body\) not fresh: lock or recheck it first; lock\.json unchanged/);
    r = f.run('recheck');
    assert.equal(r.code, 0);
    assert.equal(r.stdout, 'nothing to recheck: no unit is in recheck status, and no stale-dep unit has only fresh dependencies.\nnot rechecked: beta (waits for alpha, stale-body: lock or recheck it first)\n');
    assert.equal(f.read('gen/beta/lock.json'), beforeText);
    assert.equal(clarify(f, 'alpha').code, 0);
    r = f.run('recheck');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.equal(r.stdout, 'rechecked gen/beta/ (alpha changed, contract unchanged; 1 tests passed): dependency hashes in lock.json updated\n');
    const now = lockOf(f, 'beta');
    assert.deepEqual(now.deps, { alpha: hashes(f, 'alpha') });
    assert.equal(now.deps['alpha']?.contract, before.deps['alpha']?.contract);
    assert.notEqual(now.deps['alpha']?.node, before.deps['alpha']?.node);
    assert.deepEqual({ ...now, deps: {} }, { ...before, deps: {} });
    assert.deepEqual(statuses(f).map((s) => s.status), ['fresh', 'fresh', 'fresh']);
  });
});

test('recheck: a failure prints the failing tests and leaves the lock; regenerating the code and lock --selective settle it', async () => {
  await withChain(async (f) => {
    gitCommitAll(f, 'locked');
    changeAlphaBehaviour(f);
    // the lock is written, and the dependants' checks, run against it, fail: it says so
    let r = f.run('lock', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /locked gen\/alpha\//);
    assert.match(r.stdout, /checks of the locked units that depend on alpha \(2\):\n {2}beta {3}FAILED/);
    assert.match(r.stderr, /^lock written, but the checks of 2 dependants of alpha fail against it: beta, gamma\./m);
    assert.equal(st(f, 'beta')?.status, 'recheck');
    const before = f.read('gen/beta/lock.json');
    r = f.run('recheck');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /wrote gen\/beta\/recheck\.json/);
    const rc = JSON.parse(f.read('gen/beta/recheck.json'));
    assert.deepEqual(rc.failing, [{ name: 'BETA-DBL-1, TXT-1: has add returns a + b', file: 'gen/beta/check/double.checks', ids: ['BETA-DBL-1', 'TXT-1'] }]);
    assert.deepEqual(rc.deps, ['alpha changed, contract unchanged']);
    assert.match(r.stdout, /^recheck gen\/beta\/ {2}FAILED after alpha changed without changing its contract — revise beta's node if its text assumed the old behaviour, else regenerate the code below \(code is never fixed by hand\):\n/);
    assert.match(r.stdout, /assertion gen\/beta\/check\/double\.checks: BETA-DBL-1, TXT-1: has add returns a \+ b/);
    assert.match(r.stderr, /refusing to recheck beta: check failed; lock\.json unchanged/);
    assert.equal(f.read('gen/beta/lock.json'), before);
    assert.equal(st(f, 'beta')?.status, 'recheck');
    // gamma's recheck is not caused by beta (beta's node did not change): it stays fresh
    assert.equal(st(f, 'gamma')?.status, 'fresh');
    // beta's node promised 2x and still does: its code is regenerated, the failing recheck its red-first evidence
    f.edit('gen/beta/main.txt', 'double returns add(x, x)\n', 'double returns add(x, x)\nadd returns a + b\n');
    assert.equal((await mutateChanged(f, 'beta')).code, 0);
    r = f.run('lock', '--selective', 'beta');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /locked gen\/beta\/ \(2 files, 1 tests passed; selective patch 1 since the last full lock\)\n {2}removed gen\/beta\/recheck\.json\n/);
    assert.doesNotMatch(r.stdout, /dependants to recheck/, "beta's node did not change, so gamma is not affected");
    assert.deepEqual(lockOf(f, 'beta').deps, { alpha: hashes(f, 'alpha') });
    assert.deepEqual(statuses(f).map((s) => s.status), ['fresh', 'fresh', 'fresh']);
  });
});

test('old locks: a dependency recorded by its contract hash alone is treated as matching; the next recheck or lock writes the node hash', async () => {
  await withChain((f) => {
    const raw = JSON.parse(f.read('gen/beta/lock.json'));
    raw.deps = { alpha: raw.deps.alpha.contract };
    f.write('gen/beta/lock.json', JSON.stringify(raw, null, 2) + '\n');
    assert.deepEqual(lockOf(f, 'beta').deps, { alpha: { contract: hashes(f, 'alpha').contract, node: null } });
    assert.equal(st(f, 'beta')?.status, 'fresh');
    // alpha changes behind its contract: unknowable for the old lock, so still fresh
    clarifyAlpha(f);
    assert.equal(clarify(f, 'alpha').code, 0);
    assert.equal(st(f, 'beta')?.status, 'fresh');
    // a contract change is still seen
    f.edit('spec/nodes/alpha.md', '`add` never throws.', '`add` never throws, ever.');
    assert.equal(st(f, 'beta')?.status, 'stale-dep');
    f.edit('spec/nodes/alpha.md', '`add` never throws, ever.', '`add` never throws.');
    // recheck (here of a fresh unit, by name) writes the node hash
    const r = f.run('recheck', 'beta');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.deepEqual(JSON.parse(f.read('gen/beta/lock.json')).deps, { alpha: hashes(f, 'alpha') });
    // so does a lock
    f.write('gen/beta/lock.json', JSON.stringify(raw, null, 2) + '\n');
    assert.equal(f.run('lock', 'beta').code, 0);
    assert.deepEqual(JSON.parse(f.read('gen/beta/lock.json')).deps, { alpha: hashes(f, 'alpha') });
    // a malformed record is an unreadable lock
    f.write('gen/beta/lock.json', JSON.stringify({ ...raw, deps: { alpha: { contract: 'x' } } }));
    assert.equal(readLock(f.root, 'beta'), 'invalid');
    f.write('gen/beta/lock.json', JSON.stringify({ ...raw, deps: { alpha: 7 } }));
    assert.equal(readLock(f.root, 'beta'), 'invalid');
  });
});

test('lock: a dependency whose edit is not locked yet is recorded at its locked node hash, so the dependant comes back to recheck', async () => {
  await withChain((f) => {
    const locked = lockOf(f, 'alpha').nodeHash;
    clarifyAlpha(f);
    assert.equal(f.run('lock', 'beta').code, 0);
    assert.equal(lockOf(f, 'beta').deps['alpha']?.node, locked);
    assert.equal(st(f, 'beta')?.status, 'recheck', 'its check ran against code built from the locked alpha');
    assert.equal(clarify(f, 'alpha').code, 0);
    assert.equal(f.run('recheck').code, 0);
    assert.deepEqual(statuses(f).map((s) => s.status), ['fresh', 'fresh', 'fresh']);
  });
});

test('stale-body and affected: plan, redfirst and the lock forms work, and the lock writes the current dependency hashes', async () => {
  await withChain(async (f) => {
    // beta has one requirement: changing it is the whole node, so let the selective path take it
    f.write('spec/config.json', textConfig(['text'], { selective: { warnChanged: 1, maxChanged: 1 } }));
    gitCommitAll(f, 'locked');
    clarifyAlpha(f);
    assert.equal(clarify(f, 'alpha').code, 0);
    // beta's own requirement changes: it is stale-body, with alpha's change as a note
    f.edit('spec/nodes/beta.md', 'returns `2 * x`, computed', 'returns `2 * x` truncated toward zero (`Math.trunc`), computed');
    const b = st(f, 'beta');
    assert.equal(b?.status, 'stale-body');
    assert.match(b?.notes.join('\n') ?? '', /dependency alpha changed without changing its contract/);
    const plan = JSON.parse(f.run('plan', 'beta', '--json').stdout);
    assert.equal(plan.verdict, 'selective');
    assert.deepEqual(plan.changes.changed, ['BETA-DBL-1']);
    f.write('gen/beta/check/double.checks', `${f.read('gen/beta/check/double.checks')}BETA-DBL-1: contains Math.trunc\n`);
    let r = f.run('redfirst', 'beta');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /verdict: captured — BETA-DBL-1 is captured/);
    f.edit('gen/beta/main.txt', 'double returns add(x, x)', 'double returns Math.trunc(add(x, x))');
    const m = await mutateChanged(f, 'beta');
    assert.equal(m.code, 0, m.stdout + m.stderr);
    r = f.run('lock', '--selective', 'beta');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.deepEqual(lockOf(f, 'beta').deps, { alpha: hashes(f, 'alpha') });
    // beta's node changed: gamma is to be rechecked because of it, and the lock says so
    assert.match(r.stdout, /\ndependants to recheck because beta changed \(1\):\n {2}gamma {2}recheck: beta changed without changing its contract\nnext: recheck gamma\n/);
    assert.deepEqual(statuses(f).map((s) => s.status), ['fresh', 'fresh', 'recheck']);
    // a clarification of a stale-body, affected unit writes the current hashes too
    clarifyAlpha2(f);
    assert.equal(clarify(f, 'alpha').code, 0);
    f.edit('spec/nodes/beta.md', 'Doubles numbers using alpha.', 'Doubles numbers with alpha.');
    r = clarify(f, 'beta');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.deepEqual(lockOf(f, 'beta').deps, { alpha: hashes(f, 'alpha') });
    r = f.run('recheck');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.deepEqual(statuses(f).map((s) => s.status), ['fresh', 'fresh', 'fresh']);
  });
});
const clarifyAlpha2 = (f: Fixture): void => f.edit('spec/nodes/alpha.md', 'Adds numbers.', 'Adds two numbers.');

test('recheck: a chain of three settles in one run, in build order, with constraint changes mixed in', async () => {
  await withChain((f) => {
    // alpha clarified and locked: beta in recheck by alpha; then beta clarified and locked: gamma by beta
    clarifyAlpha(f);
    assert.equal(clarify(f, 'alpha').code, 0);
    f.edit('spec/nodes/beta.md', 'Doubles numbers using alpha.', 'Doubles numbers with alpha.');
    // beta's lock writes alpha's current hashes, so it leaves only gamma to recheck
    const lb = clarify(f, 'beta');
    assert.equal(lb.code, 0, lb.stdout + lb.stderr);
    assert.match(lb.stdout, /next: recheck gamma\n/);
    assert.deepEqual(statuses(f).map((s) => s.status), ['fresh', 'fresh', 'recheck']);
    // now alpha changes again and a constraint changes: every unit is in recheck, two of them by a dependency
    clarifyAlpha2(f);
    assert.equal(clarify(f, 'alpha').code, 0);
    loosen(f);
    const s = statuses(f);
    assert.deepEqual(s.map((x) => x.status), ['recheck', 'recheck', 'recheck']);
    assert.deepEqual(s.map((x) => x.recheckDeps), [[], ['alpha'], ['beta']]);
    const r = f.run('recheck');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.equal(r.stdout, [
      'rechecked gen/alpha/ (text changed; 3 tests passed): constraint hashes in lock.json updated',
      'rechecked gen/beta/ (alpha changed, contract unchanged, text changed; 1 tests passed): dependency and constraint hashes in lock.json updated',
      'rechecked gen/gamma/ (beta changed, contract unchanged, text changed; 1 tests passed): dependency and constraint hashes in lock.json updated',
      '',
    ].join('\n'));
    assert.deepEqual(statuses(f).map((x) => x.status), ['fresh', 'fresh', 'fresh']);
    assert.deepEqual(lockOf(f, 'gamma').deps, { beta: hashes(f, 'beta') });
  });
});

test('recheck: a constraint-only recheck does not wait for a dependency; a dependency-caused one does', async () => {
  await withChain((f) => {
    // beta's node changes (stale-body): gamma's recheck is caused by beta and waits; alpha's is the constraint's
    f.edit('spec/nodes/beta.md', 'Doubles numbers using alpha.', 'Doubles numbers with alpha.');
    loosen(f);
    const r = f.run('recheck', '--json');
    assert.equal(r.code, 0, r.stdout);
    const j = JSON.parse(r.stdout);
    assert.deepEqual(j.units.map((u: { id: string; ok: boolean }) => [u.id, u.ok]), [['alpha', true]]);
    assert.deepEqual(j.skipped, [{ id: 'gamma', deps: [{ id: 'beta', status: 'stale-body' }] }]);
    assert.deepEqual(j.units[0].depNodeChanges, []);
    assert.deepEqual(statuses(f).map((x) => x.status), ['fresh', 'stale-body', 'recheck']);
  });
});
