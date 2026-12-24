// Writes the data file for an interactive spec explorer page, which a project
// keeps next to it (by default <root>/spec/explorer-data.json):
// `node <workflow>/tools/specgraph-explorer.ts --root <project> [out.json]`.
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { impact, loadSpec, unitStatus } from './specgraph.ts';

const argv = process.argv.slice(2);
const rootAt = argv.indexOf('--root');
const root = resolve(rootAt >= 0 ? (argv[rootAt + 1] ?? '.') : '.');
if (rootAt >= 0) argv.splice(rootAt, 2);
const out = argv[0] ?? join(root, 'spec', 'explorer-data.json');
const spec = loadSpec(root);

// A reference in `affects` / `about` is a requirement ID, or a node or
// constraint id that stands for the unit as a whole.
const split = (refs: string[]): { reqs: string[]; wholes: string[] } => {
  const reqs: string[] = [];
  const wholes: string[] = [];
  for (const r of refs) (spec.requirements.has(r) ? reqs : wholes).push(r);
  return { reqs, wholes };
};

const units = [...spec.nodes.values()].map((n) => ({
  id: n.id,
  status: unitStatus(spec, n).status,
  depends: n.depends,
}));

const constraints = [...spec.constraints.values()].map((c) => ({
  id: c.id,
  reqs: c.requirements.map((r) => r.id),
}));

const requirements = [];
for (const n of spec.nodes.values()) {
  for (const r of n.requirements) {
    const imp = impact(spec, [r.id]);
    const u = imp.units.find((x) => x.id === n.id);
    requirements.push({
      id: r.id,
      unit: n.id,
      text: u?.requirements[0]?.text ?? '',
      tests: (u?.tests ?? []).map((t) => `${t.file}:${t.line}`),
      code: (u?.code ?? []).map((t) => `${t.file}:${t.line}`),
    });
  }
}
for (const c of spec.constraints.values()) {
  for (const r of c.requirements) {
    const imp = impact(spec, [r.id]);
    const u = imp.units.find((x) => x.id === c.id);
    requirements.push({ id: r.id, unit: c.id, text: u?.requirements[0]?.text ?? '', tests: [], code: [] });
  }
}

const data = {
  units,
  constraints,
  requirements,
  decisions: [...spec.decisions.values()].map((d) => ({ id: d.id, title: d.title, status: d.status, sources: d.sources, ...split(d.affects) })),
  upstream: [...spec.upstream.values()].map((u) => ({
    id: u.id,
    title: u.title,
    source: u.source,
    section: u.section,
    lines: u.lines ? `${u.lines.from}-${u.lines.to}` : "",
    ...split(u.affects),
  })),
  holes: [...spec.holes.values()].map((h) => ({
    id: h.id,
    title: h.title,
    cls: h.class,
    status: h.status,
    blocks: h.blocks,
    foundBy: h.foundBy,
    ...split(h.about),
  })),
};

writeFileSync(out, JSON.stringify(data) + '\n');
console.log(`wrote ${out} (${requirements.length} requirements, ${data.decisions.length} decisions, ${data.upstream.length} upstream, ${data.holes.length} holes)`);
