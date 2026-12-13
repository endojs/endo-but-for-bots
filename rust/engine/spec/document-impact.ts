import { resolve } from 'node:path';

import {
  type Impact,
  cmp,
  impact,
  loadSpec,
} from '../.specgraph/workflow/tools/specgraph.ts';
import { readRegistries } from './registries.ts';

const engineRoot = resolve(import.meta.dirname, '..');
const repoRoot = resolve(engineRoot, '../..');

export function impactDocuments(
  root: string,
  cwd: string,
  args: string[],
  original: Impact,
): Impact | undefined {
  if (!original.unknown.some(arg => arg.endsWith('.md'))) return undefined;

  const spec = loadSpec(root);
  const documents = new Map<string, { id: string } | { requirements: string[] }>();
  for (const records of [spec.nodes, spec.constraints, spec.decisions, spec.upstream, spec.holes]) {
    for (const { file, id } of records.values()) {
      documents.set(resolve(root, file), { id });
    }
  }
  for (const [file, entries] of readRegistries(spec).files) {
    const requirements = [...new Set(entries.map(({ id }) => id))]
      .filter(id => spec.requirements.has(id))
      .sort(cmp);
    documents.set(resolve(root, file), { requirements });
  }

  const bases = root === engineRoot ? [cwd, root, repoRoot] : [cwd, root];
  const paths = new Map(original.unknown.flatMap(arg => {
    if (!arg.endsWith('.md')) return [];
    const document = bases.map(base => documents.get(resolve(base, arg))).find(value => value !== undefined);
    return document ? [[arg, document] as const] : [];
  }));
  if (paths.size === 0) return undefined;

  const report = impact(spec, args.flatMap(arg => {
    const document = paths.get(arg);
    if (!document) return [arg];
    return 'id' in document ? [document.id] : document.requirements;
  }));
  const inputs = new Map(report.inputs.map(input => [input.arg, input]));
  report.inputs = args.flatMap(arg => {
    const document = paths.get(arg);
    if (document && 'requirements' in document) {
      return [{ arg, kind: 'registry', requirements: document.requirements }];
    }
    const input = inputs.get(document?.id ?? arg);
    return input ? [{ ...input, arg }] : [];
  });
  return report;
}
