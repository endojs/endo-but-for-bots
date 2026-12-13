import { existsSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';

import type { FileAnalysis } from '../../.specgraph/workflow/tools/target-api.ts';

type OwningEntry = { owner: string; requirements: string[] };
const witnessModes = ['smoke', 'pilot', 'primitives'] as const;
type WitnessMode = (typeof witnessModes)[number];
type Witness = {
  package: string;
  suite: string;
  case: string;
  source: string;
  helpers?: string[];
};
type NativeRecipe = {
  requirements: Record<string, Partial<Record<WitnessMode, string[]>>>;
} & Partial<Record<WitnessMode, Record<string, Witness>>>;

const witnessNotes = {
  smoke: 'inherited native smoke witness',
  pilot: 'provisional native hardening witness',
  primitives: 'provisional native primitive witness',
} as const;

const recipePaths = [
  'targets/native/recipes/uint8array-harden.json',
  'targets/native/recipes/native-primitives.json',
];

function readJson<T>(file: string): T | undefined {
  return existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : undefined;
}

function ownership(root: string) {
  return readJson<{ owned_paths: Record<string, OwningEntry> }>(
    join(root, 'targets/native/ownership.json'),
  )?.owned_paths ?? {};
}

function recipes(root: string) {
  return recipePaths.flatMap(path => {
    const native = readJson<NativeRecipe>(join(root, path));
    return native ? [{ path, native }] : [];
  });
}

function witnesses(native: NativeRecipe) {
  return witnessModes.flatMap(mode =>
    Object.entries(native[mode] ?? {}).map(([key, check]) => ({
      check,
      note: witnessNotes[mode],
      ids: Object.entries(native.requirements)
        .filter(([, req]) => req[mode]?.includes(key))
        .map(([id]) => id),
    })),
  );
}

// The worker's contract crosses the native crate, the supervisor and the
// built boot scripts. Resolve reviewed anchors at trace time so line numbers
// follow the source. The native audit rejects absent or ambiguous anchors.
function recoveryLinks(root: string) {
  const recipe = readJson<{
    requirements: Record<string, Record<string, Record<string, string>>>;
  }>(join(root, 'targets/native/recipes/worker-recovery.json'));
  return Object.entries(recipe?.requirements ?? {}).flatMap(([id, groups]) =>
    Object.entries(groups).flatMap(([group, entries]) =>
      Object.entries(entries).map(([path, anchor]) => ({ id, group, path, anchor }))));
}

function location(file: string, anchor: string): number {
  if (!existsSync(file)) return 0;
  return readFileSync(file, 'utf8').split('\n').findIndex(line => line.includes(anchor)) + 1;
}

export function retainedStatus(root: string, ids: string[]) {
  const worker = recoveryLinks(root).filter(link => ids.includes(link.id));
  const paths = new Set(Object.entries(ownership(root))
    .filter(([, entry]) => ids.some(id => entry.requirements.includes(id)))
    .map(([file]) => file));
  const checks = new Set(recipes(root).flatMap(({ native }) => witnesses(native))
    .filter(witness => witness.ids.some(id => ids.includes(id)))
    .map(({ check }) => check.source));
  for (const link of worker) {
    (link.group === 'checks' ? checks : paths).add(link.path);
  }
  if (!paths.size) return undefined;
  const command = worker.length ? 'rust/engine/spec/specgraph worker-check'
    : 'python3 rust/engine/targets/native/workflow.py impact ' + ids[0];
  return { paths: [...paths].sort(), checks: [...checks].sort(), command };
}

export function retainedTraceNotes(root: string, id: string): string[] {
  const owned = Object.entries(ownership(root))
    .filter(([, entry]) => entry.requirements.includes(id));
  const relevant = recipes(root).filter(({ native }) => native.requirements[id]);
  return [
    ...recoveryLinks(root).filter(link => link.id === id).map(({ group, path, anchor }) => {
      const line = location(join(root, '../..', path), anchor);
      return `worker ${group}: ${path}:${line || 'unresolved'} (${anchor})`;
    }),
    ...owned.map(([file, { owner }]) => `retained path: ${file} (${owner})`),
    ...relevant.map(({ path }) => `native recipe: ${path}`),
    ...relevant.flatMap(({ native }) => witnesses(native))
      .filter(({ ids }) => ids.includes(id))
      .flatMap(({ check, note }) => {
        const witness = `${check.package}/${check.suite}::${check.case}`;
        return [
          `${note}: ${witness} (${check.source})`,
          ...(check.helpers ?? []).map(file => `${note} helper: ${file} (${witness})`),
        ];
      }),
  ];
}

export function retainedTraceFile(root: string, abs: string, rel: string): FileAnalysis | null {
  const path = relative(join(root, '../..'), abs);
  const owner = ownership(root)[path];
  const checks = recipes(root)
    .flatMap(({ native }) => witnesses(native))
    .filter(({ check }) => check.source === path || check.helpers?.includes(path));
  const links = recoveryLinks(root).filter(link => link.path === path);
  if (!owner && !checks.length && !links.length) return null;
  return {
    abs,
    rel,
    isTest: checks.length > 0 || (links.length > 0 && links.every(link => link.group === 'checks')),
    inCheck: false,
    imports: [],
    findings: [],
    warnings: [],
    citations: [
      ...links.map(({ group, id, anchor }) => ({
        kind: group === 'checks' ? 'test' as const : 'req' as const,
        ids: [id], line: location(abs, anchor), name: anchor, note: 'worker ' + group,
      })),
      ...(owner ? [{ kind: 'req' as const, ids: owner.requirements, line: 1, name: '', note: owner.owner }] : []),
      ...checks.map(({ check, ids, note }) => ({
        kind: 'test' as const,
        ids,
        line: 1,
        name: check.case,
        note: check.source === path ? note : `${note} helper`,
      })),
    ],
  };
}
