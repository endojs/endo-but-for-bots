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
  type Links = Record<string, Record<string, Record<string, string | string[]>>>;
  const recipe = readJson<{ requirements: Links; callers?: Links }>(
    join(root, 'targets/native/recipes/worker-recovery.json'),
  );
  return [recipe?.requirements, recipe?.callers].flatMap(links =>
    Object.entries(links ?? {}).flatMap(([id, groups]) =>
      Object.entries(groups).flatMap(([group, entries]) =>
        Object.entries(entries).flatMap(([path, value]) => {
          const anchors = Array.isArray(value) ? value : [value];
          if (!anchors.length || new Set(anchors).size !== anchors.length ||
              anchors.some(anchor => typeof anchor !== 'string' || !anchor.trim())) {
            throw new Error(`${id}: invalid ${group} anchors for ${path}`);
          }
          return anchors.map(anchor => ({ id, group, path, anchor }));
        }),
      ),
    ),
  );
}

function location(file: string, anchor: string): number {
  if (!existsSync(file)) return 0;
  const text = readFileSync(file, 'utf8');
  const at = text.indexOf(anchor);
  if (at < 0 || text.indexOf(anchor, at + anchor.length) >= 0) return 0;
  return text.slice(0, at).split('\n').length;
}

type RetainedHit = {
  file: string;
  line: number | null;
  kind: 'req' | 'test';
  name: string;
  note: string;
  inCheck: false;
  origin: 'retained';
  ids: string[];
};

type OwnedCitation = Pick<RetainedHit, 'kind' | 'line' | 'name' | 'ids'>;

function ownedCitations(file: string, ids: string[]): OwnedCitation[] {
  if (!ids.length) return [];
  const citations: OwnedCitation[] = [];
  if (file.endsWith('.rs') && existsSync(file)) {
    const lines = readFileSync(file, 'utf8').split(/\r?\n/);
    const annotation = /^\s*\/\/ (req: (\S+))\s*$/;
    for (const [index, line] of lines.entries()) {
      const [, label, id] = annotation.exec(line) ?? [];
      if (!id || !label || !ids.includes(id)) continue;

      // A run of annotations immediately above #[test] cites that test.
      let next = index + 1;
      while (annotation.test(lines[next] ?? '')) next += 1;
      const test = lines[next]?.trim() === '#[test]'
        ? /^\s*fn (\w+)\(/.exec(lines[next + 1] ?? '')?.[1]
        : undefined;
      citations.push(test
        ? { kind: 'test', line: next + 2, name: test, ids: [id] }
        : { kind: 'req', line: index + 1, name: label, ids: [id] });
    }
  }
  const unannotated = ids.filter(id => !citations.some(citation => citation.ids.includes(id)));
  if (unannotated.length) {
    citations.push({ kind: 'req', line: null, name: '', ids: unannotated });
  }
  return citations;
}

function locatedOwnership(root: string, ids: string[]) {
  return Object.entries(ownership(root)).flatMap(([file, entry]) =>
    ownedCitations(join(root, '../..', file), ids.filter(id => entry.requirements.includes(id)))
      .map(citation => ({ ...citation, file, note: 'owned by ' + entry.owner })),
  );
}

function locatedRecoveryLinks(root: string, ids: string[]) {
  return recoveryLinks(root).filter(link => ids.includes(link.id)).map(link => ({
    ...link,
    line: location(join(root, '../..', link.path), link.anchor) || null,
  }));
}

export function retainedTraceHits(root: string, ids: string[]): RetainedHit[] {
  const origin = { inCheck: false, origin: 'retained' } as const;
  return [
    ...locatedRecoveryLinks(root, ids).map(({ id, group, path, anchor, line }) => ({
      ...origin,
      file: path,
      line,
      kind: group === 'checks' ? 'test' as const : 'req' as const,
      name: anchor,
      note: 'worker ' + group,
      ids: [id],
    })),
    ...locatedOwnership(root, ids).map(hit => ({ ...origin, ...hit })),
    ...recipes(root).flatMap(({ native }) => witnesses(native)).flatMap(witness => {
      const matched = ids.filter(id => witness.ids.includes(id));
      if (!matched.length) return [];
      const { check, note } = witness;
      const caseName = check.case.split('::').at(-1) ?? check.case;
      const line = location(join(root, '../..', check.source), 'fn ' + caseName + '(');
      const shared = { ...origin, kind: 'test' as const, ids: matched };
      return [
        { ...shared, file: check.source, line: line || null, name: check.case, note },
        ...(check.helpers ?? []).map(file => ({
          ...shared,
          file,
          line: null,
          name: '',
          note: `${note} helper for ${check.case}`,
        })),
      ];
    }),
  ];
}

export function retainedStatus(root: string, ids: string[]) {
  const worker = recoveryLinks(root).filter(link => ids.includes(link.id));
  const paths = new Set<string>();
  const checks = new Set(recipes(root).flatMap(({ native }) => witnesses(native))
    .filter(witness => witness.ids.some(id => ids.includes(id)))
    .map(({ check }) => check.source));
  for (const hit of locatedOwnership(root, ids)) {
    (hit.kind === 'test' ? checks : paths).add(hit.file);
  }
  for (const link of worker) {
    (link.group === 'checks' ? checks : paths).add(link.path);
  }
  if (!paths.size && !checks.size) return undefined;
  const command = worker.length ? 'rust/engine/spec/specgraph worker-check'
    : 'python3 rust/engine/targets/native/workflow.py impact ' + ids[0];
  return { paths: [...paths].sort(), checks: [...checks].sort(), command };
}

export function retainedTraceNotes(root: string, id: string): string[] {
  const owned = Object.entries(ownership(root))
    .filter(([, entry]) => entry.requirements.includes(id));
  const relevant = recipes(root).filter(({ native }) => native.requirements[id]);
  return [
    ...locatedRecoveryLinks(root, [id]).map(({ group, path, anchor, line }) =>
      `worker ${group}: ${path}:${line ?? 'unresolved'} (${anchor})`),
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
  const owned = ownedCitations(abs, owner?.requirements ?? []);
  return {
    abs,
    rel,
    isTest: checks.length > 0 || (links.length > 0 && links.every(link => link.group === 'checks'))
      || (owned.length > 0 && owned.every(citation => citation.kind === 'test')),
    inCheck: false,
    imports: [],
    findings: [],
    warnings: [],
    citations: [
      ...links.map(({ group, id, anchor }) => ({
        kind: group === 'checks' ? 'test' as const : 'req' as const,
        ids: [id], line: location(abs, anchor), name: anchor, note: 'worker ' + group,
      })),
      ...owned.map(citation => ({ ...citation, line: citation.line ?? 1, note: owner?.owner ?? '' })),
      ...checks.map(({ check, ids, note }) => ({
        kind: 'test' as const,
        ids,
        line: 1,
        name: check.case,
        note: check.source === path ? note : `${note} helper`,
      })),
    ].sort((a, b) => a.line - b.line),
  };
}
