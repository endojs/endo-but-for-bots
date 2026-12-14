// Renders the spec graph as an SVG: `node tools/specgraph-svg.ts [--root <dir>] [out.svg]`.
// Reads everything from `specgraph status --json` plus line counts under gen/.
// Left column: authored decisions (with bundled edges to the units they affect)
// and the upstream record count; under each unit box: its open holes.
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isImplFile, unitFiles } from './specgraph.ts';

interface NodeInfo {
  id: string;
  status: string;
  depends: string[];
  requirements: number;
  requirementIds: string[];
}
interface DecisionInfo {
  id: string;
  status: string;
  affects: string[];
}
interface UpstreamInfo {
  id: string;
  check: string;
}
interface HoleInfo {
  id: string;
  about: string[];
  status: string;
  blocks: boolean;
  /** Touched units that have not applied the resolution; the only units the hole blocks. */
  pending?: string[];
}
interface ConstraintInfo {
  id: string;
  scope: string | string[];
  requirements: string[];
}
interface Status {
  nodes: NodeInfo[];
  constraints: ConstraintInfo[];
  decisions?: DecisionInfo[];
  upstream?: UpstreamInfo[];
  holes?: HoleInfo[];
  notes?: string[];
}

const toolsDir = dirname(fileURLToPath(import.meta.url));
const argv = process.argv.slice(2);
let root = process.cwd();
const rootAt = argv.indexOf('--root');
if (rootAt >= 0) {
  root = resolve(argv[rootAt + 1] ?? '.');
  argv.splice(rootAt, 2);
}
const out = argv[0] ?? join(root, 'spec', 'graph.svg');
// status exits 1 on graph errors but still prints its JSON.
const statusRun = spawnSync(process.execPath, [join(toolsDir, 'specgraph.ts'), '--root', root, 'status', '--json'], { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
const status: Status = JSON.parse(statusRun.stdout);
const decisions = status.decisions ?? [];
const upstream = status.upstream ?? [];
const holes = status.holes ?? [];

/** Lines of a unit's implementation files (outside check/) or of its check files; records and evidence are not counted. */
const countLines = (id: string, wantCheck: boolean): number => {
  if (!existsSync(join(root, 'gen', id))) return 0;
  let n = 0;
  for (const [rel, abs] of unitFiles(root, id)) if (isImplFile(rel) !== wantCheck) n += readFileSync(abs, 'utf8').split('\n').length - 1;
  return n;
};
const specLines = (id: string): number =>
  readFileSync(join(root, 'spec', 'nodes', `${id}.md`), 'utf8').split('\n').length - 1;

// Layer = longest dependency path to a node with no dependencies.
const byId = new Map(status.nodes.map((n) => [n.id, n]));
const depth = new Map<string, number>();
const depthOf = (id: string): number => {
  const known = depth.get(id);
  if (known !== undefined) return known;
  const deps = byId.get(id)?.depends ?? [];
  const d = deps.length === 0 ? 0 : 1 + Math.max(...deps.map(depthOf));
  depth.set(id, d);
  return d;
};
status.nodes.forEach((n) => depthOf(n.id));
const layers: NodeInfo[][] = [];
for (const n of [...status.nodes].sort((a, b) => a.id.localeCompare(b.id))) {
  const d = depthOf(n.id);
  (layers[d] ??= []).push(n);
}

// Which unit an `affects` / `about` entry lands in: a node id, or the node owning a requirement ID.
const reqOwner = new Map<string, string>();
for (const n of status.nodes) for (const r of n.requirementIds ?? []) reqOwner.set(r, n.id);
const unitsOf = (refs: string[]): Map<string, number> => {
  const m = new Map<string, number>();
  for (const x of refs) {
    const n = byId.get(x);
    if (n) m.set(n.id, (m.get(n.id) ?? 0) + n.requirements);
    else {
      const o = reqOwner.get(x);
      if (o !== undefined) m.set(o, (m.get(o) ?? 0) + 1);
    }
  }
  return m;
};
const reqCount = (refs: string[]): number => {
  const ids = new Set<string>();
  for (const x of refs) {
    const n = byId.get(x);
    if (n) for (const r of n.requirementIds ?? []) ids.add(r);
    else ids.add(x);
  }
  return ids.size;
};

const BOX_W = 230;
const BOX_H = 104;
const GAP_X = 40;
const HOLES_H = 20; // the "N open holes" line under each box
const LANE = 14; // vertical spacing of decision-bundle lanes above a layer
const widest = Math.max(1, ...layers.map((l) => l.length));
const GAP_Y = Math.max(76, HOLES_H + 40 + widest * LANE);
const PAD = 32;
const TITLE_H = 64 + (decisions.length > 0 ? 12 + widest * LANE : 0);
const SIDE_W = 300;
const graphW = widest * BOX_W + (widest - 1) * GAP_X;
const graphH = layers.length * BOX_H + (layers.length - 1) * GAP_Y + HOLES_H;
const sideH = 44 + status.constraints.length * 46 + 12;

// Decisions column (left), wrapped into balanced columns when it would outgrow the graph.
const DEC_W = 240;
const DEC_GAP = 14;
const ROW_H = 22;
const DEC_HEAD = 44;
const DEC_FOOT = 58;
const EDGE_W = decisions.length > 0 ? 110 : 48;
const fitRows = Math.max(12, Math.floor((graphH - DEC_HEAD - DEC_FOOT) / ROW_H));
const decCols = Math.max(1, Math.ceil(decisions.length / fitRows));
const decRows = Math.max(1, Math.ceil(decisions.length / decCols));
const decW = decCols * DEC_W + (decCols - 1) * DEC_GAP;
const decH = DEC_HEAD + decRows * ROW_H + DEC_FOOT;
const GX = PAD + decW + EDGE_W; // left edge of the unit graph

const bodyH = Math.max(graphH, sideH, decH);
const W = GX + graphW + 56 + SIDE_W + PAD;
const LEGEND_H = 44;
const H = TITLE_H + bodyH + LEGEND_H + PAD;

const pos = new Map<string, { x: number; y: number }>();
const laneOf = new Map<string, number>();
layers.forEach((layer, li) => {
  const rowW = layer.length * BOX_W + (layer.length - 1) * GAP_X;
  const x0 = GX + (graphW - rowW) / 2;
  layer.forEach((n, i) => {
    const p = { x: x0 + i * (BOX_W + GAP_X), y: TITLE_H + li * (BOX_H + GAP_Y) };
    pos.set(n.id, p);
    laneOf.set(n.id, p.y - 14 - i * LANE);
  });
});

const esc = (s: string): string => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const statusLabel: Record<string, string> = {
  fresh: 'locked',
  missing: 'not generated',
  'stale-body': 'stale: spec changed',
  'stale-dep': 'stale: dependency contract changed',
  recheck: 'constraints changed: recheck',
  drift: 'files differ from lock',
};

const parts: string[] = [];
parts.push(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" font-family="system-ui, -apple-system, 'Segoe UI', sans-serif">
<style>
  .bg{fill:#fbfaf7} .ink{fill:#1d1c1a} .mute{fill:#6b6862} .box{fill:#fff;stroke:#cfcbc2}
  .edge{stroke:#6b6862;fill:none} .arrow{fill:#6b6862} .side{fill:#f1eee7;stroke:#cfcbc2}
  .fresh{fill:#2f7d4f} .missing{fill:#9a968d} .stale{fill:#b3541e} .chip{fill:#e9e5db}
  .decided{fill:#2f7d4f} .default{fill:#c08a12} .open{fill:#b3541e}
  .dedge{stroke:#4f6fa8;fill:none;opacity:.45} .bundle{stroke:#4f6fa8;fill:none;opacity:.8} .dlabel{fill:#4f6fa8}
  .warn{fill:#b3541e}
  @media (prefers-color-scheme: dark){
    .bg{fill:#17161a} .ink{fill:#ecebe6} .mute{fill:#a09d95} .box{fill:#211f25;stroke:#45424b}
    .edge{stroke:#a09d95} .arrow{fill:#a09d95} .side{fill:#1d1b21;stroke:#45424b}
    .fresh{fill:#58b47e} .missing{fill:#7d7a83} .stale{fill:#e08a55} .chip{fill:#302d36}
    .decided{fill:#58b47e} .default{fill:#e2b440} .open{fill:#e08a55}
    .dedge{stroke:#8eaee6} .bundle{stroke:#8eaee6} .dlabel{fill:#8eaee6} .warn{fill:#e08a55}
  }
</style>
<rect class="bg" width="${W}" height="${H}"/>
<text class="ink" x="${PAD}" y="30" font-size="18" font-weight="600">Spec graph</text>
<text class="mute" x="${PAD}" y="50" font-size="12">Each box is a behaviour node and the unit generated from it. An arrow points to a node whose contract is used.${decisions.length > 0 ? ' Blue lines: decisions, bundled per unit they affect.' : ''}</text>`);

// Decision rows and their bundled edges to units (drawn first: boxes and chips sit on top).
const decRow = (i: number): { x: number; y: number } => {
  const col = Math.floor(i / decRows);
  return { x: PAD + col * (DEC_W + DEC_GAP), y: TITLE_H + DEC_HEAD + (i % decRows) * ROW_H };
};
const sortedDecisions = [...decisions].sort((a, b) => a.id.localeCompare(b.id));
const bundles = new Map<string, number>();
const trunkX = GX - 26;
sortedDecisions.forEach((d, i) => {
  const r = decRow(i);
  const x1 = r.x + DEC_W;
  const y1 = r.y + ROW_H / 2 - 2;
  for (const [unit] of unitsOf(d.affects)) {
    const lane = laneOf.get(unit);
    if (lane === undefined) continue;
    bundles.set(unit, (bundles.get(unit) ?? 0) + 1);
    const mx = (x1 + trunkX) / 2;
    parts.push(`<path class="dedge" stroke-width="0.9" d="M${x1},${y1} C${mx},${y1} ${mx},${lane} ${trunkX},${lane}"/>`);
  }
});
for (const [unit, k] of [...bundles].sort((a, b) => a[0].localeCompare(b[0]))) {
  const p = pos.get(unit);
  const lane = laneOf.get(unit);
  if (!p || lane === undefined) continue;
  const dx = p.x + 18;
  parts.push(`<path class="bundle" stroke-width="${Math.min(1.2 + 0.5 * k, 5).toFixed(1)}" d="M${trunkX},${lane} H${dx - 8} Q${dx},${lane} ${dx},${lane + 8} V${p.y}"/>`);
  parts.push(`<text class="dlabel" x="${dx + 6}" y="${lane - 3}" font-size="10">${k} decision${k === 1 ? '' : 's'}</text>`);
}

// Edges: from the top of the dependent to the bottom of the dependency.
for (const n of status.nodes) {
  const to = pos.get(n.id);
  if (!to) continue;
  for (const d of n.depends) {
    const from = pos.get(d);
    if (!from) continue;
    const x1 = to.x + BOX_W / 2;
    const y1 = to.y;
    const x2 = from.x + BOX_W / 2;
    const y2 = from.y + BOX_H + HOLES_H + 7;
    const my = (y1 + y2) / 2;
    parts.push(`<path class="edge" stroke-width="1.4" d="M${x1},${y1} C${x1},${my} ${x2},${my} ${x2},${y2}"/>`);
    parts.push(`<path class="arrow" d="M${x2},${y2 - 7} l-5,9 l10,0 z"/>`);
  }
}

for (const n of status.nodes) {
  const p = pos.get(n.id);
  if (!p) continue;
  const cls = n.status === 'fresh' ? 'fresh' : n.status === 'missing' ? 'missing' : 'stale';
  const impl = countLines(n.id, false);
  const checks = countLines(n.id, true);
  parts.push(`<g>
<rect class="box" x="${p.x}" y="${p.y}" width="${BOX_W}" height="${BOX_H}" rx="8"/>
<rect class="${cls}" x="${p.x}" y="${p.y}" width="6" height="${BOX_H}" rx="3"/>
<text class="ink" x="${p.x + 20}" y="${p.y + 28}" font-size="16" font-weight="600">${esc(n.id)}</text>
<circle class="${cls}" cx="${p.x + 25}" cy="${p.y + 45}" r="4.5"/>
<text class="mute" x="${p.x + 36}" y="${p.y + 49}" font-size="12">${esc(n.status === 'missing' && impl > 0 ? 'generated, checks not yet passed' : (statusLabel[n.status] ?? n.status))}</text>
<text class="ink" x="${p.x + 20}" y="${p.y + 72}" font-size="12">${n.requirements} requirements · ${specLines(n.id)} spec lines</text>
<text class="mute" x="${p.x + 20}" y="${p.y + 90}" font-size="12">${impl} code lines · ${checks} check lines</text>
</g>`);
  const mine = holes.filter((h) => h.status === 'open' && unitsOf(h.about).has(n.id));
  const blocking = mine.filter((h) => h.blocks && (h.pending ?? [n.id]).includes(n.id)).length;
  parts.push(`<text class="mute" x="${p.x + 8}" y="${p.y + BOX_H + 14}" font-size="11">${mine.length} open hole${mine.length === 1 ? '' : 's'} (<tspan class="${blocking > 0 ? 'warn' : 'mute'}">${blocking} blocking</tspan>)</text>`);
}

// Decisions column.
{
  const x = PAD;
  const y = TITLE_H;
  const counts = ['decided', 'convention', 'needs-owner', 'open'].map((s) => `${decisions.filter((d) => d.status === s).length} ${s}`).join(' · ');
  parts.push(`<rect class="side" x="${x}" y="${y}" width="${decW}" height="${decH}" rx="8"/>
<text class="ink" x="${x + 16}" y="${y + 24}" font-size="13" font-weight="600">Decisions</text>
<text class="mute" x="${x + decW - 16}" y="${y + 24}" font-size="11" text-anchor="end">${decisions.length > 0 ? esc(counts) : 'none yet'}</text>`);
  sortedDecisions.forEach((d, i) => {
    const r = decRow(i);
    const id = d.id.length > 26 ? d.id.slice(0, 25) + '…' : d.id;
    const units = [...unitsOf(d.affects).keys()].sort().join(', ');
    parts.push(`<g><title>${esc(`${d.id} (${d.status}) affects ${units || 'no unit'}`)}</title><rect class="chip" x="${r.x + 10}" y="${r.y}" width="${DEC_W - 20}" height="${ROW_H - 4}" rx="4"/>
<circle class="${d.status === 'decided' || d.status === 'open' ? d.status : d.status === 'needs-owner' ? 'default' : 'missing'}" cx="${r.x + 21}" cy="${r.y + 9}" r="4"/>
<text class="ink" x="${r.x + 31}" y="${r.y + 13}" font-size="11">${esc(id)}</text>
<text class="mute" x="${r.x + DEC_W - 16}" y="${r.y + 13}" font-size="10" text-anchor="end">${reqCount(d.affects)} req</text></g>`);
  });
  const changed = upstream.filter((u) => u.check === 'upstream-changed').length;
  const unchecked = upstream.filter((u) => u.check === 'unchecked').length;
  const fy = y + DEC_HEAD + decRows * ROW_H + 10;
  parts.push(`<line class="edge" stroke-width="0.6" x1="${x + 12}" x2="${x + decW - 12}" y1="${fy}" y2="${fy}"/>
<text class="ink" x="${x + 16}" y="${fy + 20}" font-size="12" font-weight="600">Upstream records: ${upstream.length}</text>
<text class="${changed > 0 ? 'warn' : 'mute'}" x="${x + 16}" y="${fy + 37}" font-size="11">${changed} changed${unchecked > 0 ? ` · ${unchecked} unchecked (no clone)` : ''}</text>`);
}

// Constraint panel.
const sx = GX + graphW + 56;
const sy = TITLE_H;
parts.push(`<path class="edge" stroke-width="1.4" stroke-dasharray="4 4" d="M${sx - 12},${sy + 8} h-16 v${graphH - HOLES_H - 16} h16"/>`);
parts.push(`<rect class="side" x="${sx}" y="${sy}" width="${SIDE_W}" height="${sideH}" rx="8"/>
<text class="ink" x="${sx + 16}" y="${sy + 24}" font-size="13" font-weight="600">Constraint nodes</text>
<text class="mute" x="${sx + 16}" y="${sy + 40}" font-size="11">Own no code. Checked against every unit in scope.</text>`);
status.constraints.forEach((c, i) => {
  const y = sy + 52 + i * 46;
  const scope = Array.isArray(c.scope) ? c.scope.join(', ') : c.scope;
  parts.push(`<rect class="chip" x="${sx + 12}" y="${y}" width="${SIDE_W - 24}" height="38" rx="6"/>
<text class="ink" x="${sx + 22}" y="${y + 16}" font-size="12" font-weight="600">${esc(c.id)}</text>
<text class="mute" x="${sx + SIDE_W - 22}" y="${y + 16}" font-size="11" text-anchor="end">scope: ${esc(scope)}</text>
<text class="mute" x="${sx + 22}" y="${y + 31}" font-size="11">${esc(c.requirements.join('  '))}</text>`);
});

// Legend.
const ly = TITLE_H + bodyH + 30;
const legend: [string, string][] = [
  ['fresh', 'locked: checks pass against current spec'],
  ['stale', 'stale: regenerate'],
  ['missing', 'not generated, or not yet locked'],
  ['decided', 'decision: owner chose'],
  ['default', 'decision: needs the owner'],
  ['missing', 'decision: convention'],
  ['open', 'decision: open'],
];
let lx = PAD;
for (const [cls, label] of legend) {
  parts.push(`<circle class="${cls}" cx="${lx + 5}" cy="${ly - 4}" r="4.5"/><text class="mute" x="${lx + 16}" y="${ly}" font-size="11">${esc(label)}</text>`);
  lx += 30 + label.length * 6.1;
}
parts.push('</svg>');

writeFileSync(out, parts.join('\n') + '\n');
console.log(`wrote ${out}`);
