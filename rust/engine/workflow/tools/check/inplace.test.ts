// In-place units on the example text target: a node's `code:` and `checks:` name existing files
// where they are (src/, tests/, docs/), not a gen/<id>/. The whole life of one: the graph errors
// of the keys, citations, the constraints that apply (traceability; any other only when its scope
// names the unit), the lock in spec/locks/<id>.json, a code edit (`changed`, which check reports
// without failing), a node edit (`stale-body`), plan for the review, the lock that clears both,
// recheck, the refusals of the commands about generated code, a unit without checks, a generated
// unit that depends on an in-place one, and the turn of an in-place unit into a generated one.
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { after, describe, test } from 'node:test';
import { loadSpec, readLock } from '../specgraph.ts';
import { decisionMd, gitCommitAll, runIn } from './fixture.ts';
import { TEXT_TARGET, makeTextFixture, textConfig } from './text-fixture.ts';

const SECTIONS = `## Vectors
- a visitor arrives: \`hello, visitor\`

## Decisions
None.

## Open questions
None.
`;

const node = (id: string, keys: string, depends: string, reqs: string): string => `---
id: ${id}
kind: behaviour
depends: [${depends}]
upstream: []
${keys}---
# ${id}

A unit of the front desk.

## Contract
One line of text.

## Requirements
${reqs}
${SECTIONS}`;

const LEGACY_REQS = '- **LEGACY-HELLO-1** The greeting says `hello, visitor`.\n- **LEGACY-CALM-1** The greeting has no `!`.\n';
const LEGACY_MD = node('legacy', 'code: [src/legacy/]\nchecks: [tests/legacy.checks]\n', '', LEGACY_REQS);

const FILES: Record<string, string> = {
  'spec/nodes/legacy.md': LEGACY_MD,
  // In place, no checks: nothing runs, TRACE-1 does not apply.
  'spec/nodes/notes.md': node('notes', 'code:\n  - docs/notes.txt\n', '', '- **NOTES-KEEP-1** The notes keep the opening hours.\n'),
  // Generated, depending on the in-place unit: its check reads legacy's text.
  'spec/nodes/front.md': node('front', '', 'legacy', '- **FRONT-USE-1** The front desk says what legacy says.\n'),
  'src/legacy/main.txt': 'req: LEGACY-HELLO-1\nhello, visitor\n',
  // A none-citation counts in any code file of an in-place unit.
  'src/legacy/calm.txt': 'req-none: LEGACY-CALM-1 — no line above has one\n',
  // Longer than TXT-1 allows: the text constraint (scope: all) does not apply to existing code.
  'src/legacy/banner.txt': `${'='.repeat(90)}\n`,
  // Skipped: dot-directories and node_modules under a code directory.
  'src/legacy/.cache/stale.txt': 'req: NOPE-GONE-1\n',
  'src/legacy/node_modules/dep.txt': 'req: NOPE-GONE-2\n',
  'tests/legacy.checks': 'LEGACY-HELLO-1: has hello, visitor\nLEGACY-CALM-1: lacks !\n',
  'docs/notes.txt': 'req: NOTES-KEEP-1\nopen nine to five\n',
  'gen/front/main.txt': 'req: FRONT-USE-1\nhello, visitor\n',
  'gen/front/check/front.checks': 'FRONT-USE-1: agrees hello, visitor\n',
};

interface Status {
  nodes: { id: string; status: string; reasons: string[]; notes: string[]; placement: string; code?: string[]; checks?: string[] }[];
  errors: { file: string; message: string }[];
  warnings: { file: string; message: string }[];
}

describe('in-place units (text target)', () => {
  const f = makeTextFixture(FILES, { bare: true });
  after(() => f.cleanup());
  const status = (): Status => JSON.parse(f.run('--json', 'status').stdout) as Status;
  const of = (id: string): Status['nodes'][number] | undefined => status().nodes.find((n) => n.id === id);
  const errors = (): string[] => loadSpec(f.root).errors.map((e) => `${e.file}: ${e.message}`);

  test('graph: the paths must lie inside the git repository of the spec root', () => {
    assert.ok(errors().includes("spec/nodes/legacy.md: 'code' needs the spec root inside a git repository: the paths of an in-place unit must lie inside the repository that contains the spec root"), errors().join('\n'));
    gitCommitAll(f, 'existing code');
    assert.deepEqual(errors(), []);
  });

  test('status: in-place units are missing until reviewed and locked, with their paths; --json gives placement, code and checks', () => {
    const s = status();
    const l = s.nodes.find((n) => n.id === 'legacy');
    assert.deepEqual([l?.status, l?.placement, l?.code, l?.checks], ['missing', 'in-place', ['src/legacy/'], ['tests/legacy.checks']]);
    assert.deepEqual(l?.reasons, ['no spec/locks/legacy.json: not reviewed and locked yet']);
    assert.deepEqual([of('front')?.placement, of('front')?.code], ['generated', undefined]);
    const text = f.run('status').stdout;
    assert.match(text, /legacy {2}missing {5}no spec\/locks\/legacy\.json: not reviewed and locked yet\n {22}note: in place: code src\/legacy\/; checks tests\/legacy\.checks/);
    assert.match(text, /note: in place: code docs\/notes\.txt; no checks \(none run for this unit\)/);
    assert.match(text, /summary: 3 missing, 0 stale-body, 0 stale-dep, 0 recheck, 0 drift, 0 changed, 0 fresh/);
    assert.match(text, /to \(re\)generate, in order: front\nto review, then lock \(in-place units; plan <id> lists what changed\): legacy, notes/);
  });

  test('check: traceability applies (a none-citation in any code file), TXT-1 (scope: all) does not; dot-directories and node_modules are skipped; a unit without checks runs none', () => {
    const r = f.run('check');
    assert.equal(r.code, 0, r.stdout);
    assert.match(r.stdout, /check legacy \(in place\) {2}OK\n {2}pass {3}TRACE-1 .*\n {2}pass {3}TRACE-2 .*\n {2}pass {3}TRACE-3 .*\n {2}pass {3}tests {5}text-checks {4}2\/2 passed, 0 failed/);
    assert.match(r.stdout, /check notes \(in place\) {2}OK\n {2}pass {3}TRACE-2 .*\n {2}pass {3}TRACE-3 .*\n {2}none {3}tests {5}text-checks {4}none: an in-place unit without 'checks' has no checks to run/);
    // The generated dependant reads legacy's text where it is.
    assert.match(r.stdout, /check gen\/front\/ {2}OK[\s\S]*pass {3}TXT-1/);
    assert.match(r.stdout, /check: 3 unit\(s\), 0 failed/);
  });

  test('check: an uncited requirement fails TRACE-1 and TRACE-2 in the in-place wording, and lock refuses it', () => {
    f.write('src/legacy/main.txt', 'hello, visitor\n');
    f.write('tests/legacy.checks', 'LEGACY-CALM-1: lacks !\n');
    const r = f.run('lock', 'legacy');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /spec\/nodes\/legacy\.md:\d+ {2}no check line in the in-place unit's checks \(tests\/legacy\.checks\) cites LEGACY-HELLO-1/);
    assert.match(r.stdout, /spec\/nodes\/legacy\.md:\d+ {2}no req: LEGACY-HELLO-1 and no req-none: LEGACY-HELLO-1 in the in-place unit's code \(src\/legacy\/\)/);
    assert.match(r.stderr, /refusing to lock legacy: check failed/);
    f.write('src/legacy/main.txt', FILES['src/legacy/main.txt'] ?? '');
    f.write('tests/legacy.checks', FILES['tests/legacy.checks'] ?? '');
  });

  test('lock: spec/locks/<id>.json, files keyed by spec-root-relative path, every requirement reviewed at the first lock', () => {
    const r = f.run('lock', 'legacy');
    assert.equal(r.code, 0, r.stderr);
    assert.match(r.stdout, /reviewed: first lock: every requirement \(2\): LEGACY-CALM-1, LEGACY-HELLO-1\nlocked legacy in place: spec\/locks\/legacy\.json \(4 files, 2 tests passed\)/);
    const lock = JSON.parse(f.read('spec/locks/legacy.json')) as { inPlace: boolean; files: Record<string, string>; reviewed: unknown };
    assert.equal(lock.inPlace, true);
    assert.deepEqual(Object.keys(lock.files), ['src/legacy/banner.txt', 'src/legacy/calm.txt', 'src/legacy/main.txt', 'tests/legacy.checks']);
    assert.deepEqual(lock.reviewed, { requirements: ['LEGACY-CALM-1', 'LEGACY-HELLO-1'], files: [] });
    const n = f.run('lock', 'notes');
    assert.match(n.stdout, /locked notes in place: spec\/locks\/notes\.json \(1 file, no checks\)/);
    assert.equal(f.run('lock', 'front').code, 0);
    assert.deepEqual(status().nodes.map((x) => [x.id, x.status]), [['front', 'fresh'], ['legacy', 'fresh'], ['notes', 'fresh']]);
    assert.equal(f.exists('gen/legacy'), false);
    // A decision linked to the greeting, reviewed as it stands: the node edit below makes it suspect.
    f.write('spec/decisions/greeting-words.md', decisionMd('greeting-words', { affects: ['LEGACY-HELLO-1'], body: '## Decision\nSay hello.\n\n## Alternatives\n- Say hi: would change LEGACY-HELLO-1.\n' }));
    assert.equal(f.run('review', 'greeting-words', '--by', 'owner', '--reason', 'as written').code, 0);
    gitCommitAll(f, 'locked');
  });

  test('a code edit: changed (the files named); check reports it and passes; recheck refuses; plan asks for a review', () => {
    f.write('src/legacy/calm.txt', `${FILES['src/legacy/calm.txt'] ?? ''}a calm greeting\n`);
    const l = of('legacy');
    assert.deepEqual([l?.status, l?.reasons], ['changed', ['code changed since review: src/legacy/calm.txt (modified)']]);
    assert.match(f.run('status').stdout, /legacy {2}changed {5}code changed since review: src\/legacy\/calm\.txt \(modified\)/);
    const c = f.run('check', 'legacy');
    assert.equal(c.code, 0, c.stdout);
    assert.match(c.stdout, /note: code changed since review \(spec\/locks\/legacy\.json\): src\/legacy\/calm\.txt \(modified\); review it, then lock legacy/);
    assert.doesNotMatch(c.stdout, /HAND-EDIT/);
    const rc = f.run('recheck', 'legacy');
    assert.equal(rc.code, 1);
    assert.match(rc.stderr, /refusing to recheck legacy: its code changed since review: src\/legacy\/calm\.txt \(modified\); review it, then lock legacy; spec\/locks\/legacy\.json unchanged/);
    const p = f.run('plan', 'legacy');
    assert.match(p.stdout, /plan legacy \(in place\): it is changed \(code changed since review: src\/legacy\/calm\.txt \(modified\)\), not stale-body: there is no requirement change to plan; review the changed files against the node \(edit them where they no longer hold\), then lock legacy/);
  });

  test('a node edit: stale-body, needs review or regeneration; plan lists the code and checks citing the change; the dependant is in recheck', () => {
    f.edit('spec/nodes/legacy.md', 'says `hello, visitor`.', 'says `hello, visitor`, once.');
    const l = of('legacy');
    assert.equal(l?.status, 'stale-body');
    assert.deepEqual(l?.notes, ['code changed since review: src/legacy/calm.txt (modified)']);
    assert.match(f.run('status').stdout, /legacy {2}stale-body {2}node changed since lock: requirements changed LEGACY-HELLO-1; needs review or regeneration/);
    // The regeneration tiers' thresholds are about generated code: no 'regenerate it fully' warning for an in-place unit.
    assert.doesNotMatch(f.run('status').stdout + f.run('status').stderr, /legacy: .*requirements changed since the last full lock|regenerate it fully/);
    assert.equal(of('front')?.status, 'recheck');
    const p = f.run('plan', 'legacy');
    assert.equal(p.code, 0);
    assert.equal(p.stdout, [
      'plan legacy (in place): stale-body, needs review or regeneration',
      '  requirements changed: LEGACY-HELLO-1',
      '  requirements added:   -',
      '  requirements removed: -',
      '  sections changed:     -',
      '  checks citing them (1):',
      '    tests/legacy.checks:1  LEGACY-HELLO-1: has hello, visitor',
      '  code citing them (1):',
      '    src/legacy/main.txt:1  req: LEGACY-HELLO-1',
      '  code changed since review: src/legacy/calm.txt (modified)',
      'verdict: review the code citing these requirements, then lock',
      "next: review the code and checks above against the node as it now stands, and edit them where they no longer hold; then: lock legacy. To regenerate the unit instead, remove 'code' and 'checks' from its node and run a full generation into gen/legacy/",
      '',
    ].join('\n'));
    const j = JSON.parse(f.run('--json', 'plan', 'legacy').stdout) as { placement: string; verdict: string; changedFiles: string[] };
    assert.deepEqual([j.placement, j.verdict, j.changedFiles], ['in-place', 'review', ['src/legacy/calm.txt (modified)']]);
  });

  test('the lock after review clears both and records what was reviewed; recheck of the dependant passes', () => {
    const r = f.run('lock', 'legacy');
    assert.equal(r.code, 0, r.stderr);
    assert.match(r.stdout, /reviewed: requirements changed LEGACY-HELLO-1\nreviewed: code changed since the previous lock: src\/legacy\/calm\.txt \(modified\)\nlocked legacy in place/);
    // The lock-time warning about suspect records holds for in-place units too.
    assert.match(r.stderr, /^warning: suspect: decision greeting-words: affects LEGACY-HELLO-1 changed since the record was reviewed; read the record against it, then review it \(run suspect\)$/m);
    assert.match(r.stdout, /dependants to recheck because legacy changed \(1\):\n {2}front {2}recheck: legacy changed without changing its contract/);
    assert.match(r.stdout, /checks of the locked units that depend on legacy \(1\):\n {2}front {2}pass/);
    assert.deepEqual((JSON.parse(f.read('spec/locks/legacy.json')) as { reviewed: unknown }).reviewed, { requirements: ['LEGACY-HELLO-1'], files: ['src/legacy/calm.txt (modified)'] });
    assert.equal(of('legacy')?.status, 'fresh');
    assert.equal(f.run('recheck', 'front').code, 0);
    assert.equal(of('front')?.status, 'fresh');
    gitCommitAll(f, 'reviewed');
  });

  test('the commands about generated code refuse an in-place unit, naming the alternative', async () => {
    const tail = /it is an in-place unit \(code: src\/legacy\/\), and \w+ is about generated code in gen\/legacy\/\. An in-place unit is reviewed and locked \(plan legacy, review, then lock legacy\); to regenerate it, remove 'code' and 'checks' from its node and run a full generation into gen\/legacy\//;
    const out = path.join(f.root, '..', `${path.basename(f.root)}-view`);
    for (const [cmd, args, code] of [['workspace', ['workspace', 'implementer', 'legacy', '--out', out], 1], ['collect', ['collect', 'implementer', 'legacy', '--from', out], 1], ['redfirst', ['redfirst', 'legacy'], 1]] as const) {
      const r = f.run(...args);
      assert.equal(r.code, code, cmd);
      assert.match(r.stderr, new RegExp(`^refusing to run ${cmd} for legacy: ${tail.source}`));
    }
    for (const cmd of ['mutate', 'compare']) {
      const r = await runIn(f, [cmd, 'legacy']);
      assert.equal(r.code, 2, cmd);
      assert.match(r.stderr, new RegExp(`^refusing to run ${cmd} for legacy: ${tail.source}`));
    }
    assert.equal(fs.existsSync(out), false);
    for (const flag of [['--selective'], ['--clarification'], ['--regenerated', 'a reason']]) {
      const r = f.run('lock', ...flag, 'legacy');
      assert.equal(r.code, 1);
      assert.match(r.stderr, new RegExp(`refusing to lock legacy ${flag[0] ?? ''}: legacy is an in-place unit\\. --selective, --clarification and --regenerated are lock forms of generated code in gen/legacy/ \\(a patch, a clarification, a regeneration under the unchanged node\\); an in-place unit is reviewed \\(plan legacy\\), then locked with: lock legacy`));
    }
  });

  test('a constraint applies to an in-place unit when its scope names it: TXT-1 then holds for its code', () => {
    f.edit('spec/constraints/text.md', 'scope: all', 'scope: [front, legacy]');
    assert.equal(of('legacy')?.status, 'recheck');
    const r = f.run('recheck', 'legacy');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /recheck legacy \(in place\) {2}FAILED — review the code below against the node and its dependencies, edit it, then lock legacy \(or regenerate the unit\):\n {2}TXT-1 {5}src\/legacy\/banner\.txt:1 {2}line is 90 characters \(at most 80\)/);
    assert.match(r.stderr, /refusing to recheck legacy: check failed; spec\/locks\/legacy\.json unchanged/);
    f.edit('spec/constraints/text.md', 'scope: [front, legacy]', 'scope: all');
    assert.equal(of('legacy')?.status, 'fresh');
  });

  test('trace and impact include in-place paths', () => {
    const t = f.run('trace', 'LEGACY-HELLO-1');
    assert.match(t.stdout, /implementation \(1\):\n {2}src\/legacy\/main\.txt:1\ntests \(1\):\n {2}tests\/legacy\.checks:1 {2}LEGACY-HELLO-1: has hello, visitor/);
    const p = f.run('trace', 'src/legacy/calm.txt');
    assert.match(p.stdout, /src\/legacy\/calm\.txt: 1 requirement ID\(s\)\n {2}LEGACY-CALM-1 /);
    assert.match(f.run('impact', 'LEGACY-CALM-1').stdout, /src\/legacy\/calm\.txt:1 {2}req-none — no line above has one/);
  });

  test('graph errors of the keys', () => {
    const was = f.read('spec/nodes/notes.md');
    const set = (keys: string): string[] => {
      f.write('spec/nodes/notes.md', was.replace('code:\n  - docs/notes.txt\n', keys));
      return errors().filter((e) => e.startsWith('spec/nodes/notes.md'));
    };
    assert.deepEqual(set('checks: [tests/legacy.checks]\n'), ["spec/nodes/notes.md: 'checks' without 'code': only an in-place unit names its checks (a generated unit's checks are gen/<id>/check/)"]);
    assert.deepEqual(set('code: [docs/gone.txt]\n'), ["spec/nodes/notes.md: 'code' names 'docs/gone.txt', which does not exist"]);
    assert.deepEqual(set('code: docs/notes.txt\n'), ["spec/nodes/notes.md: 'code' must be a list of paths relative to the spec root, e.g. [src/pricing/]"]);
    assert.deepEqual(set('code: [src/legacy/main.txt, docs/notes.txt]\n'), ["spec/nodes/notes.md: 'code' and legacy's 'code' share a file (src/legacy/main.txt): a file belongs to one unit"]);
    assert.deepEqual(set('code: [docs/notes.txt]\nchecks: [docs/]\n'), ["spec/nodes/notes.md: 'code' and 'checks' share a file (docs/notes.txt): a file is code or a check, not both"]);
    assert.deepEqual(set('code: [gen/front/main.txt]\n'), ["spec/nodes/notes.md: 'code' names 'gen/front/main.txt', which is under gen/ (it holds generated units; an in-place unit's files stay where they are, outside gen/)"]);
    assert.deepEqual(set('code: [docs/notes.txt, ..]\n'), ["spec/nodes/notes.md: 'code' names '..', which is outside the git repository that contains the spec root"]);
    f.write('gen/notes/main.txt', 'req: NOTES-KEEP-1\n');
    assert.deepEqual(set('code: [docs/notes.txt]\n'), ["spec/nodes/notes.md: notes is an in-place unit (it has 'code'), but gen/notes/ exists: an in-place unit has no gen/notes/; remove the directory, or the node's 'code' and 'checks'"]);
    f.rm('gen/notes');
    f.write('spec/nodes/notes.md', was);
    assert.deepEqual(errors(), []);
  });

  test('graph error: a target without the in-place capability', () => {
    // The text target without its capability, as a project-local module.
    f.write('plain-target.ts', `import factory from ${JSON.stringify(TEXT_TARGET)};\nexport default (host: never, name: string) => {\n  const t = factory(host, name);\n  return 'errors' in t ? t : { ...t, inPlace: undefined };\n};\n`);
    f.write('spec/config.json', textConfig(['text']).replace('"targets": {', `"targets": {\n    "plain": ${JSON.stringify(path.join(f.root, 'plain-target.ts'))},`));
    f.edit('spec/nodes/notes.md', 'kind: behaviour\n', 'kind: behaviour\ntarget: plain\n');
    assert.deepEqual(errors(), ["spec/nodes/notes.md: 'code' makes notes an in-place unit, which target plain does not support (it has no in-place capability): generate the unit into gen/notes/, or give it a target that reads in-place units"]);
    f.edit('spec/nodes/notes.md', 'kind: behaviour\ntarget: plain\n', 'kind: behaviour\n');
    f.write('spec/config.json', textConfig());
    f.rm('plain-target.ts');
    assert.deepEqual(errors(), []);
  });

  test('turning an in-place unit into a generated one: drop code and checks, generate gen/<id>/, lock; the full lock removes spec/locks/<id>.json', () => {
    f.write('spec/nodes/legacy.md', f.read('spec/nodes/legacy.md').replace('code: [src/legacy/]\nchecks: [tests/legacy.checks]\n', ''));
    assert.deepEqual(status().warnings.filter((w) => w.file.startsWith('spec/locks/')).map((w) => w.message), ["the lock of an in-place unit, but legacy is not one now (its node has no 'code'); the full lock of gen/legacy/ removes it"]);
    assert.deepEqual([of('legacy')?.status, of('legacy')?.reasons], ['missing', ['no gen/legacy/']]);
    f.write('gen/legacy/main.txt', 'req: LEGACY-HELLO-1\nhello, visitor\nreq-none: LEGACY-CALM-1 — no line above has one\n');
    f.write('gen/legacy/check/legacy.checks', 'LEGACY-HELLO-1: has hello, visitor\nLEGACY-CALM-1, TXT-1: lacks !\n');
    assert.deepEqual([of('legacy')?.status, of('legacy')?.reasons], ['missing', ['no lock.json']]);
    const r = f.run('lock', 'legacy');
    assert.equal(r.code, 0, r.stderr);
    assert.match(r.stdout, /locked gen\/legacy\/ \(2 files, 2 tests passed; full lock\)\n {2}removed spec\/locks\/legacy\.json \(the lock of legacy's in-place code, which gen\/legacy\/ replaces\)/);
    assert.equal(f.exists('spec/locks/legacy.json'), false);
    const lock = readLock(f.root, 'legacy');
    assert.ok(lock !== null && lock !== 'invalid' && !lock.inPlace);
    assert.deepEqual([of('legacy')?.status, of('legacy')?.placement], ['fresh', 'generated']);
    assert.deepEqual(status().warnings.filter((w) => w.file.startsWith('spec/locks/')), []);
  });
});
