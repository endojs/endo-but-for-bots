// Review stamps (tools/reviews.ts): links from decisions, upstream records and holes are stamped
// with their targets' hashes; a changed target makes the link suspect until the record is
// reviewed. Records that no longer stand (superseded, withdrawn). Size warnings (tools/limits.ts).
// On the example text target.
import assert from 'node:assert/strict';
import test from 'node:test';
import { decisionMd, type Fixture, holeMd, upstreamMd } from './fixture.ts';
import { makeTextFixture, textConfig } from './text-fixture.ts';

/**
 * Records over the text fixture's alpha (ALPHA-ADD-1, ALPHA-ADD-2) and beta (BETA-DBL-1): two
 * decisions on alpha's requirements (one citing an upstream record), one on the bare node beta,
 * the upstream record on beta's requirement, an open hole about ALPHA-ADD-2 and a resolved one
 * about ALPHA-ADD-1.
 */
const RECORDS: Record<string, string> = {
  'spec/decisions/d-sum.md': decisionMd('d-sum', { affects: ['ALPHA-ADD-1'], sources: ['upstream:u-dbl'] }),
  'spec/decisions/d-comm.md': decisionMd('d-comm', { affects: ['ALPHA-ADD-2'] }),
  'spec/decisions/d-beta.md': decisionMd('d-beta', { affects: ['beta'] }),
  'spec/upstream/u-dbl.md': upstreamMd('u-dbl', { affects: ['BETA-DBL-1'] }),
  'spec/holes/h-open.md': holeMd('h-open', { about: ['ALPHA-ADD-2'] }),
  'spec/holes/h-done.md': holeMd('h-done', { about: ['ALPHA-ADD-1'], status: 'resolved' }),
};

/** Every link of RECORDS, as `<record> <field> <target>`. */
const ALL_LINKS = [
  'd-beta affects beta',
  'd-comm affects ALPHA-ADD-2',
  'd-sum affects ALPHA-ADD-1',
  'd-sum sources upstream:u-dbl',
  'u-dbl affects BETA-DBL-1',
  'h-open about ALPHA-ADD-2',
];

function withFixture(files: Record<string, string>, fn: (f: Fixture) => void): void {
  const f = makeTextFixture({ ...RECORDS, ...files });
  try {
    fn(f);
  } finally {
    f.cleanup();
  }
}

interface SuspectJson {
  links: number;
  suspect: { record: string; field: string; target: string; now: string; reviewed: { by: string; reason: string } | null }[];
  neverReviewed: { record: string; field: string; target: string }[];
  notStanding: number;
  orphans: string[];
}

const suspectJson = (f: Fixture): { code: number; s: SuspectJson } => {
  const r = f.run('--json', 'suspect');
  return { code: r.code, s: JSON.parse(r.stdout) as SuspectJson };
};
const names = (ls: { record: string; field: string; target: string }[]): string[] => ls.map((l) => `${l.record} ${l.field} ${l.target}`).sort();
const baseline = (f: Fixture): void => {
  const r = f.run('review', '--baseline', '--by', 'coordinator', '--reason', 'adopting the stamps');
  assert.equal(r.code, 0, r.stderr);
};
const reword = (f: Fixture): void => f.edit('spec/nodes/alpha.md', 'returns the sum of a and b.', 'returns the sum of a and b, as a number.');

test('reviews: with no spec/reviews.json every link of a standing record is never reviewed; not a failure without --strict', () => {
  withFixture({}, (f) => {
    const { code, s } = suspectJson(f);
    assert.equal(code, 0);
    assert.equal(s.links, ALL_LINKS.length);
    assert.deepEqual(names(s.neverReviewed), [...ALL_LINKS].sort());
    assert.deepEqual(s.suspect, []);
    assert.equal(s.notStanding, 1, 'the resolved hole is not checked');
    const text = f.run('suspect');
    assert.match(text.stdout, /^reviews: 6 links, 0 suspect, 6 never reviewed$/m);
    assert.match(text.stdout, /never reviewed \(6\): not a failure without --strict/);
    assert.match(text.stdout, /^ {2}decision d-sum: affects ALPHA-ADD-1; sources upstream:u-dbl$/m);
    assert.match(text.stdout, /review --baseline/);
    assert.equal(f.run('suspect', '--strict').code, 4);
    assert.equal(f.exists('spec/reviews.json'), false, 'suspect writes nothing');
    const st = f.run('status');
    assert.equal(st.code, 0, st.stderr);
    assert.match(st.stdout, /^reviews: 6 links, 0 suspect, 6 never reviewed$/m);
    assert.doesNotMatch(st.stdout, /suspect:/);
  });
});

test('reviews: a reworded requirement makes the records linked to it suspect, and nothing else', () => {
  withFixture({}, (f) => {
    baseline(f);
    const clean = suspectJson(f);
    assert.equal(clean.code, 0);
    assert.deepEqual([clean.s.suspect, clean.s.neverReviewed], [[], []]);
    reword(f);
    const { code, s } = suspectJson(f);
    assert.equal(code, 3);
    // The decision affecting ALPHA-ADD-1; not the decision on ALPHA-ADD-2 nor the hole about it,
    // not the decision on beta, the upstream record, nor the resolved hole about ALPHA-ADD-1.
    assert.deepEqual(names(s.suspect), ['d-sum affects ALPHA-ADD-1']);
    assert.match(s.suspect[0]?.now ?? '', /as a number/);
    assert.equal(s.suspect[0]?.reviewed?.by, 'coordinator');
    const text = f.run('suspect');
    assert.equal(text.code, 3);
    assert.match(text.stdout, /^reviews: 6 links, 1 suspect, 0 never reviewed$/m);
    assert.match(text.stdout, /decision d-sum {2}\(spec\/decisions\/d-sum\.md; reviewed by coordinator, \d{4}-\d\d-\d\d: "adopting the stamps"\)/);
    assert.match(text.stdout, /affects {2}ALPHA-ADD-1: changed since reviewed\n {6}now: `add\(a, b\)` returns the sum of a and b, as a number\./);
    // status: the summary line and one warning per suspect link; no unit's state is touched.
    const st = f.run('status');
    assert.match(st.stdout, /^reviews: 6 links, 1 suspect, 0 never reviewed$/m);
    assert.match(st.stdout, /^warning: spec\/decisions\/d-sum\.md: suspect: decision d-sum: affects ALPHA-ADD-1 changed since the record was reviewed \(run suspect\)$/m);
    assert.equal(st.stdout.match(/suspect: /g)?.length, 1);
    const js = JSON.parse(f.run('--json', 'status').stdout);
    assert.deepEqual(js.reviews, { links: 6, suspect: 1, neverReviewed: 0 });
    // A hole about the requirement is a record linked to it too.
    f.write('spec/holes/h-two.md', holeMd('h-two', { about: ['ALPHA-ADD-1'] }));
    baseline(f);
    f.edit('spec/nodes/alpha.md', 'as a number.', 'as a finite number.');
    assert.deepEqual(names(suspectJson(f).s.suspect), ['d-sum affects ALPHA-ADD-1', 'h-two about ALPHA-ADD-1']);
  });
});

test('reviews: lock warns about the suspect records linked to the unit it locks, and locks all the same', () => {
  withFixture({}, (f) => {
    baseline(f);
    reword(f); // d-sum, which affects ALPHA-ADD-1, is now suspect
    const a = f.run('lock', 'alpha');
    assert.equal(a.code, 0, a.stderr);
    assert.match(a.stdout, /locked gen\/alpha\//);
    assert.match(a.stderr, /^warning: suspect: decision d-sum: affects ALPHA-ADD-1 changed since the record was reviewed; read the record against it, then review it \(run suspect\)$/m);
    assert.equal(a.stderr.match(/warning: suspect: /g)?.length, 1, 'only the suspect link; d-comm and h-open on ALPHA-ADD-2 are not suspect');
    // Another unit's lock does not warn about alpha's records.
    const b = f.run('lock', 'beta');
    assert.equal(b.code, 0, b.stderr);
    assert.doesNotMatch(b.stderr, /suspect/);
    // Once the record is reviewed, the warning is gone.
    assert.equal(f.run('review', 'd-sum', '--by', 'coordinator', '--reason', 'still holds').code, 0);
    f.write('gen/alpha/main.txt', `${f.read('gen/alpha/main.txt')}one more line\n`);
    const again = f.run('lock', '--regenerated', 'touched for the test', 'alpha');
    assert.equal(again.code, 0, again.stderr);
    assert.doesNotMatch(again.stderr, /suspect/);
  });
});

test('reviews: a requirement moved within its node is not a change; a bare node id follows the node hash', () => {
  withFixture({ 'spec/holes/h-app.md': holeMd('h-app', { about: ['ALPHA-ADD-2'], applied: ['alpha'] }) }, (f) => {
    baseline(f);
    const md = f.read('spec/nodes/alpha.md');
    const one = '- **ALPHA-ADD-1** `add(a, b)` returns the sum of a and b.\n';
    assert.ok(md.includes(one));
    f.write('spec/nodes/alpha.md', md.replace(one, '').replace('  for all finite inputs.\n', `  for all finite inputs.\n${one}`));
    // alpha's node hash changed (the order is text), so only the hole applied in alpha is suspect.
    assert.deepEqual(names(suspectJson(f).s.suspect), ['h-app applied alpha']);
    f.edit('spec/nodes/beta.md', 'Doubles numbers using alpha.', 'Doubles numbers, using alpha.');
    assert.deepEqual(names(suspectJson(f).s.suspect), ['d-beta affects beta', 'h-app applied alpha']);
    // The node's Open questions are outside its hash: no ripple.
    f.edit('spec/nodes/beta.md', '## Open questions\nNone.', '## Open questions\n- Is doubling enough?');
    assert.deepEqual(names(suspectJson(f).s.suspect), ['d-beta affects beta', 'h-app applied alpha']);
  });
});

test('reviews: an upstream record ripples to the decisions citing it by its lines, hash and summary, not by its own affects', () => {
  withFixture({ 'spec/decisions/d-extra.md': decisionMd('d-extra', { affects: ['ALPHA-ADD-2'] }) }, (f) => {
    baseline(f);
    f.write('spec/upstream/u-dbl.md', upstreamMd('u-dbl', { affects: ['BETA-DBL-1', 'ALPHA-ADD-2'], section: 'Doubling, renamed' }));
    // Its own new link is never reviewed; nothing is suspect.
    let { s } = suspectJson(f);
    assert.deepEqual(s.suspect, []);
    assert.deepEqual(names(s.neverReviewed), ['u-dbl affects ALPHA-ADD-2']);
    f.edit('spec/upstream/u-dbl.md', 'One-line summary of u-dbl.', 'A summary of u-dbl, corrected.');
    ({ s } = suspectJson(f));
    assert.deepEqual(names(s.suspect), ['d-sum sources upstream:u-dbl']);
    assert.equal(s.suspect[0]?.now, 'A summary of u-dbl, corrected.');
    f.edit('spec/upstream/u-dbl.md', 'lines: 2-3', 'lines: 2-4');
    assert.deepEqual(names(suspectJson(f).s.suspect), ['d-sum sources upstream:u-dbl']);
  });
});

test('reviews: review re-stamps exactly the records named, records who and why, and refuses what it cannot stamp', () => {
  withFixture({}, (f) => {
    baseline(f);
    reword(f);
    f.edit('spec/nodes/alpha.md', 'is commutative', 'is always commutative');
    assert.deepEqual(names(suspectJson(f).s.suspect), ['d-comm affects ALPHA-ADD-2', 'd-sum affects ALPHA-ADD-1', 'h-open about ALPHA-ADD-2']);
    const before = f.read('spec/reviews.json');
    // Refusals change nothing.
    const refusals: [string[], number, RegExp][] = [
      [['review', 'd-sum'], 2, /--by <role> and --reason "<text>" are required/],
      [['review', 'd-sum', '--by', 'owner'], 2, /--reason/],
      [['review', 'd-sum', '--by', 'owner', '--reason', ' '], 2, /required/],
      [['review', '--by', 'owner', '--reason', 'all of them'], 2, /there is no form that reviews every record/],
      [['review', 'd-sum', '--baseline', '--by', 'owner', '--reason', 'x'], 2, /--baseline alone/],
      [['review', 'd-sum', 'alpha', '--by', 'owner', '--reason', 'x'], 1, /'alpha' is not a decision, upstream record or hole/],
      [['review', 'd-sum', 'nope', '--by', 'owner', '--reason', 'x'], 1, /nothing was stamped/],
    ];
    for (const [args, code, re] of refusals) {
      const r = f.run(...args);
      assert.equal(r.code, code, `${args.join(' ')}: ${r.stdout}${r.stderr}`);
      assert.match(r.stderr, re, args.join(' '));
      assert.equal(f.read('spec/reviews.json'), before, args.join(' '));
    }
    const r = f.run('review', 'd-sum', '--by', 'spec-reviser', '--reason', 'read against the reworded ALPHA-ADD-1; still holds');
    assert.equal(r.code, 0, r.stderr);
    assert.match(r.stdout, /^review decision d-sum: 2 links stamped \(1 suspect cleared\), by spec-reviser: read against the reworded ALPHA-ADD-1; still holds$/m);
    assert.deepEqual(names(suspectJson(f).s.suspect), ['d-comm affects ALPHA-ADD-2', 'h-open about ALPHA-ADD-2']);
    const file = JSON.parse(f.read('spec/reviews.json'));
    assert.equal(file.version, 1);
    assert.deepEqual(Object.keys(file.records['d-sum'].links), ['ALPHA-ADD-1', 'upstream:u-dbl']);
    assert.equal(file.records['d-sum'].review.by, 'spec-reviser');
    assert.match(file.records['d-sum'].review.at, /^\d{4}-\d\d-\d\dT/);
    assert.equal(file.records['d-sum'].baseline.by, 'coordinator', 'the baseline that first stamped it is kept');
    assert.equal(file.records['d-comm'].review, undefined);
    // A list of ids is reviewed together.
    assert.equal(f.run('review', 'd-comm', 'h-open', '--by', 'coordinator', '--reason', 'checked').code, 0);
    assert.equal(suspectJson(f).code, 0);
    // A record whose link does not resolve is refused, with the others named alongside it.
    f.write('spec/decisions/d-bad.md', decisionMd('d-bad', { affects: ['ALPHA-NOPE-1'] }));
    const bad = f.run('review', 'd-comm', 'd-bad', '--by', 'owner', '--reason', 'x');
    assert.equal(bad.code, 1);
    assert.match(bad.stderr, /d-bad: affects ALPHA-NOPE-1 does not exist; correct the record first/);
    // A link dropped from a record loses its stamp at the record's next review.
    f.write('spec/decisions/d-sum.md', decisionMd('d-sum', { affects: ['ALPHA-ADD-1'] }));
    assert.equal(f.run('review', 'd-sum', '--by', 'owner', '--reason', 'source dropped').code, 0);
    assert.deepEqual(Object.keys(JSON.parse(f.read('spec/reviews.json')).records['d-sum'].links), ['ALPHA-ADD-1']);
  });
});

test('reviews: --baseline stamps only links never reviewed and never clears a suspect one', () => {
  withFixture({}, (f) => {
    baseline(f);
    reword(f);
    f.write('spec/decisions/d-new.md', decisionMd('d-new', { affects: ['ALPHA-ADD-1'] }));
    const r = f.run('review', '--baseline', '--by', 'coordinator', '--reason', 'again');
    assert.equal(r.code, 0, r.stderr);
    assert.match(r.stdout, /^review --baseline: stamped 1 link never reviewed, of 1 record$/m);
    assert.match(r.stdout, /left as they are: 1 suspect link \(a baseline never clears one/);
    const { code, s } = suspectJson(f);
    assert.equal(code, 3);
    assert.deepEqual(names(s.suspect), ['d-sum affects ALPHA-ADD-1']);
    assert.deepEqual(s.neverReviewed, []);
    // A second baseline has nothing to do and still leaves them.
    assert.match(f.run('review', '--baseline', '--by', 'coordinator', '--reason', 'again').stdout, /stamped 0 links/);
    assert.equal(suspectJson(f).s.suspect.length, 1);
    // Stamps of a record that no longer exists are reported, and dropped by a baseline.
    f.rm('spec/decisions/d-new.md');
    assert.deepEqual(suspectJson(f).s.orphans, ['d-new']);
    assert.match(f.run('suspect').stdout, /holds stamps of 1 record that no longer exist \(d-new\)/);
    assert.match(f.run('review', '--baseline', '--by', 'coordinator', '--reason', 'tidy').stdout, /dropped the stamps of 1 record/);
    assert.equal(JSON.parse(f.read('spec/reviews.json')).records['d-new'], undefined);
  });
});

test('reviews: a resolved hole, and a record that no longer stands, is never suspect', () => {
  withFixture({ 'spec/decisions/d-old.md': decisionMd('d-old', { affects: ['ALPHA-ADD-1'] }) }, (f) => {
    baseline(f);
    f.write('spec/decisions/d-old.md', decisionMd('d-old', { status: 'withdrawn', affects: ['ALPHA-ADD-1'] }));
    reword(f);
    const { s } = suspectJson(f);
    assert.ok(!s.suspect.some((l) => l.record === 'h-done' || l.record === 'd-old'), JSON.stringify(s.suspect));
    assert.equal(s.notStanding, 2);
    assert.match(f.run('suspect').stdout, /the links of 2 records that no longer stand/);
  });
});

test('reviews: an unreadable spec/reviews.json is an error for suspect and status, and review refuses it', () => {
  withFixture({ 'spec/reviews.json': '{"version": 1, "records": {"d-sum": {"links": {"ALPHA-ADD-1": "x"}}}}\n' }, (f) => {
    const s = f.run('suspect');
    assert.equal(s.code, 1);
    assert.match(s.stderr, /spec\/reviews\.json: record 'd-sum': the stamp of 'ALPHA-ADD-1' is not a sha256/);
    const st = f.run('status');
    assert.equal(st.code, 1);
    assert.match(st.stdout, /^error: spec\/reviews\.json: /m);
    assert.equal(f.run('review', 'd-sum', '--by', 'owner', '--reason', 'x').code, 1);
    f.write('spec/reviews.json', 'not json');
    assert.match(f.run('suspect').stderr, /not valid JSON/);
  });
});

test('records that no longer stand: superseded needs a successor that resolves; withdrawn needs none', () => {
  const cases: [string, Record<string, string>, RegExp][] = [
    ['superseded without superseded-by', { 'spec/decisions/d-old.md': decisionMd('d-old', { status: 'superseded' }) }, /d-old\.md:1: frontmatter has no 'superseded-by'/],
    ['dangling successor', { 'spec/decisions/d-old.md': decisionMd('d-old', { status: 'superseded', extra: 'superseded-by: d-gone\n' }) }, /'superseded-by' names 'd-gone', which is not a decision record/],
    ['successor not a decision', { 'spec/decisions/d-old.md': decisionMd('d-old', { status: 'superseded', extra: 'superseded-by: u-dbl\n' }) }, /'superseded-by' names 'u-dbl', which is not a decision record/],
    ['successor itself', { 'spec/decisions/d-old.md': decisionMd('d-old', { status: 'superseded', extra: 'superseded-by: d-old\n' }) }, /'superseded-by' names the record itself/],
    ['successor on a live record', { 'spec/decisions/d-old.md': decisionMd('d-old', { extra: 'superseded-by: d-sum\n' }) }, /'superseded-by' is set, but the status is 'decided'/],
    ['upstream status other than withdrawn', { 'spec/upstream/u-old.md': upstreamMd('u-old', { extra: 'status: superseded\n' }) }, /'status' is 'superseded'; must be one of withdrawn/],
    ['live decision with empty affects', { 'spec/decisions/d-old.md': decisionMd('d-old', { affects: [] }) }, /'affects' is empty/],
  ];
  for (const [name, files, re] of cases) {
    withFixture(files, (f) => {
      const r = f.run('status');
      assert.equal(r.code, 1, `${name}: ${r.stdout}`);
      assert.match(r.stdout, re, name);
    });
  }
});

test('records that no longer stand: valid with empty affects, out of coverage and impact, links to them reported', () => {
  withFixture({
    'spec/decisions/d-old.md': decisionMd('d-old', { status: 'superseded', affects: [], extra: 'superseded-by: d-sum\n' }),
    'spec/decisions/d-void.md': decisionMd('d-void', { status: 'withdrawn', affects: ['ALPHA-ADD-2'] }),
    'spec/upstream/u-old.md': upstreamMd('u-old', { affects: [], extra: 'status: withdrawn\n' }).replace('affects:\n  - \n', 'affects: []\n'),
    'spec/decisions/d-comm.md': decisionMd('d-comm', { status: 'withdrawn', affects: ['ALPHA-ADD-2'] }),
    'spec/decisions/d-cites.md': decisionMd('d-cites', { affects: ['BETA-DBL-1'], sources: ['upstream:u-old'] }),
    'spec/decisions/d-older.md': decisionMd('d-older', { status: 'superseded', affects: [], extra: 'superseded-by: d-void\n' }),
  }, (f) => {
    f.edit('spec/nodes/alpha.md', '## Decisions\nNone.', '## Decisions\n- Sums (`d-old`, ALPHA-ADD-1).\n- Commutes (`d-comm`, ALPHA-ADD-2).');
    const r = f.run('--json', 'status');
    assert.equal(r.code, 0, r.stdout);
    const s = JSON.parse(r.stdout);
    assert.deepEqual(s.errors, []);
    // ALPHA-ADD-2 is affected only by withdrawn records: uncovered.
    assert.deepEqual(s.uncovered, { alpha: ['ALPHA-ADD-2'], beta: [] });
    assert.equal(s.decisions.find((d: { id: string }) => d.id === 'd-old').supersededBy, 'd-sum');
    assert.equal(s.upstream.find((u: { id: string }) => u.id === 'u-old').withdrawn, true);
    const w = (s.warnings as { file: string; line: number; message: string }[]).map((x) => `${x.file}:${x.line}: ${x.message}`);
    assert.ok(w.includes("spec/decisions/d-cites.md:1: 'sources' names upstream:u-old, which is withdrawn: drop it, or name the record that stands"), w.join('\n'));
    assert.ok(w.some((x) => /^spec\/nodes\/alpha\.md:\d+: ## Decisions names d-old, which is superseded by d-sum: name d-sum instead$/.test(x)), w.join('\n'));
    assert.ok(w.some((x) => /^spec\/nodes\/alpha\.md:\d+: ## Decisions names d-comm, which is withdrawn: drop the line/.test(x)), w.join('\n'));
    assert.ok(w.includes('spec/decisions/d-older.md:1: decision d-older is superseded by d-void, which is withdrawn itself: name the record that stands'), w.join('\n'));
    // status counts the new statuses.
    assert.match(f.run('status').stdout, /^decisions: 7 \(3 decided, 2 superseded, 2 withdrawn\)$/m);
    // impact: the record is named, with no requirements.
    const im = JSON.parse(f.run('--json', 'impact', 'd-void', 'd-old', 'u-old').stdout);
    assert.deepEqual(im.inputs, [
      { arg: 'd-void', kind: 'decision, withdrawn', requirements: [] },
      { arg: 'd-old', kind: 'decision, superseded by d-sum', requirements: [] },
      { arg: 'u-old', kind: 'upstream, withdrawn', requirements: [] },
    ]);
    assert.equal(im.totals.requirements, 0);
    // holes --owner lists no decision that no longer stands.
    assert.match(f.run('holes', '--owner').stdout, /Decisions awaiting the owner \(0\)/);
  });
});

test('size limits: status warns past spec/config.json limits; the defaults hold the fixture; bad values are errors', () => {
  withFixture({}, (f) => {
    let s = JSON.parse(f.run('--json', 'status').stdout);
    assert.deepEqual(s.limits, { nodeLines: 1400, requirementChars: 2000 });
    assert.ok(!s.warnings.some((w: { message: string }) => w.message.startsWith('size:')));
    f.write('spec/config.json', textConfig(['text'], { limits: { nodeLines: 20, requirementChars: 35 } }));
    const r = f.run('status');
    assert.equal(r.code, 0, r.stdout);
    assert.match(r.stdout, /^warning: spec\/nodes\/alpha\.md: size: node alpha is 3\d lines long \(limits\.nodeLines: 20\); split it where its parts change independently$/m);
    assert.match(r.stdout, /^warning: spec\/nodes\/alpha\.md:\d+: size: ALPHA-ADD-1 is 39 characters long \(limits\.requirementChars: 35\); one checkable statement per requirement: split it$/m);
    assert.doesNotMatch(r.stdout, /size: BETA-DBL-1/);
    s = JSON.parse(f.run('--json', 'status').stdout);
    assert.match(r.stdout, /size: ALPHA-ADD-2 is 43 characters/);
    assert.deepEqual(s.limits, { nodeLines: 20, requirementChars: 35 });
    for (const [limits, re] of [
      [{ nodeLines: 0 }, /limits\.nodeLines: must be an integer >= 1 \(got 0\)/],
      [{ requirementChars: 'long' }, /limits\.requirementChars: must be an integer >= 1/],
      [{ lines: 3 }, /limits\.lines: unknown key \(expected nodeLines, requirementChars\)/],
      [[1], /'limits' must be an object/],
    ] as const) {
      f.write('spec/config.json', textConfig(['text'], { limits }));
      const bad = f.run('status');
      assert.equal(bad.code, 1, JSON.stringify(limits));
      assert.match(bad.stdout, re);
    }
  });
});

test('reviews: status prints at most ten suspect links, then how many more', () => {
  const id = (i: number): string => `d-${String(i).padStart(2, '0')}`;
  const many = Object.fromEntries(Array.from({ length: 12 }, (_, i) => [`spec/decisions/${id(i)}.md`, decisionMd(id(i), { affects: ['ALPHA-ADD-1'] })]));
  withFixture(many, (f) => {
    baseline(f);
    reword(f);
    const st = f.run('status');
    assert.match(st.stdout, /^reviews: 18 links, 13 suspect, 0 never reviewed$/m);
    assert.equal(st.stdout.match(/^warning: .*: suspect: /gm)?.length, 10);
    assert.match(st.stdout, /^warning: spec\/reviews\.json: and 3 more: run suspect$/m);
    const r = f.run('--json', 'suspect');
    assert.equal(r.code, 3);
    assert.equal(JSON.parse(r.stdout).suspect.length, 13);
  });
});
