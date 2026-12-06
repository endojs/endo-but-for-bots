import { existsSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';

import type { FileAnalysis } from '../../.specgraph/workflow/tools/target-api.ts';

type OwningEntry = { owner: string; requirements: string[] };
type WitnessMode = 'smoke' | 'pilot';
type Witness = {
  package: string;
  suite: string;
  case: string;
  source: string;
  helpers?: string[];
};
type NativeRecipe = {
  requirements: Record<string, Record<WitnessMode, string[]>>;
} & Record<WitnessMode, Record<string, Witness>>;

const witnessNotes = {
  smoke: 'inherited native smoke witness',
  pilot: 'provisional native pilot witness',
} as const;

const recipePath = 'targets/native/recipes/uint8array-harden.json';

function readJson<T>(file: string): T | undefined {
  return existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : undefined;
}

function ownership(root: string) {
  return readJson<{ owned_paths: Record<string, OwningEntry> }>(
    join(root, 'targets/native/ownership.json'),
  )?.owned_paths ?? {};
}

function recipe(root: string) {
  return readJson<NativeRecipe>(join(root, recipePath));
}

function witnesses(native: NativeRecipe | undefined) {
  if (!native) return [];
  return (['smoke', 'pilot'] as const).flatMap(mode =>
    Object.entries(native[mode]).map(([key, check]) => ({
      check,
      note: witnessNotes[mode],
      ids: Object.entries(native.requirements)
        .filter(([, req]) => req[mode].includes(key))
        .map(([id]) => id),
    })),
  );
}

export function retainedTraceNotes(root: string, id: string): string[] {
  const owned = Object.entries(ownership(root))
    .filter(([, entry]) => entry.requirements.includes(id));
  const pilot = recipe(root);
  const requirement = pilot?.requirements[id];
  if (!owned.length && !requirement) return [];
  return [
    ...owned.map(([file, { owner }]) => `retained path: ${file} (${owner})`),
    ...(requirement ? [`native recipe: ${recipePath}`] : []),
    ...witnesses(pilot)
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
  const checks = witnesses(recipe(root)).filter(({ check }) =>
    check.source === path || check.helpers?.includes(path),
  );
  if (!owner && !checks.length) return null;
  return {
    abs,
    rel,
    isTest: checks.length > 0,
    inCheck: false,
    imports: [],
    findings: [],
    warnings: [],
    citations: [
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
