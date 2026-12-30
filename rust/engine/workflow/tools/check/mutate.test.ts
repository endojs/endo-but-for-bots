// The core of mutation testing and of the red-first classification, on the text target: extras,
// sampling, diffs, changed lines, a run with its record and the classification of survivors.
import assert from 'node:assert/strict';
import test from 'node:test';
import { applyMutant, changedMutants, mutantSpan, parseDiffLines, parseExtras, resolveExtra, sampleMutants, unifiedDiff, type Mutant } from '../mutate.ts';
import { makeTarget } from '../targets.ts';
import type { Target, TargetFactory } from '../target-api.ts';
import { type Fixture, runIn } from './fixture.ts';
import { TEXT_ALPHA5_FILES, TEXT_TARGET, makeTextFixture } from './text-fixture.ts';

const textTarget = async (): Promise<Target> => {
  const mod = (await import(TEXT_TARGET)) as { default: TargetFactory };
  const t = makeTarget(mod.default, 'text');
  assert.ok(!('errors' in t));
  return t;
};

test('mutate --extra (core): entries are validated; a find that does not occur exactly once is invalid, not run', () => {
  assert.deepEqual(parseExtras('{}'), { error: 'must be an array of { "id", "file", "find", "replace", "note" }' });
  assert.deepEqual(parseExtras('[{"id":"S1","file":"a.txt","find":"x","replace":"y"},{"id":"S1","file":"a.txt","find":"x","replace":"y"}]'), { error: "entry 2: id 'S1' appears twice" });
  const src = new Map([['a.txt', 'add returns\n  a + b\n'], ['b.txt', 'x x\n']]);
  const ok = resolveExtra(src, 'alpha', { id: 'S1', file: 'a.txt', find: 'a + b', replace: 'a - b', note: 'sign slip' }, 'an implementation .txt file');
  assert.deepEqual({ ...ok, start: 0, end: 0 }, { id: 'S1', file: 'a.txt', line: 2, op: 'extra', start: 0, end: 0, original: 'a + b', replacement: 'a - b', note: 'sign slip', problem: '' });
  assert.equal(applyMutant(src.get('a.txt') ?? '', ok), 'add returns\n  a - b\n');
  assert.equal(resolveExtra(src, 'alpha', { id: 'S2', file: 'b.txt', find: 'x', replace: 'y', note: '' }).problem, "'find' occurs 2 times in b.txt (it must occur exactly once)");
  assert.equal(resolveExtra(src, 'alpha', { id: 'S4', file: 'check/t.checks', find: 'x', replace: 'y', note: '' }, 'an implementation .txt file').problem, "'check/t.checks' is not an implementation .txt file of gen/alpha/");
  assert.equal(resolveExtra(src, 'alpha', { id: 'S5', file: 'c.txt', find: 'x', replace: 'y', note: '' }).problem, "'c.txt' is not an implementation file of gen/alpha/", 'a target that does not name its files');
});

test('mutate --sample (core): seeded, deterministic, stratified over file × operator, and a prefix of larger samples', async () => {
  const t = await textTarget();
  const files = new Map<string, string>();
  for (const f of ['a.txt', 'b.txt', 'c.txt']) files.set(f, Array.from({ length: 20 }, (_, i) => `line ${i} of ${f}\n`).join(''));
  const all = t.mutation?.mutants(files) ?? [];
  assert.equal(all.length, 60);
  const s = sampleMutants(all, 3, 1);
  assert.deepEqual(s.map((m) => m.id), sampleMutants(all, 3, 1).map((m) => m.id), 'the same seed gives the same sample');
  assert.equal(new Set(s.map((m) => m.file)).size, 3, 'n = number of strata: one from each');
  const big = sampleMutants(all, 12, 1).map((m) => m.id);
  for (const m of s) assert.ok(big.includes(m.id), 'a smaller sample is part of a larger one');
  assert.equal(sampleMutants(all, 10_000, 1).length, all.length);
});

test('mutate --show and --changed (core): a unified diff; diff hunks give the changed lines; a mutant is on them when its span meets them', () => {
  assert.equal(unifiedDiff('gen/alpha/a.txt', 'l1\nl2\nl3\nl4\nx\nl6\nl7\nl8\nl9\n', 'l1\nl2\nl3\nl4\ny\nl6\nl7\nl8\nl9\n'), ['--- a/gen/alpha/a.txt', '+++ b/gen/alpha/a.txt', '@@ -2,7 +2,7 @@', ' l2', ' l3', ' l4', '-x', '+y', ' l6', ' l7', ' l8'].join('\n'));
  assert.deepEqual(parseDiffLines(['@@ -3 +3 @@', '-a', '+b', '@@ -7,0 +8,3 @@', '+a', '+b', '+c', '@@ -12,2 +14,0 @@', '-gone', '-gone too'].join('\n')), [[3, 3], [8, 10]]);
  const m = (line: number, original: string): Mutant => ({ id: `m${line}`, file: 'a.txt', line, op: 'drop', start: 0, end: 0, original, replacement: '', note: '', problem: '' });
  assert.deepEqual(mutantSpan(m(5, 'one line\n')), [5, 5], 'a trailing newline ends its own line');
  assert.deepEqual(changedMutants([m(2, 'two\nlines\n'), m(6, 'six\n')], { 'a.txt': [[3, 6]] }).map((x) => x.id), ['m2', 'm6']);
});

function withAlpha5(fn: (f: Fixture) => Promise<void>, files: Record<string, string> = {}): Promise<void> {
  const f = makeTextFixture({ ...TEXT_ALPHA5_FILES, ...files });
  return fn(f).finally(() => f.cleanup());
}

test('mutate (core): killed and survived outcomes, mutation.json, --list, --show, --classify, and the lock warnings', async () => {
  await withAlpha5(async (f) => {
    const run = (...a: string[]) => runIn(f, ['mutate', 'alpha', ...a], { minTimeoutMs: 4000 });
    let r = await run('--jobs', '1');
    assert.equal(r.code, 1, r.stdout + r.stderr);
    assert.match(r.stdout, /^mutate alpha: ran 6 mutants with 1 job/);
    assert.match(r.stdout, /generated: 6 \(drop 6\)\n {2}run: 6 \(invalid 0, killed 3, timeout 0, survived 3\); not run: 0\n/);
    const rec = JSON.parse(f.read('gen/alpha/mutation.json'));
    assert.deepEqual(Object.keys(rec), ['implHash', 'checkHash', 'baselineMs', 'operators', 'generated', 'mutants', 'retained', 'changed']);
    assert.deepEqual(rec.operators, { drop: 6 });
    const surv: { id: string; file: string }[] = rec.mutants.filter((x: { outcome: string }) => x.outcome === 'survived');
    assert.deepEqual(surv.map((x) => x.file), ['add.txt', 'main.txt', 'types.txt']);
    const killed = rec.mutants.find((x: { file: string; outcome: string }) => x.file === 'mul.txt');
    assert.deepEqual([killed.outcome, killed.killedBy], ['killed', ['ALPHA-MUL-1: contains a * b', 'ALPHA-MUL-2: contains a * b']]);
    assert.match((await run('--list')).stdout, /drop-[0-9a-f]{8} {2}mul\.txt:2 {2}drop {2}mul returns a \* b → \(deleted\) {2}\[killed\]/);
    const one = surv[0]?.id ?? '';
    assert.match((await run('--show', one)).stdout, new RegExp(`^mutant ${one}: drop at gen/alpha/`));
    // the lock warns, never refuses, while survivors are unclassified
    let l = f.run('lock', 'alpha');
    assert.equal(l.code, 0, l.stderr);
    assert.match(l.stderr, /warning: gen\/alpha\/mutation\.json has 3 unclassified survivors/);
    // classified, the survivors leave the lock quiet
    r = await run(...surv.flatMap((x) => ['--classify', `${x.id}=unpromised`, '--note', 'no requirement promises this line']));
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /unpromised \(3\):/);
    assert.equal(JSON.parse(f.read('gen/alpha/mutation.json')).mutants.filter((x: { class: string | null }) => x.class === 'unpromised').length, 3);
    assert.equal((await run('--classify', `${one}=wrong`)).code, 2);
    l = f.run('lock', 'alpha');
    assert.doesNotMatch(l.stderr, /mutation\.json/);
    // the record is evidence, not code
    assert.equal(Object.keys(JSON.parse(f.read('gen/alpha/lock.json')).files).includes('mutation.json'), false);
  }, { 'gen/alpha/main.txt': 'add, neg and mul\n', 'gen/alpha/types.txt': 'numbers\n', 'gen/alpha/add.txt': 'req: ALPHA-ADD-1, ALPHA-ADD-2\nadd returns a + b\nadd is total\n' });
});

test('redfirst (core): a check that errors is not a capture; the verdict is errored checks until accepted with a reason', async () => {
  await withAlpha5(async (f) => {
    assert.equal(f.run('lock', 'alpha').code, 0);
    f.edit('spec/nodes/alpha.md', 'returns the product of a and b.', 'returns the product of a and b, truncated.');
    f.edit('gen/alpha/check/more.checks', 'ALPHA-MUL-1: contains a * b', 'ALPHA-MUL-1: truncates a * b');
    let r = f.run('redfirst', 'alpha');
    assert.equal(r.code, 1, r.stdout + r.stderr);
    assert.match(r.stdout, /errored — failed without reaching an assertion:\n {2}ERROR {2}ALPHA-MUL-1: truncates a \* b {2}\(gen\/alpha\/check\/more\.checks\)\n {9}unknown verb 'truncates' \(expected contains, lacks, has or agrees\)\n/);
    assert.match(r.stdout, /verdict: errored checks — 1 test failed without reaching an assertion/);
    assert.deepEqual(JSON.parse(f.read('gen/alpha/redfirst.json')).errored, [{ name: 'ALPHA-MUL-1: truncates a * b', file: 'gen/alpha/check/more.checks', ids: ['ALPHA-MUL-1'], error: "unknown verb 'truncates' (expected contains, lacks, has or agrees)" }]);
    r = f.run('redfirst', 'alpha', '--accept-errored', 'the old code cannot be truncated');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /accepted: the old code cannot be truncated\n/);
    assert.match(r.stdout, /verdict: captured — ALPHA-MUL-1 is captured by failing tests/);
  });
});
