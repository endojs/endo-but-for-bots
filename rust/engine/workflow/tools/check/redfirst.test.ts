// The enforced selective path: redfirst, lock --selective after a captured red-first run,
// and lock --clarification.
import assert from 'node:assert/strict';
import test from 'node:test';
import { checkFileHashes, filesHash, loadSpec, readLock } from '../specgraph.ts';
import { type Fixture, gitCommitAll, mutateChanged, runIn } from './fixture.ts';
import { TEXT_ALPHA5_FILES as ALPHA5_FILES, makeTextFixture as makeFixture } from './text-fixture.ts';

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

/** withLocked, with the locked generation committed: the ref a selective patch's changed lines are taken against. */
async function withCommitted(fn: (f: Fixture) => Promise<void>): Promise<void> {
  const f = makeFixture(ALPHA5_FILES);
  try {
    assert.equal(f.run('lock', 'alpha').code, 0);
    assert.equal(f.run('lock', 'beta').code, 0);
    gitCommitAll(f, 'locked');
    await fn(f);
  } finally {
    f.cleanup();
  }
}

const nodeHash = (f: Fixture): string => loadSpec(f.root).nodes.get('alpha')?.hash ?? '';
/** What redfirst.json records of the check files it ran: alpha's as they stand. */
const checks = (f: Fixture) => ({ checkFiles: checkFileHashes(f.root, 'alpha'), checkHash: filesHash(f.root, 'alpha', 'check') });
const lockOf = (f: Fixture) => {
  const l = readLock(f.root, 'alpha');
  assert.ok(l !== null && l !== 'invalid');
  return l;
};
const statusOf = (f: Fixture, id = 'alpha') => JSON.parse(f.run('status', '--json').stdout).nodes.find((n: { id: string }) => n.id === id);

/** A behaviour change of ALPHA-MUL-1 in the node. */
const editMulReq = (f: Fixture): void => f.edit('spec/nodes/alpha.md', 'returns the product of a and b.', 'returns the product of a and b, truncated toward zero (`Math.trunc`).');
/** The regenerated ALPHA-MUL-1 check: tells old from new (fails on the old code). */
const editMulTest = (f: Fixture): void => f.edit('gen/alpha/check/more.checks', 'ALPHA-MUL-1: contains a * b', 'ALPHA-MUL-1: contains Math.trunc(a * b)');
/** The regenerated code citing ALPHA-MUL-1. */
const editMulCode = (f: Fixture): void => f.edit('gen/alpha/mul.txt', 'mul returns a * b', 'mul returns Math.trunc(a * b)');

function setGeneration(f: Fixture, g: { patches: number; changed: string[] }): void {
  const lock = JSON.parse(f.read('gen/alpha/lock.json'));
  lock.generation = g;
  f.write('gen/alpha/lock.json', JSON.stringify(lock, null, 2) + '\n');
}

test('redfirst: captured — the exact redfirst.json, the verdict and the next step', () => {
  withLocked((f) => {
    editMulReq(f);
    editMulTest(f);
    const r = f.run('redfirst', 'alpha');
    assert.equal(r.code, 0, r.stderr);
    assert.equal(r.stdout, [
      'redfirst alpha: 5/6 passed, 1 failed on the old code; changed: ALPHA-MUL-1',
      '  FAIL  ALPHA-MUL-1: contains Math.trunc(a * b)  (gen/alpha/check/more.checks)',
      'wrote gen/alpha/redfirst.json',
      'verdict: captured — ALPHA-MUL-1 is captured by failing tests',
      'next: regenerate the code citing ALPHA-MUL-1 (briefs/selective-code.md, given the failing test names above), then: lock --selective alpha',
      '',
    ].join('\n'));
    assert.deepEqual(JSON.parse(f.read('gen/alpha/redfirst.json')), {
      nodeHash: nodeHash(f),
      changed: ['ALPHA-MUL-1'],
      failing: [{ name: 'ALPHA-MUL-1: contains Math.trunc(a * b)', file: 'gen/alpha/check/more.checks', ids: ['ALPHA-MUL-1'] }],
      errored: [],
      acceptedErrored: null,
      captured: ['ALPHA-MUL-1'],
      unrelatedFailures: [],
      uncapturedReasons: {},
      ...checks(f),
    });
    assert.deepEqual(Object.keys(JSON.parse(f.read('gen/alpha/redfirst.json'))), ['nodeHash', 'changed', 'failing', 'errored', 'acceptedErrored', 'captured', 'unrelatedFailures', 'uncapturedReasons', 'checkFiles', 'checkHash']);
    const j = JSON.parse(f.run('redfirst', 'alpha', '--json').stdout);
    assert.equal(j.verdict, 'captured');
    assert.deepEqual(j.tests, { tests: 6, pass: 5, fail: 1 });
  });
});

test('redfirst: partly captured — a changed ID no failing test captures is not passed without a recorded reason', () => {
  withLocked((f) => {
    editMulReq(f);
    f.edit('spec/nodes/alpha.md', 'returns the negation of x.', 'returns the negation of x, written -x.');
    editMulTest(f);
    let r = f.run('redfirst', 'alpha');
    assert.equal(r.code, 1, r.stdout + r.stderr);
    assert.match(r.stdout, /verdict: partly captured — ALPHA-MUL-1 is captured by failing tests; not captured by any failing test: ALPHA-NEG-1\nnext: get a test that tells old from new written for ALPHA-NEG-1 and run redfirst alpha again; or, where a changed requirement needs none \(reworded only\), say why: redfirst alpha --uncaptured ALPHA-NEG-1="<reason>"\n$/);
    let rf = JSON.parse(f.read('gen/alpha/redfirst.json'));
    assert.deepEqual(rf.changed, ['ALPHA-MUL-1', 'ALPHA-NEG-1']);
    assert.deepEqual(rf.failing, [{ name: 'ALPHA-MUL-1: contains Math.trunc(a * b)', file: 'gen/alpha/check/more.checks', ids: ['ALPHA-MUL-1'] }]);
    assert.deepEqual(rf.captured, ['ALPHA-MUL-1']);
    assert.deepEqual(rf.uncapturedReasons, {});
    // the selective lock refuses it
    editMulCode(f);
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /the red-first run was 'partly captured', not 'captured'/);
    f.edit('gen/alpha/mul.txt', 'mul returns Math.trunc(a * b)', 'mul returns a * b');
    // a reason for the uncaptured ID, recorded: captured
    assert.equal(f.run('redfirst', 'alpha', '--uncaptured', 'ALPHA-NOPE-1=x').code, 1);
    assert.match(f.run('redfirst', 'alpha', '--uncaptured', 'ALPHA-NOPE-1=x').stderr, /--uncaptured names ALPHA-NOPE-1, not a changed requirement \(changed: ALPHA-MUL-1, ALPHA-NEG-1\)/);
    assert.equal(f.run('redfirst', 'alpha', '--uncaptured', 'ALPHA-NEG-1').code, 2);
    r = f.run('redfirst', 'alpha', '--uncaptured', 'ALPHA-NEG-1=reworded only: -x is the negation', '--uncaptured', 'ALPHA-MUL-1=not needed');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /note: ALPHA-MUL-1 is captured, so --uncaptured for it was not recorded\nuncaptured, with a reason: ALPHA-NEG-1: reworded only: -x is the negation\n/);
    assert.match(r.stdout, /verdict: captured — ALPHA-MUL-1 is captured by failing tests\n {2}not captured by any failing test, with a recorded reason: ALPHA-NEG-1\n/);
    rf = JSON.parse(f.read('gen/alpha/redfirst.json'));
    assert.deepEqual(rf.uncapturedReasons, { 'ALPHA-NEG-1': 'reworded only: -x is the negation' });
  });
});

test('redfirst: not captured — no test fails on the old code', () => {
  withLocked((f) => {
    editMulReq(f);
    const r = f.run('redfirst', 'alpha');
    assert.equal(r.code, 0);
    assert.match(r.stdout, /redfirst alpha: 6\/6 passed, 0 failed on the old code; changed: ALPHA-MUL-1\nwrote gen\/alpha\/redfirst\.json\nverdict: not captured — no test fails on the old code\nnext: if the edit is a clarification, lock --clarification alpha; if behaviour changed, the checks do not capture it: write a test that tells old from new, or regenerate the unit fully\n$/);
    assert.deepEqual(JSON.parse(f.read('gen/alpha/redfirst.json')), { nodeHash: nodeHash(f), changed: ['ALPHA-MUL-1'], failing: [], errored: [], acceptedErrored: null, captured: [], unrelatedFailures: [], uncapturedReasons: {}, ...checks(f) });
  });
});

test('redfirst: unrelated failures — a failing test cites none of the changed IDs', () => {
  withLocked((f) => {
    editMulReq(f);
    editMulTest(f);
    f.edit('gen/alpha/check/add.checks', 'ALPHA-ADD-1: contains a + b', 'ALPHA-ADD-1: contains a - b');
    const r = f.run('redfirst', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stdout, / {2}FAIL {2}ALPHA-ADD-1: contains a - b {2}\(gen\/alpha\/check\/add\.checks\) {2}— cites none of the changed IDs\n/);
    assert.match(r.stdout, /verdict: unrelated failures — 1 failing test cites none of the changed IDs\nnext: the regenerated checks broke something, or the old code was already wrong; do not proceed selectively until that is explained\n$/);
    assert.deepEqual(JSON.parse(f.read('gen/alpha/redfirst.json')), {
      nodeHash: nodeHash(f),
      changed: ['ALPHA-MUL-1'],
      failing: [
        { name: 'ALPHA-ADD-1: contains a - b', file: 'gen/alpha/check/add.checks', ids: ['ALPHA-ADD-1'] },
        { name: 'ALPHA-MUL-1: contains Math.trunc(a * b)', file: 'gen/alpha/check/more.checks', ids: ['ALPHA-MUL-1'] },
      ],
      errored: [],
      acceptedErrored: null,
      captured: ['ALPHA-MUL-1'],
      unrelatedFailures: ['ALPHA-ADD-1: contains a - b'],
      uncapturedReasons: {},
      ...checks(f),
    });
  });
});

test('redfirst: refusals', () => {
  withLocked((f) => {
    // fresh
    let r = f.run('redfirst', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to run redfirst alpha: it is fresh, not stale-body: a red-first run follows an edit of the node/);
    // stale-dep
    f.edit('spec/nodes/alpha.md', 'never throw.', 'never throw or allocate.');
    assert.match(f.run('redfirst', 'beta').stderr, /refusing to run redfirst beta: it is stale-dep \(alpha: contract changed\), not stale-body/);
    // the contract changed: full regeneration required
    r = f.run('redfirst', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to run redfirst alpha: full regeneration required: the ## Contract section changed; after the lock, recheck the dependants: beta/);
    f.edit('spec/nodes/alpha.md', 'never throw or allocate.', 'never throw.');
    // the code was already regenerated: it must be the old code
    editMulReq(f);
    editMulTest(f);
    editMulCode(f);
    f.write('gen/alpha/extra.txt', 'x is 1\n');
    r = f.run('redfirst', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to run redfirst alpha: implementation files differ from lock\.json: extra\.txt \(added\), mul\.txt \(modified\); the red-first run is of the new checks against the OLD code, before any code is regenerated/);
    f.rm('gen/alpha/extra.txt');
    f.edit('gen/alpha/mul.txt', 'mul returns Math.trunc(a * b)', 'mul returns a * b');
    // past the thresholds the selective path is closed, but redfirst still runs: its record is
    // the evidence a clarification lock needs
    setGeneration(f, { patches: 1, changed: ['ALPHA-ADD-1', 'ALPHA-ADD-2'] });
    r = f.run('redfirst', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /note: the selective path is closed \(3 of 5 requirements changed since the last full lock, counting this change \(60%\) exceeds maxChanged \(40%\)\): this run is evidence for lock --clarification only\n/);
    setGeneration(f, { patches: 5, changed: [] });
    assert.match(f.run('redfirst', 'alpha').stdout, /note: the selective path is closed \(the patch counter is at maxPatches \(5 of 5\)\)/);
    f.rm('gen/alpha/redfirst.json');
    setGeneration(f, { patches: 0, changed: [] });
    // an old lock
    const lock = JSON.parse(f.read('gen/alpha/lock.json'));
    const saved = f.read('gen/alpha/lock.json');
    delete lock.requirements;
    delete lock.sections;
    f.write('gen/alpha/lock.json', JSON.stringify(lock));
    assert.match(f.run('redfirst', 'alpha').stderr, /refusing to run redfirst alpha: the lock predates per-requirement hashes, so what changed is unknown; regenerate the unit fully \(lock alpha\)/);
    f.write('gen/alpha/lock.json', saved);
    // no evidence was written by any refusal
    assert.equal(f.exists('gen/alpha/redfirst.json'), false);
    // unknown node, usage, invalid graph
    assert.match(f.run('redfirst', 'gamma').stderr, /refusing to run redfirst gamma: no behaviour node 'gamma'/);
    assert.equal(f.run('redfirst').code, 2);
    f.edit('spec/nodes/beta.md', 'depends: [alpha]', 'depends: [alpha, nope]');
    assert.match(f.run('redfirst', 'alpha').stderr, /refusing to run redfirst alpha: the spec graph is invalid/);
  });
});

test('redfirst.json is evidence, not code: excluded from file hashes and from hand-edit detection', () => {
  withLocked((f) => {
    f.write('gen/alpha/redfirst.json', '{"anything": true}\n');
    const c = f.run('check', 'alpha');
    assert.equal(c.code, 0, c.stdout);
    assert.doesNotMatch(c.stdout, /HAND-EDIT/);
    assert.deepEqual(statusOf(f).notes, []);
    // a full lock does not hash it, and removes it
    const r = f.run('lock', 'alpha');
    assert.equal(r.code, 0);
    assert.match(r.stdout, /removed gen\/alpha\/redfirst\.json/);
    assert.equal(Object.keys(lockOf(f).files).includes('redfirst.json'), false);
    assert.equal(f.exists('gen/alpha/redfirst.json'), false);
  });
});

test('lock --selective: the whole path — plan, redfirst, code, mutate --changed, lock', async () => {
  await withCommitted(async (f) => {
    const before = lockOf(f);
    editMulReq(f);
    assert.equal(JSON.parse(f.run('plan', 'alpha', '--json').stdout).verdict, 'selective');
    editMulTest(f);
    assert.equal(f.run('redfirst', 'alpha').code, 0);
    // before the code is regenerated: there is nothing to patch
    let r = f.run('lock', '--selective', 'alpha');
    assert.equal(r.code, 1);
    assert.equal(r.stderr, 'refusing to lock alpha --selective: no implementation file differs from lock.json: a selective lock concludes a change of the code; an edit whose checks capture nothing is a clarification (redfirst alpha, then lock --clarification alpha)\n');
    assert.equal(f.exists('gen/alpha/redfirst.json'), true, 'a refused lock keeps the evidence');
    editMulCode(f);
    // the code regenerated: no mutation of the changed lines yet
    r = f.run('lock', '--selective', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to lock alpha --selective: no gen\/alpha\/mutation\.json: the changed lines have not been mutation-tested \(mutate alpha --changed\)/);
    // a mutation run before the code changed is stale
    f.edit('gen/alpha/mul.txt', 'mul returns Math.trunc(a * b)', 'mul returns a * b');
    assert.equal((await mutateChanged(f, 'alpha')).code, 0);
    editMulCode(f);
    // the code changed since the mutation run
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /refusing to lock alpha --selective: gen\/alpha\/mutation\.json is stale: the implementation changed since it was recorded \(mutate alpha --changed\)/);
    const m = await mutateChanged(f, 'alpha');
    assert.equal(m.code, 0, m.stdout + m.stderr);
    assert.match(m.stdout, /changed lines against HEAD \([0-9a-f]{12}\): mul\.txt 2\n/);
    r = f.run('lock', '--selective', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /^mutation of the changed lines \(against HEAD \([0-9a-f]{12}\)\): (the one changed-line mutant was|all \d+ changed-line mutants were) killed\n/);
    assert.equal(r.stdout.split('\n').slice(1).join('\n'), [
      'locked gen/alpha/ (7 files, 6 tests passed; selective patch 1 since the last full lock)',
      '  requirements changed since the last full lock: ALPHA-MUL-1 (1 of 5)',
      '  removed gen/alpha/redfirst.json',
      'dependants to recheck because alpha changed (1):',
      '  beta  recheck: alpha changed without changing its contract',
      'next: recheck beta',
      'checks of the locked units that depend on alpha (1):',
      '  beta  pass  (1/1 passed, 0 failed)',
      '',
    ].join('\n'));
    assert.equal(f.exists('gen/alpha/redfirst.json'), false);
    const after = lockOf(f);
    assert.deepEqual(after.generation, { patches: 1, changed: ['ALPHA-MUL-1'] });
    const spec = loadSpec(f.root);
    assert.deepEqual(after.requirements, spec.nodes.get('alpha')?.requirementHashes);
    assert.notEqual(after.requirements?.['ALPHA-MUL-1'], before.requirements?.['ALPHA-MUL-1']);
    assert.equal(after.requirements?.['ALPHA-NEG-1'], before.requirements?.['ALPHA-NEG-1']);
    assert.deepEqual(after.sections, before.sections);
    assert.notEqual(after.files['mul.txt'], before.files['mul.txt']);
    assert.equal(statusOf(f).status, 'fresh');
    // the contract did not change, the behaviour did: beta is rechecked, not stale-dep
    assert.equal(statusOf(f, 'beta').status, 'recheck');
    assert.equal(f.run('recheck').code, 0);
    assert.equal(statusOf(f, 'beta').status, 'fresh');

    // a second patch grows generation.changed; a full lock of regenerated code resets it. The first patch is
    // committed, as the coordinator commits after each lock: its changed lines are taken against it.
    gitCommitAll(f, 'patch 1');
    f.edit('spec/nodes/alpha.md', 'returns the negation of x.', 'returns the negation of x, and `neg(0)` is 0, not -0.');
    f.edit('gen/alpha/check/more.checks', 'ALPHA-NEG-1: contains -x\n', 'ALPHA-NEG-1: contains -x\nALPHA-NEG-1: contains 0 - x\n');
    assert.equal(f.run('redfirst', 'alpha').code, 0);
    f.edit('gen/alpha/neg.txt', 'neg returns -x', 'neg returns -x, written 0 - x');
    assert.equal((await mutateChanged(f, 'alpha')).code, 0);
    assert.deepEqual(JSON.parse(f.read('gen/alpha/mutation.json')).changed.lines, { 'neg.txt': [[2, 2]] });
    r = f.run('lock', '--selective', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /requirements changed since the last full lock: ALPHA-MUL-1, ALPHA-NEG-1 \(2 of 5\)/);
    assert.match(r.stdout, /warning: alpha: 2 of 5 requirements changed since the last full lock, counting this change \(40%\) \(warn at 25%, refused above 40%\); regenerate it fully/);
    assert.deepEqual(lockOf(f).generation, { patches: 2, changed: ['ALPHA-MUL-1', 'ALPHA-NEG-1'] });
    // a full lock that changes no implementation file keeps it
    assert.equal(f.run('lock', 'alpha').code, 0);
    assert.deepEqual(lockOf(f).generation, { patches: 2, changed: ['ALPHA-MUL-1', 'ALPHA-NEG-1'] });
    f.edit('gen/alpha/neg.txt', 'neg returns -x, written 0 - x', 'neg returns -x, written 0 - x, always');
    assert.equal(f.run('lock', '--regenerated', 'regenerated fully', 'alpha').code, 0);
    assert.deepEqual(lockOf(f).generation, { patches: 0, changed: [] });
  });
});

test('lock --selective: warns about changed implementation files that cite none of the changed IDs', async () => {
  await withCommitted(async (f) => {
    editMulReq(f);
    editMulTest(f);
    assert.equal(f.run('redfirst', 'alpha').code, 0);
    editMulCode(f);
    f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns a + b, always');
    f.write('gen/alpha/util.txt', 'one is 1\n');
    f.rm('gen/alpha/types.txt');
    // the new file is changed wholly; no check reads it, so its one mutant survives until classed
    let m = await mutateChanged(f, 'alpha');
    assert.equal(m.code, 1, m.stdout + m.stderr);
    const surv: { id: string; file: string }[] = JSON.parse(f.read('gen/alpha/mutation.json')).mutants.filter((y: { outcome: string }) => y.outcome === 'survived');
    assert.deepEqual(surv.map((x) => x.file), ['util.txt']);
    m = await runIn(f, ['mutate', 'alpha', ...surv.flatMap((x) => ['--classify', `${x.id}=equivalent`, '--note', 'nothing uses util.txt'])]);
    assert.equal(m.code, 0, m.stdout + m.stderr);
    const r = f.run('lock', '--selective', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /warning: implementation files changed that cite none of the changed requirements \(ALPHA-MUL-1\): add\.txt \(modified\), types\.txt \(removed\), util\.txt \(added\)/);
    assert.doesNotMatch(r.stdout, /mul\.txt/);
  });
});

test('lock --selective: refusals on a node edit', () => {
  withLocked((f) => {
    const saved = f.read('gen/alpha/lock.json');
    editMulReq(f);
    editMulTest(f);
    editMulCode(f);
    // no evidence
    let r = f.run('lock', '--selective', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to lock alpha --selective: no gen\/alpha\/redfirst\.json: run the regenerated checks against the old code first \(redfirst alpha\)/);
    // evidence recorded for another version of the node
    f.write('gen/alpha/redfirst.json', JSON.stringify({ nodeHash: 'f'.repeat(64), changed: ['ALPHA-MUL-1'], failing: [{ name: 'ALPHA-MUL-1: multiplies', file: 'gen/alpha/check/more.checks', ids: ['ALPHA-MUL-1'] }], errored: [], acceptedErrored: null, captured: ['ALPHA-MUL-1'], unrelatedFailures: [] }));
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /redfirst\.json was recorded for another version of the node \(it changed since\); run redfirst alpha again/);
    // evidence whose verdict is not captured
    f.write('gen/alpha/redfirst.json', JSON.stringify({ nodeHash: nodeHash(f), changed: ['ALPHA-MUL-1'], failing: [], errored: [], acceptedErrored: null, captured: [], unrelatedFailures: [], ...checks(f) }));
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /the red-first run was 'not captured', not 'captured'/);
    f.write('gen/alpha/redfirst.json', JSON.stringify({ nodeHash: nodeHash(f), changed: ['ALPHA-MUL-1'], failing: [{ name: 'x', file: '', ids: [] }], errored: [], acceptedErrored: null, captured: ['ALPHA-MUL-1'], unrelatedFailures: ['x'], ...checks(f) }));
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /the red-first run was 'unrelated failures', not 'captured'/);
    // a record without the check files it ran (written before they were recorded) is refused
    f.write('gen/alpha/redfirst.json', JSON.stringify({ nodeHash: nodeHash(f), changed: ['ALPHA-MUL-1'], failing: [{ name: 'ALPHA-MUL-1: multiplies', file: 'gen/alpha/check/more.checks', ids: ['ALPHA-MUL-1'] }], errored: [], acceptedErrored: null, captured: ['ALPHA-MUL-1'], unrelatedFailures: [] }));
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /redfirst\.json does not record the check files it ran; run redfirst alpha again/);
    // errored checks: refused like any verdict but captured
    const capturedRf = { nodeHash: nodeHash(f), changed: ['ALPHA-MUL-1'], failing: [{ name: 'ALPHA-MUL-1: multiplies', file: 'gen/alpha/check/more.checks', ids: ['ALPHA-MUL-1'] }], captured: ['ALPHA-MUL-1'], unrelatedFailures: [], ...checks(f) };
    f.write('gen/alpha/redfirst.json', JSON.stringify({ ...capturedRf, errored: [{ name: 'ALPHA-MUL-1: helper', file: 'gen/alpha/check/more.checks', ids: ['ALPHA-MUL-1'], error: 'boom' }], acceptedErrored: null }));
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /the red-first run was 'errored checks', not 'captured'/);
    // a redfirst.json written before errored tests were told apart is not evidence
    f.write('gen/alpha/redfirst.json', JSON.stringify(capturedRf));
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /gen\/alpha\/redfirst\.json is unreadable; run redfirst alpha again/);
    f.write('gen/alpha/redfirst.json', JSON.stringify({ ...capturedRf, errored: [], acceptedErrored: '' }));
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /gen\/alpha\/redfirst\.json is unreadable/);
    f.write('gen/alpha/redfirst.json', '{"nodeHash": 1}');
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /gen\/alpha\/redfirst\.json is unreadable; run redfirst alpha again/);
    // the cumulative changed fraction above maxChanged
    setGeneration(f, { patches: 1, changed: ['ALPHA-ADD-1', 'ALPHA-ADD-2'] });
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /refusing to lock alpha --selective: 3 of 5 requirements changed since the last full lock, counting this change \(60%\), above maxChanged \(40%\); regenerate the unit fully and lock it with: lock alpha/);
    setGeneration(f, { patches: 0, changed: [] });
    // the contract changed
    f.edit('spec/nodes/alpha.md', 'never throw.', 'never throw or allocate.');
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /refusing to lock alpha --selective: the ## Contract section changed since the lock; regenerate the unit fully \(lock alpha\), then recheck its dependants: beta/);
    f.edit('spec/nodes/alpha.md', 'never throw or allocate.', 'never throw.');
    // an old lock
    const old = JSON.parse(f.read('gen/alpha/lock.json'));
    delete old.requirements;
    delete old.sections;
    f.write('gen/alpha/lock.json', JSON.stringify(old));
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /refusing to lock alpha --selective: the lock predates per-requirement hashes, so what changed is unknown; regenerate the unit fully and lock it with: lock alpha/);
    f.write('gen/alpha/lock.json', saved);
    assert.equal(f.read('gen/alpha/lock.json'), saved, 'every refusal leaves the lock');
  });
});

test('lock --clarification: text changed, no code changed; the generation is kept', () => {
  withLocked((f) => {
    setGeneration(f, { patches: 2, changed: ['ALPHA-ADD-1'] });
    const before = lockOf(f);
    f.edit('spec/nodes/alpha.md', 'returns the negation of x.', 'returns the negation of x (`-x`).');
    f.edit('spec/nodes/alpha.md', 'Arithmetic on numbers.', 'Arithmetic on finite numbers.');
    // a check may be regenerated (here renamed) in a clarification
    f.edit('gen/alpha/check/more.checks', 'ALPHA-NEG-1: contains -x', 'ALPHA-NEG-1: contains neg returns -x');
    assert.equal(JSON.parse(f.run('plan', 'alpha', '--json').stdout).verdict, 'selective');
    // the red-first run of the checks as they stand: nothing captured
    assert.match(f.run('redfirst', 'alpha').stdout, /verdict: not captured/);
    const r = f.run('lock', '--clarification', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.equal(r.stdout, 'locked gen/alpha/ (7 files, 6 tests passed; clarification; generation unchanged: 2 selective patches since the last full lock)\n  removed gen/alpha/redfirst.json\ndependants to recheck because alpha changed (1):\n  beta  recheck: alpha changed without changing its contract\nnext: recheck beta\nchecks of the locked units that depend on alpha (1):\n  beta  pass  (1/1 passed, 0 failed)\n');
    const after = lockOf(f);
    assert.deepEqual(after.generation, { patches: 2, changed: ['ALPHA-ADD-1'] });
    assert.notEqual(after.requirements?.['ALPHA-NEG-1'], before.requirements?.['ALPHA-NEG-1']);
    assert.notEqual(after.sections?.other, before.sections?.other);
    assert.equal(after.nodeHash, nodeHash(f));
    assert.notEqual(after.files['check/more.checks'], before.files['check/more.checks']);
    assert.equal(statusOf(f).status, 'fresh');
    // a whitespace-only edit is a clarification too
    f.edit('spec/nodes/alpha.md', 'Arithmetic on finite numbers.', 'Arithmetic on finite numbers.   ');
    assert.match(f.run('redfirst', 'alpha').stdout, /changed: \(no requirement\)\nwrote gen\/alpha\/redfirst\.json\nverdict: not captured/);
    assert.equal(f.run('lock', '--clarification', 'alpha').code, 0);
  });
});

test('lock --clarification: refusals', () => {
  withLocked((f) => {
    const saved = f.read('gen/alpha/lock.json');
    // fresh: nothing to clarify
    let r = f.run('lock', '--clarification', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to lock alpha --clarification: it is fresh, not stale-body: a clarification lock follows an edit of the node/);
    f.edit('spec/nodes/alpha.md', 'returns the negation of x.', 'returns the negation of x (`-x`).');
    // an implementation file changed
    f.edit('gen/alpha/neg.txt', 'neg returns -x', 'neg returns -x, written 0 - x');
    r = f.run('lock', '--clarification', 'alpha');
    assert.match(r.stderr, /refusing to lock alpha --clarification: implementation files differ from lock\.json, so this is not a clarification: neg\.txt \(modified\); a code change takes redfirst and lock --selective, or a full lock/);
    f.edit('gen/alpha/neg.txt', 'neg returns -x, written 0 - x', 'neg returns -x');
    // no red-first run
    r = f.run('lock', '--clarification', 'alpha');
    assert.equal(r.stderr, 'refusing to lock alpha --clarification: no gen/alpha/redfirst.json: a clarification lock needs a red-first run of the checks as they stand that captures no changed requirement (redfirst alpha)\n');
    // a red-first run that captures the changed requirement: behaviour changed after all
    f.edit('gen/alpha/check/more.checks', 'ALPHA-NEG-1: contains -x', 'ALPHA-NEG-1: lacks -x');
    assert.match(f.run('redfirst', 'alpha').stdout, /verdict: captured/);
    r = f.run('lock', '--clarification', 'alpha');
    assert.equal(r.code, 1);
    assert.equal(r.stderr, "refusing to lock alpha --clarification: the red-first run was 'captured', not 'not captured' (gen/alpha/redfirst.json): a failing test captures ALPHA-NEG-1, so behaviour changed; treat the edit as a behaviour change (regenerate the code citing it, then lock --selective alpha)\n");
    // the checks changed after a not-captured run
    f.edit('gen/alpha/check/more.checks', 'ALPHA-NEG-1: lacks -x', 'ALPHA-NEG-1: contains -x');
    assert.match(f.run('redfirst', 'alpha').stdout, /verdict: not captured/);
    f.edit('gen/alpha/check/more.checks', 'ALPHA-NEG-1: contains -x\n', 'ALPHA-NEG-1: contains -x\nALPHA-NEG-1: contains neg\n');
    assert.equal(f.run('lock', '--clarification', 'alpha').stderr, 'refusing to lock alpha --clarification: the check files changed since the red-first run (check/more.checks (modified)); run redfirst alpha again\n');
    f.edit('gen/alpha/check/more.checks', 'ALPHA-NEG-1: contains -x\nALPHA-NEG-1: contains neg\n', 'ALPHA-NEG-1: contains -x\n');
    // the full check fails (a constraint check: the checks themselves pass)
    f.edit('gen/alpha/check/more.checks', 'ALPHA-NEG-1: contains -x\n', 'ALPHA-NEG-1, ALPHA-NOPE-9: contains -x\n');
    assert.match(f.run('redfirst', 'alpha').stdout, /verdict: not captured/);
    r = f.run('lock', '--clarification', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to lock alpha --clarification: check failed/);
    f.edit('gen/alpha/check/more.checks', 'ALPHA-NEG-1, ALPHA-NOPE-9: contains -x\n', 'ALPHA-NEG-1: contains -x\n');
    // the contract changed
    f.edit('spec/nodes/alpha.md', 'never throw.', 'never throw or allocate.');
    assert.match(f.run('lock', '--clarification', 'alpha').stderr, /refusing to lock alpha --clarification: the ## Contract section changed since the lock, which is never a clarification; regenerate the unit fully \(lock alpha\)/);
    f.edit('spec/nodes/alpha.md', 'never throw or allocate.', 'never throw.');
    // an old lock
    const old = JSON.parse(saved);
    delete old.requirements;
    delete old.sections;
    f.write('gen/alpha/lock.json', JSON.stringify(old));
    assert.match(f.run('lock', '--clarification', 'alpha').stderr, /refusing to lock alpha --clarification: the lock predates per-requirement hashes/);
    f.write('gen/alpha/lock.json', saved);
    // no lock; both forms at once
    f.rm('gen/beta/lock.json');
    assert.match(f.run('lock', '--clarification', 'beta').stderr, /refusing to lock beta --clarification: gen\/beta\/ has no lock\.json; the first lock of a unit is a full lock/);
    assert.equal(f.run('lock', '--selective', '--clarification', 'alpha').code, 2);
    assert.equal(f.read('gen/alpha/lock.json'), saved);
  });
});

test('lock --selective: the red-first evidence is bound to the checks that produced it', async () => {
  await withCommitted(async (f) => {
    // captured with the regenerated check; then the check is put back to assert the OLD behaviour
    f.edit('spec/nodes/alpha.md', '- **ALPHA-MUL-2** `mul(a, 0)` is 0 for every positive a.', '- **ALPHA-MUL-2** `mul(a, 0)` is -1 for every positive a.');
    const orig = f.read('gen/alpha/check/more.checks');
    f.edit('gen/alpha/check/more.checks', 'ALPHA-MUL-2: contains a * b', 'ALPHA-MUL-2: contains mul(a, 0) is -1');
    assert.match(f.run('redfirst', 'alpha').stdout, /verdict: captured/);
    f.write('gen/alpha/check/more.checks', orig);
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /the check files differ from the ones the red-first run ran: check\/more\.checks \(modified\)/);
    // with a code change, the checks that pass are not the ones that failed red-first
    f.edit('gen/alpha/neg.txt', 'neg returns -x', 'neg returns -x, written 0 - x');
    assert.equal((await mutateChanged(f, 'alpha')).code, 0);
    let r = f.run('lock', '--selective', 'alpha');
    assert.equal(r.code, 1);
    // a target that names no killing-test files lets none be added
    assert.equal(r.stderr, 'refusing to lock alpha --selective: the check files differ from the ones the red-first run ran: check/more.checks (modified); after it no check file may be added. Put the checks back, or run redfirst alpha again on the old code\n');
    // any added check file is refused too
    f.edit('gen/alpha/check/more.checks', 'ALPHA-MUL-2: contains a * b', 'ALPHA-MUL-2: contains mul(a, 0) is -1');
    f.write('gen/alpha/check/extra.checks', 'ALPHA-NEG-1: contains -x\n');
    r = f.run('lock', '--selective', 'alpha');
    assert.match(r.stderr, /the check files differ from the ones the red-first run ran: check\/extra\.checks \(added\)/);
    assert.equal(statusOf(f).status, 'stale-body');
  });
});

test('lock --clarification past the thresholds: redfirst still runs, and its not-captured record is what the lock needs', () => {
  withLocked((f) => {
    setGeneration(f, { patches: 5, changed: ['ALPHA-ADD-1', 'ALPHA-ADD-2'] });
    f.edit('spec/nodes/alpha.md', 'returns the negation of x.', 'returns the negation of x (`-x`).');
    assert.equal(JSON.parse(f.run('plan', 'alpha', '--json').stdout).verdict, 'full');
    const r = f.run('redfirst', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /note: the selective path is closed \(the patch counter is at maxPatches \(5 of 5\); 3 of 5 requirements .*\): this run is evidence for lock --clarification only\nwrote gen\/alpha\/redfirst\.json\nverdict: not captured/);
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /maxPatches/);
    const l = f.run('lock', '--clarification', 'alpha');
    assert.equal(l.code, 0, l.stdout + l.stderr);
    assert.deepEqual(lockOf(f).generation, { patches: 5, changed: ['ALPHA-ADD-1', 'ALPHA-ADD-2'] });
  });
});
