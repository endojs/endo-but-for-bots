import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import test from 'node:test';
import { loadSpec } from '../specgraph.ts';
import { decisionMd, type Fixture, holeMd, upstreamMd } from './fixture.ts';
import { makeTextFixture as makeFixture } from './text-fixture.ts';

const sha = (s: string): string => createHash('sha256').update(s).digest('hex');

/** A clean set of records: every requirement covered, no warnings from records. */
const RECORDS: Record<string, string> = {
  'spec/decisions/add-sum.md': decisionMd('add-sum', { affects: ['alpha'], sources: ['upstream:dbl-text'] }),
  'spec/upstream/dbl-text.md': upstreamMd('dbl-text', { affects: ['BETA-DBL-1'] }),
  'spec/holes/alpha-0001.md': holeMd('alpha-0001', { evidence: ['spec/holes/evidence/alpha/x.test.ts'] }),
  'spec/holes/evidence/alpha/x.test.ts': '// evidence\n',
};

function withFixture(files: Record<string, string>, fn: (f: Fixture) => void): void {
  const f = makeFixture({ ...RECORDS, ...files });
  try {
    fn(f);
  } finally {
    f.cleanup();
  }
}

const UPSTREAM_DOC = 'line one\nline two\nline three\nline four\n';

test('authored: a clean set of records validates, with no record warnings', () => {
  withFixture({}, (f) => {
    const r = f.run('status', '--json');
    assert.equal(r.code, 0, r.stdout);
    const s = JSON.parse(r.stdout);
    assert.deepEqual(s.errors, []);
    assert.deepEqual(s.warnings, []);
    assert.equal(s.decisions[0].id, 'add-sum');
    assert.equal(s.decisions[0].title, 'Decision add-sum');
    assert.deepEqual(s.upstream[0].affects, ['BETA-DBL-1']);
    assert.deepEqual(s.upstream[0].lines, { from: 2, to: 3 });
    assert.equal(s.holes[0].class, 'clarification');
    assert.equal(s.holes[0].blocks, false);
    assert.deepEqual(s.uncovered, { alpha: [], beta: [] });
    // the evidence directory is not parsed as holes
    f.write('spec/holes/evidence/alpha/notes.md', 'not a hole\n');
    assert.equal(f.run('status').code, 0);
  });
});

test('authored: records are not hashed into any lock or node hash', () => {
  withFixture({}, (f) => {
    const before = loadSpec(f.root);
    assert.equal(f.run('lock', 'alpha').code, 0);
    f.edit('spec/decisions/add-sum.md', 'We chose this.', 'We chose this, again.');
    f.write('spec/holes/alpha-0002.md', holeMd('alpha-0002'));
    const after = loadSpec(f.root);
    assert.equal(after.nodes.get('alpha')?.hash, before.nodes.get('alpha')?.hash);
    assert.equal(after.nodes.get('alpha')?.contractHash, before.nodes.get('alpha')?.contractHash);
    const s = JSON.parse(f.run('status', '--json').stdout);
    assert.equal(s.nodes[0].status, 'fresh');
  });
});

test('authored: validation errors exit non-zero', async (t) => {
  const cases: [string, Record<string, string>, RegExp][] = [
    ['duplicate id: decision vs node', { 'spec/decisions/alpha.md': decisionMd('alpha') }, /duplicate id 'alpha'/],
    ['duplicate id: hole vs decision', { 'spec/holes/add-sum.md': holeMd('add-sum') }, /duplicate id 'add-sum'/],
    ['duplicate id: upstream vs constraint', { 'spec/upstream/text.md': upstreamMd('text') }, /duplicate id 'text'/],
    ['unknown affects', { 'spec/decisions/d.md': decisionMd('d', { affects: ['ALPHA-NOPE-9'] }) }, /'affects' names 'ALPHA-NOPE-9', which is neither a requirement ID nor a node id/],
    ['unknown upstream affects', { 'spec/upstream/u.md': upstreamMd('u', { affects: ['gamma'] }) }, /'affects' names 'gamma'/],
    ['unknown about', { 'spec/holes/h.md': holeMd('h', { about: ['BETA-X-1'] }) }, /'about' names 'BETA-X-1'/],
    ['decision status', { 'spec/decisions/d.md': decisionMd('d', { status: 'maybe' }) }, /'status' is 'maybe'; must be one of decided \| convention \| needs-owner \| open/],
    ['hole class', { 'spec/holes/h.md': holeMd('h', { cls: 'bug' }) }, /'class' is 'bug'/],
    ['hole found-by', { 'spec/holes/h.md': holeMd('h', { foundBy: 'someone' }) }, /'found-by' is 'someone'/],
    ['hole status', { 'spec/holes/h.md': holeMd('h', { status: 'closed' }) }, /'status' is 'closed'; must be one of open \| resolved/],
    ['hole blocks', { 'spec/holes/h.md': holeMd('h', { blocks: 'yes' }) }, /'blocks' is 'yes'; must be one of true \| false/],
    ['decision without affects', { 'spec/decisions/d.md': decisionMd('d').replace(/^affects:.*\n/m, '') }, /spec\/decisions\/d\.md:1: frontmatter has no 'affects'/],
    ['decision with empty affects', { 'spec/decisions/d.md': decisionMd('d', { affects: [] }) }, /'affects' is empty/],
    ['decision without Alternatives', { 'spec/decisions/d.md': decisionMd('d', { body: '## Decision\nX.\n' }) }, /missing required section '## Alternatives'/],
    ['decision without a title', { 'spec/decisions/d.md': decisionMd('d').replace(/^# .*\n/m, '') }, /no '# Title' heading/],
    ['decision of the wrong kind', { 'spec/decisions/d.md': decisionMd('d').replace('kind: decision', 'kind: hole') }, /kind must be 'decision'/],
    ['upstream without sha256', { 'spec/upstream/u.md': upstreamMd('u').replace(/^sha256:.*\n/m, '') }, /frontmatter has no 'sha256'/],
    ['upstream bad sha256', { 'spec/upstream/u.md': upstreamMd('u', { sha256: 'abc' }) }, /'sha256' must be 64 lowercase hex digits/],
    ['upstream bad lines', { 'spec/upstream/u.md': upstreamMd('u', { lines: '9-3' }) }, /'lines' must be <a>-<b>/],
    ['upstream bad source', { 'spec/upstream/u.md': upstreamMd('u', { source: 'just-a-path.md' }) }, /'source' must be <repo>:<path>/],
    ['upstream without section', { 'spec/upstream/u.md': upstreamMd('u').replace(/^section:.*\n/m, '') }, /frontmatter has no 'section'/],
    ['hole without about', { 'spec/holes/h.md': holeMd('h').replace(/^about:.*\n/m, '') }, /frontmatter has no 'about'/],
    ['resolved hole without Resolution', { 'spec/holes/h.md': holeMd('h', { status: 'resolved', resolution: false }) }, /missing required section '## Resolution' \(the hole is resolved\)/],
    ['missing evidence', { 'spec/holes/h.md': holeMd('h', { evidence: ['spec/holes/evidence/nope.test.ts'] }) }, /evidence 'spec\/holes\/evidence\/nope\.test\.ts' does not exist/],
  ];
  for (const [name, files, want] of cases) {
    await t.test(name, () => {
      withFixture(files, (f) => {
        const r = f.run('status');
        assert.equal(r.code, 1, r.stdout);
        assert.match(r.stdout, want);
        assert.match(r.stdout, /graph invalid/);
      });
    });
  }
});

test('authored: a resolved hole with a Resolution section is valid', () => {
  withFixture({ 'spec/holes/h.md': holeMd('h', { status: 'resolved' }) }, (f) => {
    assert.equal(f.run('status').code, 0);
  });
});

test('authored: warnings for default/open decisions, unknown upstream source', () => {
  withFixture(
    {
      'spec/decisions/d1.md': decisionMd('d1', { status: 'needs-owner' }),
      'spec/decisions/d2.md': decisionMd('d2', { status: 'open', sources: ['upstream:nope'] }),
      'spec/holes/h.md': holeMd('h', { cls: 'contradiction', blocks: 'false', blocksReason: 'only our own code can reach it' }),
    },
    (f) => {
      const r = f.run('status');
      assert.equal(r.code, 0, r.stdout);
      assert.match(r.stdout, /warning: spec\/decisions\/d1\.md:1: decision d1 is 'needs-owner': awaiting the owner/);
      assert.match(r.stdout, /warning: spec\/decisions\/d2\.md:1: decision d2 is 'open': awaiting the owner/);
      assert.match(r.stdout, /warning: .*d2\.md:1: source 'upstream:nope' names no spec\/upstream\/ record/);
      assert.doesNotMatch(r.stdout, /hole h /);
    },
  );
});

test('authored: uncovered requirements are one warning per node; --verbose lists the IDs', () => {
  withFixture({ 'spec/decisions/add-sum.md': decisionMd('add-sum', { affects: ['ALPHA-ADD-1'] }) }, (f) => {
    const r = f.run('status');
    assert.equal(r.code, 0);
    const lines = r.stdout.split('\n').filter((l) => /have no decision or upstream record/.test(l));
    assert.deepEqual(lines, ['warning: spec/nodes/alpha.md: 1 of 2 requirements have no decision or upstream record affecting them (--verbose lists them)']);
    assert.doesNotMatch(r.stdout, /^ {2}ALPHA-ADD-2$/m);
    const v = f.run('status', '--verbose');
    assert.match(v.stdout, /alpha\.md: 1 of 2 requirements.*\n {2}ALPHA-ADD-2\n/);
    const s = JSON.parse(f.run('status', '--json').stdout);
    assert.deepEqual(s.uncovered, { alpha: ['ALPHA-ADD-2'], beta: [] });
    assert.equal(f.run('status', '--owner').code, 2);
  });
});

test('authored: status prints one compact block of record counts', () => {
  withFixture(
    {
      'spec/decisions/d1.md': decisionMd('d1', { status: 'needs-owner' }),
      'spec/decisions/d2.md': decisionMd('d2', { status: 'open' }),
      'spec/holes/h2.md': holeMd('h2', { cls: 'code-fault', blocks: 'true' }),
      'spec/holes/h3.md': holeMd('h3', { status: 'resolved' }),
    },
    (f) => {
      const r = f.run('status');
      assert.match(r.stdout, /summary: .*\ndecisions: 3 \(1 decided, 1 needs-owner, 1 open\)\nupstream records: 1 \(0 changed, 1 not checked\)\nholes: 2 open \(1 clarification, 1 code-fault\), 1 blocking; 1 resolved\nreviews: 7 links, 0 suspect, 7 never reviewed\nnote: upstream hashes not checked for up: no clone in \.upstream\//);
      assert.match(r.stdout, /alpha .*\n.*note: cannot be locked while blocking hole\(s\) are open: h2/);
      const s = JSON.parse(f.run('status', '--json').stdout);
      assert.equal(s.decisions.length, 3);
      assert.equal(s.holes.length, 3);
      assert.deepEqual(s.notes.length, 1);
    },
  );
});

test('upstream: hash match, mismatch (upstream-changed), absent clone, upstream-hash command', () => {
  withFixture({}, (f) => {
    // absent clone: skipped, one note, no warning
    let s = JSON.parse(f.run('status', '--json').stdout);
    assert.equal(s.upstream[0].check, 'unchecked');
    assert.deepEqual(s.warnings, []);
    assert.match(s.notes[0], /not checked for up/);
    const noClone = f.run('upstream-hash', 'up:docs/Spec.md', '2-3');
    assert.equal(noClone.code, 1);
    assert.match(noClone.stderr, /no clone of up/);

    f.write('.upstream/up/docs/Spec.md', UPSTREAM_DOC);
    const h = f.run('upstream-hash', 'up:docs/Spec.md', '2-3');
    assert.equal(h.code, 0, h.stderr);
    assert.equal(h.stdout, `${sha('line two\nline three')}\n`);
    const hj = JSON.parse(f.run('upstream-hash', 'up:docs/Spec.md', '2-3', '--json').stdout);
    assert.equal(hj.sha256, sha('line two\nline three'));
    assert.equal(hj.first, 'line two');
    assert.match(f.run('upstream-hash', 'up:docs/Spec.md', '3-9').stderr, /has only 4 lines/);
    assert.match(f.run('upstream-hash', 'up:docs/Nope.md', '1-1').stderr, /does not exist/);
    assert.equal(f.run('upstream-hash', 'up:docs/Spec.md').code, 2);
    // CRLF upstream files hash the same as LF
    f.write('.upstream/up/docs/Crlf.md', UPSTREAM_DOC.replace(/\n/g, '\r\n'));
    assert.equal(f.run('upstream-hash', 'up:docs/Crlf.md', '2-3').stdout, h.stdout);

    // the record still has a placeholder hash: mismatch
    let r = f.run('status');
    assert.equal(r.code, 0, 'upstream-changed is a warning, not an error');
    assert.match(r.stdout, /warning: spec\/upstream\/dbl-text\.md:1: upstream-changed: dbl-text: lines 2-3 of up:docs\/Spec\.md no longer hash to the recorded sha256; affects BETA-DBL-1/);
    assert.match(r.stdout, /upstream records: 1 \(1 changed\)/);

    // filled in from upstream-hash: match
    f.edit('spec/upstream/dbl-text.md', '0'.repeat(64), h.stdout.trim());
    s = JSON.parse(f.run('status', '--json').stdout);
    assert.equal(s.upstream[0].check, 'ok');
    assert.deepEqual(s.warnings, []);
    assert.deepEqual(s.notes, []);

    // upstream moves
    f.write('.upstream/up/docs/Spec.md', UPSTREAM_DOC.replace('line two', 'line 2'));
    s = JSON.parse(f.run('status', '--json').stdout);
    assert.equal(s.upstream[0].check, 'upstream-changed');
    assert.equal(s.upstream[0].actual, sha('line 2\nline three'));
    // the cited range is gone
    f.write('.upstream/up/docs/Spec.md', 'one\n');
    s = JSON.parse(f.run('status', '--json').stdout);
    assert.equal(s.upstream[0].check, 'upstream-changed');
    assert.match(s.upstream[0].detail, /has only 1 lines/);
    r = f.run('status');
    assert.match(r.stdout, /upstream-changed: dbl-text: .*affects BETA-DBL-1/);
  });
});

test('lock: refuses while a blocking hole about the node is open', () => {
  withFixture(
    {
      'spec/holes/alpha-0002.md': holeMd('alpha-0002', { cls: 'contradiction', blocks: 'true', about: ['ALPHA-ADD-2'] }),
      'spec/holes/alpha-0003.md': holeMd('alpha-0003', { cls: 'code-fault', blocks: 'true', about: ['alpha'] }),
    },
    (f) => {
      const r = f.run('lock', 'alpha');
      assert.equal(r.code, 1);
      assert.match(r.stderr, /refusing to lock alpha: blocking hole\(s\) open: alpha-0002, alpha-0003/);
      assert.equal(f.exists('gen/alpha/lock.json'), false);
      // other nodes are not blocked; non-blocking holes never block
      assert.equal(f.run('lock', 'beta').code, 0);
      f.write('spec/holes/alpha-0002.md', holeMd('alpha-0002', { cls: 'contradiction', blocks: 'true', status: 'resolved' }));
      assert.match(f.run('lock', 'alpha').stderr, /blocking hole\(s\) open: alpha-0003$/m);
      f.write('spec/holes/alpha-0003.md', holeMd('alpha-0003', { cls: 'code-fault', blocks: 'false', blocksReason: 'fixed in the next generation', about: ['alpha'] }));
      const ok = f.run('lock', 'alpha');
      assert.equal(ok.code, 0, ok.stderr);
    },
  );
});

test('impact: decision, upstream, hole, requirement and node ids; dependents; totals', () => {
  withFixture(
    {
      'spec/decisions/add-sum.md': decisionMd('add-sum', { affects: ['ALPHA-ADD-1'] }),
      'gen/alpha/add.txt': `req: ALPHA-ADD-1\nreq: ALPHA-ADD-2\nadd returns a + b\n`,
    },
    (f) => {
      // decision -> ALPHA-ADD-1 in alpha; beta depends on alpha
      let r = f.run('impact', 'add-sum');
      assert.equal(r.code, 0, r.stderr);
      assert.match(r.stdout, /^add-sum \(decision\): 1 requirement\(s\)$/m);
      assert.match(r.stdout, /unit alpha — 1 of 2 requirements \(50%\)\n {2}requirements:\n {4}ALPHA-ADD-1 {2}`add\(a, b\)` returns the sum of a and b\./);
      assert.match(r.stdout, /checks to regenerate \(1\):\n {4}gen\/alpha\/check\/add\.checks:1 {2}ALPHA-ADD-1: contains a \+ b/);
      assert.match(r.stdout, /code that would be re-checked, regenerated if a check fails \(1\):\n {4}gen\/alpha\/add\.txt:1\n/);
      assert.match(r.stdout, /dependents — only affected if the Contract section changes:\n {2}beta {2}\(depends on alpha\)/);
      assert.match(r.stdout, /totals: 1 unit\(s\), 1 requirement\(s\), 1 test\(s\), 1 code location\(s\); 1 dependent unit\(s\)/);
      assert.match(r.stdout, /touched: alpha 1\/2 \(50%\)/);

      // upstream -> BETA-DBL-1; nothing depends on beta
      let j = JSON.parse(f.run('impact', 'dbl-text', '--json').stdout);
      assert.deepEqual(j.inputs, [{ arg: 'dbl-text', kind: 'upstream', requirements: ['BETA-DBL-1'] }]);
      assert.deepEqual(j.units.map((u: { id: string; fraction: number }) => [u.id, u.fraction]), [['beta', 1]]);
      assert.deepEqual(j.units[0].tests.map((h: { file: string; line: number }) => `${h.file}:${h.line}`), ['gen/beta/check/double.checks:1']);
      assert.deepEqual(j.dependents, []);

      // hole -> about
      j = JSON.parse(f.run('impact', 'alpha-0001', '--json').stdout);
      assert.deepEqual(j.inputs[0], { arg: 'alpha-0001', kind: 'hole', requirements: ['ALPHA-ADD-2'] });

      // node id = all its requirements; plus a requirement of another unit; dependents exclude touched units
      j = JSON.parse(f.run('impact', 'alpha', 'BETA-DBL-1', '--json').stdout);
      assert.deepEqual(j.inputs.map((i: { kind: string }) => i.kind), ['node', 'requirement']);
      assert.deepEqual(j.units.map((u: { id: string }) => u.id), ['alpha', 'beta']);
      assert.equal(j.units[0].fraction, 1);
      assert.deepEqual(j.dependents, []);
      assert.deepEqual(j.totals, { units: 2, requirements: 3, tests: 3, code: 3, dependents: 0 });

      // constraint requirement: grouped under the constraint, citations from every unit
      j = JSON.parse(f.run('impact', 'TXT-1', '--json').stdout);
      assert.equal(j.units[0].kind, 'constraint');
      assert.equal(j.units[0].id, 'text');
      assert.equal(j.units[0].tests.length, 2);

      // unknown ids
      r = f.run('impact', 'nope', 'add-sum');
      assert.equal(r.code, 1);
      assert.match(r.stderr, /'nope' is not a decision, upstream record, hole, requirement ID or node id/);
      assert.equal(f.run('impact').code, 2);
    },
  );
});

test('holes: open by class in table order; --all; --owner with requirement counts and awaiting decisions', () => {
  withFixture(
    {
      'spec/holes/z-contra.md': holeMd('z-contra', { cls: 'contradiction', blocks: 'true', about: ['BETA-DBL-1'], title: 'They disagree' }),
      'spec/holes/a-gap.md': holeMd('a-gap', { cls: 'check-gap', about: ['ALPHA-ADD-1'] }),
      'spec/holes/own-1.md': holeMd('own-1', { cls: 'decision', about: ['alpha'], title: 'Pick one' }),
      'spec/holes/own-2.md': holeMd('own-2', { cls: 'upstream-gap', about: ['BETA-DBL-1'], status: 'resolved' }),
      'spec/decisions/d1.md': decisionMd('d1', { status: 'needs-owner', title: 'Chosen by the PM' }),
      'spec/decisions/d2.md': decisionMd('d2', { status: 'open', affects: ['alpha', 'BETA-DBL-1'] }),
    },
    (f) => {
      let r = f.run('holes');
      assert.equal(r.code, 0, r.stderr);
      const heads = r.stdout.split('\n').filter((l) => /^[a-z-]+ \(\d+\)$/.test(l));
      assert.deepEqual(heads, ['contradiction (1)', 'clarification (1)', 'decision (1)', 'check-gap (1)']);
      assert.match(r.stdout, /^holes: 4 open, 1 blocking$/m);
      assert.match(r.stdout, /^ {2}z-contra +BETA-DBL-1 +BLOCKS +They disagree$/m);
      assert.match(r.stdout, /^ {2}alpha-0001 +ALPHA-ADD-2 +- +Hole alpha-0001$/m);
      assert.doesNotMatch(r.stdout, /own-2/);

      r = f.run('holes', '--all');
      assert.match(r.stdout, /^holes: 4 open, 1 resolved, 1 blocking$/m);
      assert.match(r.stdout, /upstream-gap \(1\)\n {2}own-2 +BETA-DBL-1 +resolved/);

      r = f.run('holes', '--owner');
      assert.match(r.stdout, /^holes that need the owner: 1 open, 0 blocking$/m);
      assert.match(r.stdout, /decision \(1\)\n {2}own-1 +alpha +- +2 req +Pick one/);
      assert.doesNotMatch(r.stdout, /z-contra|a-gap|alpha-0001/);
      assert.match(r.stdout, /Decisions awaiting the owner \(2\)\n {2}d1 +needs-owner +1 req +Chosen by the PM\n {2}d2 +open +3 req +Decision d2/);

      const j = JSON.parse(f.run('holes', '--owner', '--all', '--json').stdout);
      assert.deepEqual(j.holes.map((h: { id: string; requirements: number }) => [h.id, h.requirements]), [['own-1', 2], ['own-2', 1]]);
      assert.deepEqual(j.decisionsAwaitingOwner.map((d: { id: string }) => d.id), ['d1', 'd2']);
      const plain = JSON.parse(f.run('holes', '--json').stdout);
      assert.equal(plain.holes.length, 4);
      assert.equal('decisionsAwaitingOwner' in plain, false);
      assert.equal(f.run('holes', 'x').code, 2);
    },
  );
});

test('check: HAND-EDIT fails a locked unit whose files changed, were added or removed', () => {
  withFixture({}, (f) => {
    assert.equal(f.run('lock', 'alpha').code, 0);
    let r = f.run('check', 'alpha');
    assert.equal(r.code, 0, r.stdout);
    assert.doesNotMatch(r.stdout, /HAND-EDIT/);

    f.edit('gen/alpha/add.txt', 'add returns a + b', 'add returns a + b, always');
    f.write('gen/alpha/extra.txt', 'x is 1\n');
    f.rm('gen/alpha/types.txt');
    f.edit('gen/alpha/main.txt', 'from add.txt and types.txt', 'from add.txt; Pair is two numbers');
    r = f.run('check', 'alpha');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /check gen\/alpha\/ {2}FAILED\n {2}FAIL {3}HAND-EDIT -/);
    assert.match(r.stdout, /gen\/alpha\/add\.txt {2}modified/);
    assert.match(r.stdout, /gen\/alpha\/extra\.txt {2}added/);
    assert.match(r.stdout, /gen\/alpha\/types\.txt {2}removed/);
    assert.match(r.stdout, /gen\/alpha\/main\.txt {2}modified/);
    const j = JSON.parse(f.run('check', 'alpha', '--json').stdout);
    assert.equal(j.units[0].results[0].id, 'HAND-EDIT');

    // the override, used while regenerating before a new lock
    r = f.run('check', 'alpha', '--allow-unlocked-changes');
    assert.equal(r.code, 0, r.stdout);
    assert.doesNotMatch(r.stdout, /HAND-EDIT/);

    // units without a lock are unaffected; a full lock under the unchanged node refuses it
    // unless the files were regenerated, and records why
    assert.equal(f.run('check', 'beta').code, 0);
    assert.match(f.run('lock', 'alpha').stderr, /the node is unchanged since the lock and files differ from it/);
    const l = f.run('lock', '--regenerated', 'regenerated for the test', 'alpha');
    assert.equal(l.code, 0, l.stdout + l.stderr);
    assert.equal(f.run('check', 'alpha').code, 0);

    // an unreadable lock is a hand edit too
    f.write('gen/alpha/lock.json', '{');
    assert.match(f.run('check', 'alpha').stdout, /HAND-EDIT .*lock\.json is unreadable/);
    assert.equal(f.run('check', '--verbose').code, 2);
  });
});
