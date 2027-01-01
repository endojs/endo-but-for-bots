// Check the workflow and its example target for project-specific terms and machine paths.
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import test from 'node:test';
import { REPO } from './fixture.ts';

/**
 * Terms of the first project built with the workflow, as regex sources. Each
 * is written with one letter in a character class so that a plain grep for the
 * term does not find this file.
 */
const PROJECT_TERMS = ['ocap[n]', 'syru[p]', 'capt[p]', 'locato[r]', 'gobli[n]s', 'end[o]', 'sturdyre[f]', 'swis[s]', 'netlaye[r]'];
const PROJECT_RE = new RegExp(PROJECT_TERMS.join('|'), 'i');
/** Absolute paths of a particular machine or session. */
const ABSOLUTE_RE = /\/(home|tmp)\//;
const SELF = path.resolve(import.meta.filename);

/** Every scanned file, with a path relative to the workflow directory. */
function scanned(): { file: string; rel: string }[] {
  return files(REPO).map((file) => ({ file, rel: path.relative(REPO, file) }));
}

function files(dir: string): string[] {
  const out: string[] = [];
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    if (e.name === 'node_modules' || e.name === '.git') continue;
    const p = path.join(dir, e.name);
    if (e.isDirectory()) out.push(...files(p));
    else if (e.isFile() && path.resolve(p) !== SELF) out.push(p);
  }
  return out;
}

test('workflow files name no project and carry no absolute paths', () => {
  const all = scanned();
  assert.ok(all.length > 10, `expected to scan the workflow directory, found ${all.length} files`);
  const findings: string[] = [];
  for (const { file: f, rel } of all) {
    if (PROJECT_RE.test(rel)) findings.push(`${rel}: file name matches a project term`);
    const lines = fs.readFileSync(f, 'utf8').split('\n');
    lines.forEach((line, i) => {
      const m = PROJECT_RE.exec(line);
      if (m) findings.push(`${rel}:${i + 1}: project term '${m[0]}'`);
      const a = ABSOLUTE_RE.exec(line);
      if (a) findings.push(`${rel}:${i + 1}: absolute path '${a[0]}'`);
    });
  }
  assert.deepEqual(findings, []);
});

/**
 * Identifiers of the spec graphs that sit beside the workflow in its own source repository
 * (`<repo>/<project>/spec/`): decision, upstream and hole ids, requirement IDs, the names of
 * pinned sources and the path segments of their URLs. Node ids are left out: a unit is often
 * named by an ordinary word, which the workflow may use too. Read at test time, so this file
 * names none of them.
 */
function siblingIdentifiers(): Map<string, string> {
  const terms = new Map<string, string>();
  const parent = path.dirname(REPO);
  for (const d of fs.readdirSync(parent, { withFileTypes: true })) {
    const dir = path.join(parent, d.name);
    if (!d.isDirectory() || d.name.startsWith('.') || d.name === 'node_modules' || dir === REPO) continue;
    const spec = path.join(dir, 'spec');
    if (!fs.existsSync(path.join(spec, 'nodes'))) continue;
    const where = path.relative(parent, spec);
    for (const kind of ['decisions', 'upstream', 'holes']) {
      const k = path.join(spec, kind);
      if (!fs.existsSync(k)) continue;
      for (const f of fs.readdirSync(k)) if (f.endsWith('.md')) terms.set(f.slice(0, -3), `${where}/${kind}`);
    }
    for (const f of fs.readdirSync(path.join(spec, 'nodes'))) {
      if (!f.endsWith('.md')) continue;
      const text = fs.readFileSync(path.join(spec, 'nodes', f), 'utf8');
      for (const m of text.matchAll(/\*\*([A-Z][A-Z0-9]*(?:-[A-Z0-9]+)*-\d+)\*\*/g)) if (m[1] !== undefined) terms.set(m[1], `${where}/nodes/${f}`);
    }
    const sources = path.join(spec, 'sources.json');
    if (fs.existsSync(sources)) {
      const parsed: unknown = JSON.parse(fs.readFileSync(sources, 'utf8'));
      for (const [name, v] of Object.entries(parsed !== null && typeof parsed === 'object' ? parsed : {})) {
        terms.set(name, `${where}/sources.json`);
        const url: unknown = v !== null && typeof v === 'object' && 'url' in v ? v.url : undefined;
        if (typeof url !== 'string' || !URL.canParse(url)) continue;
        for (const seg of new URL(url).pathname.split('/')) if (seg !== '') terms.set(seg.replace(/\.git$/, ''), `${where}/sources.json`);
      }
    }
  }
  return terms;
}

test('workflow files use no identifier of a project beside it', (t) => {
  const terms = siblingIdentifiers();
  if (terms.size === 0) {
    t.skip('no spec graph beside the workflow');
    return;
  }
  const esc = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const alternatives = [...terms.keys()].sort((a, b) => b.length - a.length || (a < b ? -1 : 1)).map(esc).join('|');
  const re = new RegExp(`(?<![A-Za-z0-9_-])(${alternatives})(?![A-Za-z0-9_-])`, 'gi');
  const byLower = new Map([...terms].map(([k, v]) => [k.toLowerCase(), v]));
  const findings: string[] = [];
  for (const { file: f, rel } of scanned()) {
    fs.readFileSync(f, 'utf8').split('\n').forEach((l, i) => {
      for (const m of l.matchAll(re)) findings.push(`${rel}:${i + 1}: '${m[1] ?? ''}' (from ${byLower.get((m[1] ?? '').toLowerCase()) ?? '?'})`);
    });
  }
  assert.deepEqual(findings, []);
});
