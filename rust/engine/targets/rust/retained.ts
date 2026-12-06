import { existsSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';

import type { FileAnalysis } from '../../.specgraph/workflow/tools/target-api.ts';

type OwningEntry = { owner: string; requirements: string[] };
type ReviewEntry = OwningEntry & { scope: 'retained-review' | 'prospective-source' };
type WitnessMode = 'smoke' | 'pilot' | 'delivery' | 'map_controls';
type Witness = {
  package: string;
  suite: string;
  case: string;
  source: string;
  helpers?: string[];
};
type NativeRecipe = {
  requirements?: Record<string, Partial<Record<WitnessMode, string[]>>>;
  cases?: Record<string, { observation?: { witness: string; evidence: string } }>;
  reverse_requirements?: Record<string, string[]>;
  activation?: 'planned';
  deferred_requirements?: Record<string, { pending: string }>;
} & Partial<Record<WitnessMode, Record<string, Witness>>>;

const witnessNotes = {
  smoke: 'inherited native smoke witness',
  pilot: 'provisional native pilot witness',
  delivery: 'provisional native delivery witness',
  map_controls: 'provisional native Map control',
} as const;

const recipePaths = [
  'targets/native/recipes/uint8array-harden.json',
  'targets/native/recipes/native-delivery.json',
  'targets/native/recipes/native-map-numeric-pilot.json',
  'targets/native/recipes/native-map-controls.json',
  'targets/native/recipes/native-aot-trial.json',
  'targets/native/recipes/native-compartment-restart-trial.json',
];

function readJson<T>(file: string): T | undefined {
  return existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : undefined;
}

function ownership(root: string) {
  const inventory = readJson<{
    owned_paths: Record<string, OwningEntry>;
    review_paths?: Record<string, ReviewEntry>;
  }>(
    join(root, 'targets/native/ownership.json'),
  );
  return { owned: inventory?.owned_paths ?? {}, review: inventory?.review_paths ?? {} };
}

function recipes(root: string) {
  return recipePaths.flatMap(file => {
    const data = readJson<NativeRecipe>(join(root, file));
    return data ? [{ file, data }] : [];
  });
}

function witnesses(native: NativeRecipe) {
  return (['smoke', 'pilot', 'delivery', 'map_controls'] as const).flatMap(mode =>
    Object.entries(native[mode] ?? {}).map(([key, check]) => ({
      check,
      note: witnessNotes[mode],
      ids: Object.entries(native.requirements ?? {})
        .filter(([, req]) => req[mode]?.includes(key))
        .map(([id]) => id),
    })),
  );
}

export function retainedTraceNotes(root: string, id: string): string[] {
  const paths = ownership(root);
  const owned = Object.entries(paths.owned)
    .filter(([, entry]) => entry.requirements.includes(id));
  const review = Object.entries(paths.review)
    .filter(([, entry]) => entry.requirements.includes(id));
  const related = recipes(root).filter(({ data }) =>
    data.requirements?.[id] || data.deferred_requirements?.[id] || data.reverse_requirements?.[id]);
  return [
    ...owned.map(([file, { owner }]) => `retained path: ${file} (${owner})`),
    ...review.map(([file, { owner, scope }]) => `${scope}: ${file} (${owner})`),
    ...related.map(({ file, data }) => {
      if (data.deferred_requirements?.[id]) return `deferred from numeric pilot: ${file}`;
      if (data.activation === 'planned') return `planned native recipe: ${file}`;
      return `native recipe: ${file}`;
    }),
    ...related.flatMap(({ file, data }) =>
      (data.reverse_requirements?.[id] ?? []).map(name => {
        const observation = data.cases?.[name]?.observation;
        return observation
          ? `provisional native observation: ${name} (${observation.witness}, ${observation.evidence})`
          : `planned native case: ${file} (${name})`;
      }),
    ),
    ...related.flatMap(({ data }) => witnesses(data))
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
  const paths = ownership(root);
  const owner = paths.owned[path];
  const review = paths.review[path];
  const mapping = owner ?? review;
  const checks = recipes(root).flatMap(({ data }) => witnesses(data)).filter(({ check }) =>
    check.source === path || check.helpers?.includes(path),
  );
  if (!mapping && !checks.length) return null;
  return {
    abs,
    rel,
    isTest: checks.length > 0,
    inCheck: false,
    imports: [],
    findings: [],
    warnings: [],
    citations: [
      ...(mapping ? [{
        kind: 'req' as const,
        ids: mapping.requirements,
        line: 1,
        name: '',
        note: review ? `${review.owner} (${review.scope})` : mapping.owner,
      }] : []),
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
