// In-place units: a behaviour node whose `code:` names existing files where they already are
// (and `checks:` the checks that exercise them), instead of a generated gen/<id>/. The code cites
// requirements as generated code does; `lock` records its hashes in spec/locks/<id>.json; a node
// edit makes the unit stale-body and an edit of its files makes it `changed`, and a review then
// a lock clears either. Generated units are untouched by anything here.
//
// The paths are relative to the spec root (files or directories; a directory is every file
// under it, `node_modules` and dot-directories skipped); `..` is allowed, but every path must
// resolve inside the git repository that contains the spec root.

import * as fs from 'node:fs';
import * as path from 'node:path';
import type { BehaviourNode, Issue, RunResult, Spec } from './specgraph.ts';
import { cmp, isInside, relTo, unitDirOf, unitFiles } from './specgraph.ts';
import type { Target } from './target-api.ts';

/** Where an in-place unit's lock is written, relative to the spec root. */
export const inPlaceLockRel = (id: string): string => `spec/locks/${id}.json`;

/**
 * The lock file of unit `id`: gen/<id>/lock.json while gen/<id>/ exists (a generated unit),
 * else spec/locks/<id>.json (an in-place unit, which has no gen/<id>/).
 */
export function lockFileOf(root: string, id: string): string {
  const dir = unitDirOf(root, id);
  return fs.existsSync(dir) ? path.join(dir, 'lock.json') : path.join(root, 'spec', 'locks', `${id}.json`);
}

/** Whether unit `id` is an in-place unit (its node has `code:` and its target reads in-place units). */
export const isInPlace = (spec: Spec, id: string): boolean => (spec.nodes.get(id)?.inPlace ?? null) !== null;

/** The ids of the in-place units, sorted. */
export const inPlaceIds = (spec: Spec): string[] => [...spec.nodes.values()].filter((n) => n.inPlace !== null).map((n) => n.id).sort(cmp);

/**
 * The files a lock of `id` hashes: a generated unit's gen/<id>/ (unit-relative keys, records
 * excluded); an in-place unit's code and check files (spec-root-relative keys).
 */
export function placedFiles(spec: Spec, id: string): Map<string, string> {
  const ip = spec.nodes.get(id)?.inPlace ?? null;
  if (ip === null) return unitFiles(spec.root, id);
  const out = new Map<string, string>();
  for (const rel of [...ip.code, ...ip.checks].sort(cmp)) {
    const abs = path.resolve(spec.root, rel);
    if (fs.existsSync(abs) && fs.statSync(abs).isFile()) out.set(rel, abs);
  }
  return out;
}

/** `code:` and `checks:` as a node writes them: a list each (absent: empty). */
export function readPlacement(fm: ReadonlyMap<string, string | string[]>, report: (message: string) => void): { code: string[]; checks: string[] } {
  const list = (key: string): string[] => {
    const v = fm.get(key);
    if (v === undefined) return [];
    if (typeof v === 'string') {
      report(`'${key}' must be a list of paths relative to the spec root, e.g. [src/pricing/]`);
      return [];
    }
    if (v.length === 0) report(`'${key}' is empty: list the ${key === 'code' ? 'files or directories of the unit\'s code' : 'check files or directories'}, or drop the key`);
    if (new Set(v).size !== v.length) report(`'${key}' lists a path twice`);
    return v;
  };
  const code = list('code');
  const checks = list('checks');
  if (fm.has('checks') && !fm.has('code')) report("'checks' without 'code': only an in-place unit names its checks (a generated unit's checks are gen/<id>/check/)");
  return { code, checks };
}

/** The files under `abs` (itself when it is a file): `node_modules` and dot-directories skipped, symlinks not followed. */
function filesUnder(abs: string): string[] {
  if (fs.statSync(abs).isFile()) return [abs];
  const out: string[] = [];
  const walk = (d: string): void => {
    for (const e of fs.readdirSync(d, { withFileTypes: true }).sort((a, b) => cmp(a.name, b.name))) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) {
        if (e.name !== 'node_modules' && !e.name.startsWith('.')) walk(p);
      } else if (e.isFile()) out.push(p);
    }
  };
  walk(abs);
  return out;
}

/** The top of the git repository that contains `dir` (a directory holding `.git`), real path; null when there is none. */
function repositoryTop(dir: string): string | null {
  for (let d = fs.realpathSync(dir); ; d = path.dirname(d)) {
    if (fs.existsSync(path.join(d, '.git'))) return d;
    if (path.dirname(d) === d) return null;
  }
}

/**
 * Resolve every node's `code:` and `checks:` (after the whole graph is read): set `inPlace` on
 * each node with `code:` whose target reads in-place units, and report the graph errors: a target
 * without the capability, a path that does not exist, leaves the git repository of the spec root
 * or lies under gen/, a file in two units (or in a unit's code and its checks), and an in-place
 * unit that also has a gen/<id>/.
 */
export function resolveInPlace(root: string, nodes: ReadonlyMap<string, BehaviourNode>, targetOf: (node: BehaviourNode) => Target | null, errors: Issue[]): void {
  const placed = [...nodes.values()].filter((n) => n.code.length > 0).sort((a, b) => cmp(a.id, b.id));
  if (placed.length === 0) return;
  const top = repositoryTop(root);
  const gen = path.join(root, 'gen');
  /** Every file of an in-place unit so far: spec-root-relative path → the node and key that list it. */
  const owner = new Map<string, { id: string; key: string }>();
  for (const n of placed) {
    const err = (message: string): void => {
      errors.push({ file: n.file, line: 1, message });
    };
    const t = targetOf(n);
    if (t !== null && t.inPlace !== true) {
      err(`'code' makes ${n.id} an in-place unit, which target ${t.name} does not support (it has no in-place capability): generate the unit into gen/${n.id}/, or give it a target that reads in-place units`);
      continue;
    }
    if (top === null) err(`'code' needs the spec root inside a git repository: the paths of an in-place unit must lie inside the repository that contains the spec root`);
    if (fs.existsSync(unitDirOf(root, n.id))) err(`${n.id} is an in-place unit (it has 'code'), but gen/${n.id}/ exists: an in-place unit has no gen/${n.id}/; remove the directory, or the node's 'code' and 'checks'`);
    const files: Record<'code' | 'checks', string[]> = { code: [], checks: [] };
    for (const key of ['code', 'checks'] as const) {
      for (const p of key === 'code' ? n.code : n.checks) {
        const abs = path.resolve(root, p);
        if (!fs.existsSync(abs)) {
          err(`'${key}' names '${p}', which does not exist`);
          continue;
        }
        if (top !== null && !isInside(fs.realpathSync(abs), top)) {
          err(`'${key}' names '${p}', which is outside the git repository that contains the spec root`);
          continue;
        }
        if (isInside(abs, gen)) {
          err(`'${key}' names '${p}', which is under gen/ (it holds generated units; an in-place unit's files stay where they are, outside gen/)`);
          continue;
        }
        for (const f of filesUnder(abs)) files[key].push(relTo(root, f));
      }
    }
    // A file belongs to one unit, and is either code or a check of it.
    const clashes = new Map<string, string[]>();
    for (const key of ['code', 'checks'] as const) {
      for (const f of [...new Set(files[key])]) {
        const prev = owner.get(f);
        if (prev === undefined) {
          owner.set(f, { id: n.id, key });
          continue;
        }
        const what = prev.id === n.id ? `'${prev.key}' and '${key}' share` : `'${key}' and ${prev.id}'s '${prev.key}' share`;
        clashes.set(what, [...(clashes.get(what) ?? []), f]);
      }
    }
    for (const [what, fs2] of clashes) {
      const why = what.startsWith("'code' and 'checks'") ? 'a file is code or a check, not both' : 'a file belongs to one unit';
      err(`${what} ${fs2.length === 1 ? 'a file' : `${fs2.length} files`} (${fs2.slice(0, 3).join(', ')}${fs2.length > 3 ? ', …' : ''}): ${why}`);
    }
    n.inPlace = { code: [...new Set(files.code)].sort(cmp), checks: [...new Set(files.checks)].sort(cmp) };
  }
}

/** Locks in spec/locks/ of no in-place unit (a unit turned into a generated one, or a node removed): warnings. */
export function strayLocks(root: string, nodes: ReadonlyMap<string, BehaviourNode>, warnings: Issue[]): void {
  const dir = path.join(root, 'spec', 'locks');
  if (!fs.existsSync(dir)) return;
  for (const f of fs.readdirSync(dir).sort(cmp)) {
    const id = f.endsWith('.json') ? f.slice(0, -5) : '';
    const n = nodes.get(id);
    if (n !== undefined && n.code.length > 0) continue;
    warnings.push({
      file: `spec/locks/${f}`,
      line: 0,
      message: n !== undefined
        ? `the lock of an in-place unit, but ${id} is not one now (its node has no 'code'); the full lock of gen/${id}/ removes it`
        : `no in-place unit '${id}' (spec/locks/ holds only the locks of nodes with 'code'); delete it`,
    });
  }
}

/** One line naming an in-place unit's paths: `code src/pricing/; checks test/pricing.test.ts` (or `; no checks`). */
export function describePlacement(node: BehaviourNode): string {
  return `in place: code ${node.code.join(', ')}; ${node.checks.length > 0 ? `checks ${node.checks.join(', ')}` : 'no checks (none run for this unit)'}`;
}

/** Commands about generated code refuse an in-place unit with this line. */
export function inPlaceRefusal(cmd: string, node: BehaviourNode, code: number): RunResult {
  return {
    code,
    stdout: '',
    stderr: `refusing to run ${cmd} for ${node.id}: it is an in-place unit (code: ${node.code.join(', ')}), and ${cmd} is about generated code in gen/${node.id}/. An in-place unit is reviewed and locked (plan ${node.id}, review, then lock ${node.id}); to regenerate it, remove 'code' and 'checks' from its node and run a full generation into gen/${node.id}/\n`,
  };
}
