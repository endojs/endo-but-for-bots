// Constraint changes: status `recheck` and the `recheck` command.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import test from 'node:test';
import { loadSpec, readLock } from '../specgraph.ts';
import { type Fixture, gitCommitAll, mutateChanged } from './fixture.ts';
import { makeTextFixture } from './text-fixture.ts';

const sha = (s: string): string => createHash('sha256').update(s).digest('hex');

/** A constraint no target mechanises, so that one can be removed while others stay. */
const NOTES = { 'spec/constraints/notes.md': '---\nid: notes\nkind: constraint\nscope: all\n---\n# Notes\n\n- **NOTE-1** Something manual.\n' };
const makeFixture = (files: Record<string, string> = {}): Fixture => makeTextFixture({ ...NOTES, ...files });

function withLocked(fn: (f: Fixture) => void, files: Record<string, string> = {}): void {
  const f = makeFixture(files);
  try {
    assert.equal(f.run('lock', 'alpha').code, 0);
    assert.equal(f.run('lock', 'beta').code, 0);
    fn(f);
  } finally {
    f.cleanup();
  }
}

const statuses = (f: Fixture): { id: string; status: string; reasons: string[]; notes: string[]; constraintChanges: { id: string; change: string }[] }[] =>
  JSON.parse(f.run('status', '--json').stdout).nodes;

/** Loosen a constraint without changing any requirement: its hash changes. */
const loosen = (f: Fixture): void => f.edit('spec/constraints/text.md', '# Text units', '# Text units\n\nA sentence added.');

test('recheck status: a changed, added or removed constraint makes a fresh unit recheck, naming the constraints', () => {
  withLocked((f) => {
    loosen(f);
    let s = statuses(f);
    assert.deepEqual(s.map((n) => n.status), ['recheck', 'recheck']);
    assert.deepEqual(s[0]?.reasons, ['constraint text changed since lock']);
    assert.deepEqual(s[0]?.constraintChanges, [{ id: 'text', change: 'changed' }]);
    const text = f.run('status').stdout;
    assert.match(text, /alpha\s+recheck\s+constraint text changed since lock/);
    assert.match(text, /summary: 0 missing, 0 stale-body, 0 stale-dep, 2 recheck, 0 drift, 0 fresh/);
    assert.match(text, /to recheck \(a constraint changed, or a dependency changed behind an unchanged contract; run recheck, regenerate what fails\): alpha, beta/);
    assert.doesNotMatch(text, /to \(re\)generate/);

    // removed
    f.rm('spec/constraints/notes.md');
    s = statuses(f);
    assert.deepEqual(s[0]?.constraintChanges, [{ id: 'notes', change: 'removed' }, { id: 'text', change: 'changed' }]);
    assert.match(s[0]?.reasons.join('\n') ?? '', /constraint notes removed since lock/);

    // added (a constraint whose scope now includes the unit)
    f.write('spec/constraints/extra.md', '---\nid: extra\nkind: constraint\nscope: [alpha]\n---\n# Extra\n\n- **EXTRA-1** Something manual.\n');
    s = statuses(f);
    assert.deepEqual(s[0]?.constraintChanges.map((c) => `${c.id} ${c.change}`), ['extra added', 'notes removed', 'text changed']);
    assert.deepEqual(s[1]?.constraintChanges.map((c) => c.id), ['notes', 'text']);
  });
});

test('recheck status: missing, stale-body and stale-dep take precedence; the change stays as a note', () => {
  withLocked((f) => {
    loosen(f);
    f.edit('spec/nodes/alpha.md', 'Adds numbers.', 'Adds two numbers.');
    let s = statuses(f);
    assert.equal(s[0]?.status, 'stale-body');
    assert.deepEqual(s[0]?.reasons, ['node changed since lock']);
    assert.match(s[0]?.notes.join('\n') ?? '', /constraint text changed since lock/);
    assert.equal(s[1]?.status, 'recheck');
    f.edit('spec/nodes/alpha.md', '`add` never throws.', '`add` never throws, ever.');
    s = statuses(f);
    assert.equal(s[1]?.status, 'stale-dep');
    f.rm('gen/beta/lock.json');
    assert.equal(statuses(f)[1]?.status, 'missing');
  });
});

test('recheck: passes, and rewrites only the constraint hashes of the lock', () => {
  withLocked((f) => {
    const before = { alpha: readLock(f.root, 'alpha'), beta: readLock(f.root, 'beta') };
    loosen(f);
    f.rm('spec/constraints/notes.md');
    // default: every unit in recheck status
    const r = f.run('recheck');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /rechecked gen\/alpha\/ \(notes removed, text changed; 3 tests passed\): constraint hashes in lock\.json updated/);
    assert.match(r.stdout, /rechecked gen\/beta\//);
    const spec = loadSpec(f.root);
    for (const id of ['alpha', 'beta'] as const) {
      const old = before[id];
      const now = readLock(f.root, id);
      assert.ok(old !== null && old !== 'invalid' && now !== null && now !== 'invalid');
      assert.equal(now.nodeHash, old.nodeHash);
      assert.deepEqual(now.deps, old.deps);
      assert.deepEqual(now.files, old.files);
      assert.deepEqual(now.generation, old.generation);
      assert.deepEqual(Object.keys(now.constraints), ['text', 'traceability']);
      assert.equal(now.constraints['text'], spec.constraints.get('text')?.hash);
      assert.notEqual(now.constraints['text'], old.constraints['text']);
      assert.equal(now.constraints['traceability'], old.constraints['traceability']);
    }
    assert.deepEqual(statuses(f).map((n) => n.status), ['fresh', 'fresh']);
    // nothing left to recheck
    const again = f.run('recheck');
    assert.equal(again.code, 0);
    assert.match(again.stdout, /nothing to recheck/);
    // a fresh unit named explicitly is re-verified, its lock unchanged
    const lockText = f.read('gen/alpha/lock.json');
    const fresh = f.run('recheck', 'alpha');
    assert.equal(fresh.code, 0, fresh.stderr);
    assert.match(fresh.stdout, /rechecked gen\/alpha\/ \(constraints unchanged;/);
    assert.equal(f.read('gen/alpha/lock.json'), lockText);
  });
});

test('recheck: a lock without generation keeps it absent', () => {
  withLocked((f) => {
    const lock = JSON.parse(f.read('gen/alpha/lock.json'));
    delete lock.generation;
    f.write('gen/alpha/lock.json', JSON.stringify(lock, null, 2) + '\n');
    loosen(f);
    assert.equal(f.run('recheck', 'alpha').code, 0);
    const now = JSON.parse(f.read('gen/alpha/lock.json'));
    assert.equal('generation' in now, false);
    assert.deepEqual(Object.keys(now), ['id', 'nodeHash', 'requirements', 'sections', 'deps', 'constraints', 'files']);
  });
});

test('recheck: a tightened constraint that fails lists requirement IDs with file:line and changes nothing', () => {
  // Locked while the text constraint did not cover alpha, with a line too long in the code.
  const f = makeFixture({ 'gen/alpha/add.txt': `req: ALPHA-ADD-1, ALPHA-ADD-2\nadd returns a + b ${'and so on '.repeat(8)}\n` });
  try {
    f.edit('spec/constraints/text.md', 'scope: all', 'scope: [beta]');
    assert.equal(f.run('lock', 'alpha').code, 0);
    f.edit('spec/constraints/text.md', 'scope: [beta]', 'scope: all');
    const s = statuses(f);
    assert.equal(s[0]?.status, 'recheck');
    assert.deepEqual(s[0]?.reasons, ['constraint text added since lock']);
    const before = f.read('gen/alpha/lock.json');
    const r = f.run('recheck', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /recheck gen\/alpha\/ {2}FAILED — regenerate the files below/);
    assert.match(r.stdout, /^ {2}TXT-1 +gen\/alpha\/add\.txt:2 {2}line is 98 characters \(at most 80\)/m);
    assert.doesNotMatch(r.stdout, /pass /);
    assert.match(r.stderr, /refusing to recheck alpha: check failed; lock\.json unchanged/);
    assert.equal(f.read('gen/alpha/lock.json'), before);
    const j = JSON.parse(f.run('recheck', 'alpha', '--json').stdout);
    assert.equal(j.ok, false);
    assert.equal(j.units[0].refused, 'check failed');
    assert.match(j.units[0].failures.join('\n'), /TXT-1/);
  } finally {
    f.cleanup();
  }
});

test('recheck: failing unit tests are listed', () => {
  withLocked((f) => {
    // A constraint change, and a test that fails although the lock records it (so it is no hand edit).
    loosen(f);
    f.edit('gen/alpha/check/add.checks', 'ALPHA-ADD-1: contains a + b', 'ALPHA-ADD-1: contains a - b');
    const lock = JSON.parse(f.read('gen/alpha/lock.json'));
    lock.files['check/add.checks'] = sha(f.read('gen/alpha/check/add.checks'));
    f.write('gen/alpha/lock.json', JSON.stringify(lock, null, 2) + '\n');
    const r = f.run('recheck', 'alpha');
    assert.equal(r.code, 1, r.stdout);
    assert.match(r.stdout, /^ {2}tests +2\/3 passed, 1 failed/m);
    assert.match(r.stdout, /assertion gen\/alpha\/check\/add\.checks: ALPHA-ADD-1: contains a - b/);
  });
});

test('recheck: refuses hand edits, stale or missing units, unknown nodes and an invalid graph', () => {
  withLocked((f) => {
    loosen(f);
    // hand edit
    f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns a + b, always');
    const before = f.read('gen/alpha/lock.json');
    let r = f.run('recheck', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to recheck alpha: files differ from lock\.json \(code is never fixed by hand\): add\.txt \(modified\); lock\.json unchanged/);
    assert.equal(f.read('gen/alpha/lock.json'), before);
    // one refused unit does not stop the others (beta's recheck is a constraint's, not its dependency's)
    r = f.run('recheck', 'alpha', 'beta');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /rechecked gen\/beta\//);
    assert.match(r.stderr, /refusing to recheck alpha/);
    f.edit('gen/alpha/add.txt', 'add returns a + b, always', 'add returns a + b');

    // stale-body
    f.edit('spec/nodes/alpha.md', 'Adds numbers.', 'Adds two numbers.');
    r = f.run('recheck', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to recheck alpha: it is stale-body \(node changed since lock\), not otherwise fresh: regenerate it/);
    // beta is now to be rechecked because alpha's node changed: that waits for alpha
    r = f.run('recheck', 'alpha', 'beta');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to recheck beta: its dependency alpha \(stale-body\) not fresh: lock or recheck it first/);
    f.edit('spec/nodes/alpha.md', 'Adds two numbers.', 'Adds numbers.');

    // missing
    f.rm('gen/beta/lock.json');
    assert.match(f.run('recheck', 'beta').stderr, /refusing to recheck beta: it is missing \(no lock\.json\)/);
    // unknown node
    assert.match(f.run('recheck', 'gamma').stderr, /refusing to recheck gamma: no behaviour node 'gamma'/);
    // invalid graph
    f.edit('spec/nodes/beta.md', 'depends: [alpha]', 'depends: [alpha, nope]');
    r = f.run('recheck', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to recheck alpha: the spec graph is invalid/);
    assert.equal(f.read('gen/alpha/lock.json'), before);
  });
});

test('recheck status: a lock clears it (a lock recomputes every hash); lock --selective needs a failing recheck', async () => {
  const f = makeFixture();
  try {
    assert.equal(f.run('lock', 'alpha').code, 0);
    assert.equal(f.run('lock', 'beta').code, 0);
    gitCommitAll(f, 'locked');
    loosen(f);
    assert.deepEqual(statuses(f).map((n) => n.status), ['recheck', 'recheck']);
    // in recheck, but no recheck has failed: nothing to patch
    let r = f.run('lock', '--selective', 'alpha');
    assert.equal(r.code, 1);
    assert.equal(r.stderr, 'refusing to lock alpha --selective: no failing recheck is recorded (gen/alpha/recheck.json): run recheck alpha first; a recheck that passes leaves nothing to patch\n');
    assert.equal(f.run('lock', 'beta').code, 0);
    // a recheck that passes settles the unit and leaves no record
    r = f.run('recheck', 'alpha');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.equal(f.exists('gen/alpha/recheck.json'), false);
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /nothing it was locked against changed \(it is fresh\)/);
    assert.deepEqual(statuses(f).map((n) => n.status), ['fresh', 'fresh']);
    assert.equal(JSON.parse(f.read('gen/alpha/lock.json')).generation.patches, 0);
  } finally {
    f.cleanup();
  }
});

test('recheck status: a constraint change (one invisible byte) does not open a selective lock of hand-edited code', async () => {
  const f = makeFixture();
  try {
    assert.equal(f.run('lock', 'alpha').code, 0);
    gitCommitAll(f, 'locked');
    f.edit('spec/constraints/text.md', '# ', '# \u200b');
    f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns a + b, but 7 for 7 (a hand edit)');
    assert.equal(statuses(f)[0]?.status, 'recheck');
    const m = await mutateChanged(f, 'alpha');
    assert.ok(m.code === 0 || m.code === 1, m.stdout + m.stderr);
    const before = f.read('gen/alpha/lock.json');
    let r = f.run('lock', '--selective', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /no failing recheck is recorded \(gen\/alpha\/recheck\.json\): run recheck alpha first/);
    // the recheck itself refuses the hand edit and records nothing
    r = f.run('recheck', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to recheck alpha: files differ from lock\.json \(code is never fixed by hand\): add\.txt \(modified\)/);
    assert.equal(f.exists('gen/alpha/recheck.json'), false);
    // a forged or outdated record does not pass either: it is bound to the checks
    f.write('gen/alpha/recheck.json', JSON.stringify({ nodeHash: loadSpec(f.root).nodes.get('alpha')?.hash, checkHash: 'x', implHash: 'y', failing: [], findings: [], constraints: [], deps: [] }));
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /the check files changed since the failing recheck/);
    f.write('gen/alpha/recheck.json', '{}');
    assert.match(f.run('lock', '--selective', 'alpha').stderr, /gen\/alpha\/recheck\.json is unreadable; run recheck alpha again/);
    assert.equal(f.read('gen/alpha/lock.json'), before);
  } finally {
    f.cleanup();
  }
});

// A dependency's contract changed: the dependant is rechecked, and regenerated only if that fails.

/** A contract change of alpha that its code and beta still satisfy; alpha is then fully locked. */
const changeAlphaContract = (f: Fixture): void => f.edit('spec/nodes/alpha.md', '`add` never throws.', '`add` never throws, ever.');

test('recheck stale-dep: a pass rewrites only the dependency contract hashes', () => {
  withLocked((f) => {
    const before = readLock(f.root, 'beta');
    changeAlphaContract(f);
    assert.equal(f.run('lock', 'alpha').code, 0);
    assert.equal(statuses(f)[1]?.status, 'stale-dep');
    const r = f.run('recheck');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.equal(r.stdout, 'rechecked gen/beta/ (alpha contract changed; 1 tests passed): dependency hashes in lock.json updated\n');
    const now = readLock(f.root, 'beta');
    assert.ok(before !== null && before !== 'invalid' && now !== null && now !== 'invalid');
    const alpha = loadSpec(f.root).nodes.get('alpha');
    assert.deepEqual(now.deps, { alpha: { contract: alpha?.contractHash, node: alpha?.hash } });
    assert.notEqual(now.deps['alpha']?.contract, before.deps['alpha']?.contract);
    assert.notEqual(now.deps['alpha']?.node, before.deps['alpha']?.node);
    assert.deepEqual({ ...now, deps: {} }, { ...before, deps: {} });
    assert.deepEqual(statuses(f).map((n) => n.status), ['fresh', 'fresh']);
  });
});

test('recheck stale-dep: a failure prints what failed and leaves the lock; the unit must be regenerated', () => {
  withLocked((f) => {
    // alpha's contract and code change so that beta's check, which reads alpha's text, fails
    f.edit('spec/nodes/alpha.md', 'export function add(a: number, b: number): number;', 'export function add(a: number, b: number): string;');
    f.edit('spec/nodes/alpha.md', 'returns the sum of a and b.', 'returns the sum of a and b as a decimal string.');
    f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns String(a + b)');
    // the lock is written; its dependant's check fails against it, and the lock says so
    const l = f.run('lock', 'alpha');
    assert.equal(l.code, 1);
    assert.match(l.stderr, /^lock written, but the checks of 1 dependant of alpha fail against it: beta\./m);
    const before = f.read('gen/beta/lock.json');
    const r = f.run('recheck', 'beta');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /recheck gen\/beta\/ {2}FAILED against the new contract of alpha — regenerate the unit \(code is never fixed by hand\):/);
    assert.match(r.stdout, /^ {2}tests +0\/1 passed, 1 failed/m);
    assert.match(r.stderr, /refusing to recheck beta: check failed; lock\.json unchanged/);
    assert.equal(f.read('gen/beta/lock.json'), before);
    assert.equal(statuses(f)[1]?.status, 'stale-dep');
  }, { 'gen/beta/check/double.checks': 'BETA-DBL-1, TXT-1: has add returns a + b\n' });
});

test('recheck stale-dep: refused while a dependency is not fresh; not picked by default', () => {
  withLocked((f) => {
    changeAlphaContract(f);
    const before = f.read('gen/beta/lock.json');
    let r = f.run('recheck', 'beta');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /refusing to recheck beta: its dependency alpha \(stale-body\) not fresh: lock or recheck it first; lock\.json unchanged/);
    r = f.run('recheck');
    assert.equal(r.code, 0);
    assert.match(r.stdout, /nothing to recheck/);
    assert.equal(f.read('gen/beta/lock.json'), before);
    // a stale-dep unit whose own node also changed is stale-body: regenerated, not rechecked
    f.edit('spec/nodes/beta.md', 'Doubles numbers using alpha.', 'Doubles a number using alpha.');
    assert.match(f.run('recheck', 'beta').stderr, /refusing to recheck beta: it is stale-body/);
  });
});

test('recheck stale-dep: the default takes units in build order, so a dependency rechecked first counts as fresh', () => {
  withLocked((f) => {
    changeAlphaContract(f);
    assert.equal(f.run('lock', 'alpha').code, 0);
    loosen(f);
    let s = statuses(f);
    assert.deepEqual(s.map((n) => n.status), ['recheck', 'stale-dep']);
    let r = f.run('recheck');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.equal(r.stdout, [
      'rechecked gen/alpha/ (text changed; 3 tests passed): constraint hashes in lock.json updated',
      'rechecked gen/beta/ (alpha contract changed, text changed; 1 tests passed): dependency and constraint hashes in lock.json updated',
      '',
    ].join('\n'));
    s = statuses(f);
    assert.deepEqual(s.map((n) => n.status), ['fresh', 'fresh']);
    // named units are taken in build order too
    f.edit('spec/nodes/alpha.md', '`add` never throws, ever.', '`add` never throws.');
    assert.equal(f.run('lock', 'alpha').code, 0);
    loosen(f);
    r = f.run('recheck', 'beta', 'alpha', '--json');
    assert.equal(r.code, 0, r.stdout);
    assert.deepEqual(JSON.parse(r.stdout).units.map((u: { id: string; ok: boolean; depChanges: string[] }) => [u.id, u.ok, u.depChanges]), [['alpha', true, []], ['beta', true, ['alpha']]]);
  });
});
