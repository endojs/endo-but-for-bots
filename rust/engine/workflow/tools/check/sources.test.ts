// spec/sources.json, the fetch-upstream command (against a local git repository) and `world`.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import * as path from 'node:path';
import test from 'node:test';
import { type Fixture, upstreamMd } from './fixture.ts';
import { makeTextFixture as makeFixture } from './text-fixture.ts';

const sha = (s: string): string => createHash('sha256').update(s).digest('hex');
const COMMIT_A = 'a'.repeat(40);

function withFixture(files: Record<string, string>, fn: (f: Fixture) => void): void {
  const f = makeFixture(files);
  try {
    fn(f);
  } finally {
    f.cleanup();
  }
}

const sources = (o: Record<string, unknown>): string => JSON.stringify(o, null, 2);

function git(cwd: string, ...args: string[]): string {
  const r = spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.invalid', '-c', 'commit.gpgsign=false', '-c', 'init.defaultBranch=main', ...args], { cwd, encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  return r.stdout.trim();
}

test('sources: spec/sources.json is parsed and reported by status --json', () => {
  withFixture(
    {
      'spec/upstream/u.md': upstreamMd('u', { source: 'up:docs/Spec.md' }),
      'spec/sources.json': sources({ up: { url: 'https://example.invalid/up.git', commit: COMMIT_A, use: 'the up spec' } }),
    },
    (f) => {
      const s = JSON.parse(f.run('status', '--json').stdout);
      assert.deepEqual(s.errors, []);
      assert.deepEqual(s.sources, [{ name: 'up', url: 'https://example.invalid/up.git', commit: COMMIT_A, use: 'the up spec' }]);
      // without the file: null, and records may name any repository
      f.rm('spec/sources.json');
      const s2 = JSON.parse(f.run('status', '--json').stdout);
      assert.equal(s2.sources, null);
      assert.deepEqual(s2.errors, []);
    },
  );
});

test('sources: an upstream record naming an unlisted repository is a graph error', () => {
  withFixture(
    {
      'spec/upstream/u.md': upstreamMd('u', { source: 'other:docs/Spec.md' }),
      'spec/sources.json': sources({ up: { url: 'https://example.invalid/up.git', commit: COMMIT_A, use: 'x' } }),
    },
    (f) => {
      const r = f.run('status');
      assert.equal(r.code, 1);
      assert.match(r.stdout, /error: spec\/upstream\/u\.md:1: 'source' names repository 'other', which is not listed in spec\/sources\.json/);
    },
  );
});

test('sources: validation errors', async (t) => {
  const ok = { url: 'https://example.invalid/up.git', commit: COMMIT_A, use: 'x' };
  const cases: [string, string, RegExp][] = [
    ['not JSON', '{', /spec\/sources\.json: not valid JSON/],
    ['not an object', '[]', /spec\/sources\.json: must be an object/],
    ['entry not an object', sources({ up: 'x' }), /source 'up': must be an object with url, commit and use/],
    ['missing url', sources({ up: { ...ok, url: undefined } }), /source 'up': 'url' must be a non-empty string/],
    ['empty use', sources({ up: { ...ok, use: ' ' } }), /source 'up': 'use' must be a non-empty string/],
    ['multi-line use', sources({ up: { ...ok, use: 'a\nb' } }), /source 'up': 'use' must be one line/],
    ['short commit', sources({ up: { ...ok, commit: 'abc123' } }), /source 'up': 'commit' must be a full commit hash/],
    ['unknown key', sources({ up: { ...ok, branch: 'main' } }), /source 'up': unknown key 'branch'/],
    ['bad name', sources({ '../up': ok }), /source '\.\.\/up': the name must be a directory name/],
  ];
  for (const [name, content, want] of cases) {
    await t.test(name, () => {
      withFixture({ 'spec/sources.json': content }, (f) => {
        const r = f.run('status');
        assert.equal(r.code, 1, r.stdout);
        assert.match(r.stdout, want);
        assert.match(r.stdout, /graph invalid/);
        assert.match(f.run('fetch-upstream').stderr, /fetch-upstream: spec\/sources\.json is invalid/);
      });
    });
  }
});

test('fetch-upstream: clones at the pinned commit, skips when current, re-fetches when the pin moves', () => {
  withFixture({ 'spec/upstream/dbl-text.md': upstreamMd('dbl-text', { affects: ['BETA-DBL-1'] }) }, (f) => {
    // A local upstream repository with two commits.
    const remote = path.join(f.root, 'remote-up');
    f.write('remote-up/docs/Spec.md', 'line one\nline two\nline three\n');
    git(remote, 'init', '-q');
    git(remote, 'add', '.');
    git(remote, 'commit', '-q', '-m', 'one');
    const c1 = git(remote, 'rev-parse', 'HEAD');
    f.write('remote-up/docs/Spec.md', 'line one\nline 2\nline three\n');
    git(remote, 'commit', '-q', '-am', 'two');
    const c2 = git(remote, 'rev-parse', 'HEAD');
    const pin = (commit: string): void => f.write('spec/sources.json', sources({ up: { url: remote, commit, use: 'the up spec' } }));
    f.edit('spec/upstream/dbl-text.md', '0'.repeat(64), sha('line two\nline three'));
    pin(c1);

    assert.match(f.run('status').stdout, /no clone in \.upstream\/ \(run fetch-upstream\)/);
    let r = f.run('fetch-upstream');
    assert.equal(r.code, 0, r.stderr);
    assert.equal(r.stdout, `up: fetched ${c1.slice(0, 12)} into .upstream/up/\n`);
    assert.equal(git(path.join(f.root, '.upstream', 'up'), 'rev-parse', 'HEAD'), c1);
    assert.equal(f.read('.upstream/up/docs/Spec.md'), 'line one\nline two\nline three\n');
    let s = JSON.parse(f.run('status', '--json').stdout);
    assert.equal(s.upstream[0].check, 'ok');
    assert.deepEqual(s.warnings.filter((w: { file: string }) => w.file.startsWith('spec/sources') || w.file.startsWith('spec/upstream')), []);

    // already at the commit: skipped
    r = f.run('fetch-upstream', 'up');
    assert.equal(r.code, 0);
    assert.equal(r.stdout, `up: already at ${c1.slice(0, 12)}\n`);

    // the pin moves: status says the clone is behind, fetch-upstream re-fetches
    pin(c2);
    assert.match(f.run('status').stdout, new RegExp(`warning: spec/sources\\.json: \\.upstream/up is at ${c1.slice(0, 12)}, but the pinned commit is ${c2.slice(0, 12)} \\(run fetch-upstream up\\)`));
    const j = JSON.parse(f.run('fetch-upstream', '--json').stdout);
    assert.equal(j.ok, true);
    assert.deepEqual(j.sources, [{ name: 'up', url: remote, commit: c2, action: 'refetched', previous: c1, error: '' }]);
    assert.equal(git(path.join(f.root, '.upstream', 'up'), 'rev-parse', 'HEAD'), c2);
    s = JSON.parse(f.run('status', '--json').stdout);
    assert.equal(s.upstream[0].check, 'upstream-changed');

    // a directory that is not a clone is replaced
    f.rm('.upstream/up');
    f.write('.upstream/up/docs/Spec.md', 'hand-made\n');
    r = f.run('fetch-upstream');
    assert.equal(r.code, 0, r.stderr);
    assert.match(r.stdout, /up: re-fetched .* \(was not a clone\)/);
    assert.equal(f.exists('.upstream/up/.git'), true);

    // a commit the repository does not have: fails, the existing clone is kept
    pin('b'.repeat(40));
    r = f.run('fetch-upstream');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /up: fetch of bbbbbbbbbbbb from .* failed: git fetch/);
    assert.equal(git(path.join(f.root, '.upstream', 'up'), 'rev-parse', 'HEAD'), c2);
    assert.deepEqual(f.run('fetch-upstream').stdout, '');
  });
});

test('fetch-upstream: needs spec/sources.json, known names and git', () => {
  withFixture({}, (f) => {
    let r = f.run('fetch-upstream');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /fetch-upstream: no spec\/sources\.json; list the pinned upstream repositories there/);
    f.write('spec/sources.json', sources({ up: { url: path.join(f.root, 'nowhere'), commit: COMMIT_A, use: 'x' } }));
    r = f.run('fetch-upstream', 'nope');
    assert.equal(r.code, 1);
    assert.match(r.stderr, /fetch-upstream: not in spec\/sources\.json: nope/);
    const savedPath = process.env['PATH'];
    process.env['PATH'] = path.join(f.root, 'no-bin');
    try {
      r = f.run('fetch-upstream');
    } finally {
      process.env['PATH'] = savedPath;
    }
    assert.equal(r.code, 1);
    assert.match(r.stderr, /git is not on the PATH \(fetch-upstream needs git\)/);
    assert.equal(f.exists('.upstream/up'), false);
  });
});

test('world: defaults to closed, accepts open, rejects anything else; status --json reports it', () => {
  withFixture({}, (f) => {
    let s = JSON.parse(f.run('status', '--json').stdout);
    assert.deepEqual(s.nodes.map((n: { world: string }) => n.world), ['closed', 'closed']);
    f.edit('spec/nodes/alpha.md', 'depends: []', 'depends: []\nworld: open');
    f.edit('spec/nodes/beta.md', 'depends: [alpha]', 'depends: [alpha]\nworld: closed');
    s = JSON.parse(f.run('status', '--json').stdout);
    assert.deepEqual(s.errors, []);
    assert.deepEqual(s.nodes.map((n: { world: string }) => n.world), ['open', 'closed']);
    f.edit('spec/nodes/alpha.md', 'world: open', 'world: half-open');
    const r = f.run('status');
    assert.equal(r.code, 1);
    assert.match(r.stdout, /error: spec\/nodes\/alpha\.md:1: 'world' must be closed or open \(got "half-open"\)/);
    f.edit('spec/nodes/alpha.md', 'world: half-open', 'world: [open]');
    assert.match(f.run('status').stdout, /'world' must be closed or open \(got \["open"\]\)/);
  });
});
