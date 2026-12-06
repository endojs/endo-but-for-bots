import { existsSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';

import type { FileAnalysis } from '../../.specgraph/workflow/tools/target-api.ts';

type OwningEntry = { owner: string; requirements: string[] };
type Smoke = { package: string; suite: string; case: string; source: string };
type NativeRecipe = {
  requirements: Record<string, { smoke: string[] }>;
  smoke: Record<string, Smoke>;
};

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

export function retainedTraceNotes(root: string, id: string): string[] {
  const owned = Object.entries(ownership(root))
    .filter(([, entry]) => entry.requirements.includes(id));
  const pilot = recipe(root);
  const requirement = pilot?.requirements[id];
  if (!owned.length && !requirement) return [];
  return [
    ...owned.map(([file, { owner }]) => `retained path: ${file} (${owner})`),
    ...(requirement ? [`native recipe: ${recipePath}`] : []),
    ...(requirement?.smoke ?? []).map(key => {
      const check = pilot!.smoke[key]!;
      return `inherited witness: ${check.package}/${check.suite}::${check.case} (${check.source})`;
    }),
  ];
}

export function retainedTraceFile(root: string, abs: string, rel: string): FileAnalysis | null {
  const path = relative(join(root, '../..'), abs);
  const owner = ownership(root)[path];
  const pilot = recipe(root);
  const checks = Object.entries(pilot?.smoke ?? {}).filter(([, smoke]) => smoke.source === path);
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
      ...checks.map(([key, check]) => ({
        kind: 'test' as const,
        ids: Object.entries(pilot!.requirements)
          .filter(([, req]) => req.smoke.includes(key))
          .map(([id]) => id),
        line: 1,
        name: check.case,
        note: 'inherited native witness',
      })),
    ],
  };
}
