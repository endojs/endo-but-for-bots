// Setting up a project: `init` (the layout, the constraint libraries, spec/config.json, the
// package script, the ignore lines, and what each target sets up through its `init` hook) and
// `doctor` (what an adopter most often gets wrong, one line each). Both are core commands: they
// name no target, and what a target needs comes through its optional `init` and `doctor` hooks
// (target-api.ts).
//
//   init --target <name>=<module path> [--target ...] [--default <name>]
//     paths are relative to the current directory; spec/config.json gets them relative to the
//     spec root. Idempotent: what exists and agrees is left alone, what exists and differs is
//     reported and kept. Ends with `status`.
//   doctor
//     one line per check (`ok`, `FAIL`, `note`); exit 1 when any fails.

import { spawnSync } from 'node:child_process';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import { type RunResult, isPlainObject, listFiles, parseFrontmatter, relTo, run, splitLines } from './specgraph.ts';
import type { DoctorLine, InitPlan, SetupContext } from './target-api.ts';
import { type Target, loadProjectTargets, loadTarget, refusedModulePath } from './targets.ts';

/** The oldest Node the tool runs on (workflow/package.json "engines"). */
export const MIN_NODE = '22.18';

/** The tool itself, and the protocol's constraint library beside it. */
const TOOL = fileURLToPath(new URL('./specgraph.ts', import.meta.url));
const PROTOCOL_LIBRARY = fileURLToPath(new URL('../constraints', import.meta.url));

/** The lines the adopting guide adds to the repository's .gitignore. */
const CORE_IGNORE = ['node_modules/', '.upstream/'];

/** The layout `init` creates under the spec root. */
const LAYOUT = ['spec/nodes', 'spec/constraints', 'spec/decisions', 'gen'];

/** Options that take a value, of any command (so that a value is never taken for the command). */
const VALUE_OPTIONS = ['--accept-errored', '--out', '--uncaptured', '--regenerated', '--target', '--default'];

const USAGE = 'usage: specgraph [--root <dir>] init --target <name>=<module path> [--target ...] [--default <name>]\n       specgraph [--root <dir>] doctor\n';

/**
 * `init` and `doctor`, when `argv` names one of them; null for every other command (and for
 * --help), which the core's `run` handles.
 */
export function setupCommand(argv: string[], cwd: string): RunResult | null {
  let root = path.resolve(cwd);
  let json = false;
  const pos: string[] = [];
  const targets: string[] = [];
  let def: string | undefined;
  const unknown: string[] = [];
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i] ?? '';
    const [name = '', ...eq] = a.split('=');
    if (a === '-h' || a === '--help') return null;
    if (name === '--root' || VALUE_OPTIONS.includes(name)) {
      const v = eq.length > 0 ? eq.join('=') : argv[++i];
      if (v === undefined) return pos.length === 0 || ['init', 'doctor'].includes(pos[0] ?? '') ? { code: 2, stdout: '', stderr: `${name} needs a value\n${USAGE}` } : null;
      if (name === '--root') root = path.resolve(cwd, v);
      else if (name === '--target') targets.push(v);
      else if (name === '--default') def = v;
      else unknown.push(name);
    } else if (a === '--json') json = true;
    else if (a.startsWith('--')) unknown.push(a);
    else pos.push(a);
  }
  const [cmd, ...args] = pos;
  if (cmd !== 'init' && cmd !== 'doctor') return null;
  if (cmd === 'doctor' && (targets.length > 0 || def !== undefined)) unknown.push(...(targets.length > 0 ? ['--target'] : []), ...(def !== undefined ? ['--default'] : []));
  if (unknown.length > 0) return { code: 2, stdout: '', stderr: `unknown option ${unknown.join(', ')} for '${cmd}'\n${USAGE}` };
  if (args.length > 0) return { code: 2, stdout: '', stderr: `'${cmd}' takes no arguments (got ${args.join(' ')})\n${USAGE}` };
  return cmd === 'init' ? init(root, cwd, targets, def) : doctor(root, cwd, json);
}

// ---------------------------------------------------------------------------
// Helpers

/** How a path is shown: relative to the current directory. */
const shown = (cwd: string, abs: string): string => relTo(cwd, abs) || '.';

function readJson(abs: string): { value: unknown } | { error: string } | null {
  if (!fs.existsSync(abs)) return null;
  try {
    return { value: JSON.parse(fs.readFileSync(abs, 'utf8')) };
  } catch (e) {
    return { error: `not valid JSON (${e instanceof Error ? e.message : String(e)})` };
  }
}

const writeJson = (abs: string, v: unknown): void => fs.writeFileSync(abs, JSON.stringify(v, null, 2) + '\n');

const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);

/** The top of the git repository holding `dir`; null outside one, or without git. */
function repoTop(dir: string): string | null {
  const r = spawnSync('git', ['rev-parse', '--show-toplevel'], { cwd: dir, encoding: 'utf8' });
  return r.error || r.status !== 0 ? null : path.resolve(r.stdout.trim());
}

/** The nearest package.json from `dir` upward, stopping at `stop` (inclusive) or the filesystem root. */
function nearestPackage(dir: string, stop: string | null): string | null {
  let d = path.resolve(dir);
  for (;;) {
    const p = path.join(d, 'package.json');
    if (fs.existsSync(p)) return p;
    const up = path.dirname(d);
    if (d === stop || up === d) return null;
    d = up;
  }
}

/** The constraint files (*.md) of a library directory. */
const libraryFiles = (dir: string): string[] => (fs.existsSync(dir) ? listFiles(dir).filter((f) => f.endsWith('.md') && path.dirname(f) === dir) : []);

/** A target's constraint library, absolute. */
const libraryOf = (t: Target, modulePath: string): string => path.resolve(path.dirname(modulePath), t.constraintLibrary);

/** The target modules spec/config.json names, absolute, by name (only those with a path). */
function modulePaths(root: string, cfg: Record<string, unknown>): Map<string, string> {
  const tv = cfg['targets'];
  const out = new Map<string, string>();
  if (isPlainObject(tv)) for (const [name, p] of Object.entries(tv)) if (typeof p === 'string' && p !== '') out.set(name, path.resolve(root, p));
  return out;
}

const setupContext = (root: string, modulePath: string, cfg: Record<string, unknown>, name: string): SetupContext => ({ root, moduleDir: path.dirname(modulePath), config: cfg[name] });

// ---------------------------------------------------------------------------
// init

function init(root: string, cwd: string, targetArgs: string[], def: string | undefined): RunResult {
  const refuse = (why: string, code = 1): RunResult => ({ code, stdout: '', stderr: `init: ${why}\n` });
  const configAbs = path.join(root, 'spec', 'config.json');
  const existing = readJson(configAbs);
  if (existing !== null && 'error' in existing) return refuse(`${shown(cwd, configAbs)} is ${existing.error}; fix or remove it first`);
  const cfg: Record<string, unknown> = existing !== null && isPlainObject(existing.value) ? { ...existing.value } : {};
  if (existing !== null && !isPlainObject(existing.value)) return refuse(`${shown(cwd, configAbs)} is not a JSON object; fix or remove it first`);
  const had = isPlainObject(cfg['targets']) ? { ...cfg['targets'] } : {};
  if (cfg['targets'] !== undefined && !isPlainObject(cfg['targets'])) return refuse(`${shown(cwd, configAbs)}: 'targets' is not an object; fix it first`);

  const did: string[] = [];
  const kept: string[] = [];
  const notes: string[] = [];

  // The targets asked for, then those the config names already.
  const asked = new Map<string, string>();
  for (const a of targetArgs) {
    const m = /^([^=]+)=(.+)$/.exec(a);
    if (!m) return refuse(`--target takes <name>=<path of the target's module> (got '${a}')\n${USAGE}`, 2);
    const name = m[1] ?? '';
    const abs = path.resolve(cwd, m[2] ?? '');
    if (asked.has(name)) return refuse(`--target names '${name}' twice`, 2);
    const refused = refusedModulePath(m[2] ?? '', abs);
    if (refused !== null) return refuse(`target '${name}': ${refused}`);
    asked.set(name, abs);
  }
  if (asked.size === 0 && Object.keys(had).length === 0) return refuse(`name at least one target\n${USAGE}`, 2);
  const targets = new Map<string, string>(); // name -> spec-root-relative module path, the config's order first
  for (const [name, p] of Object.entries(had)) {
    if (typeof p !== 'string' || p === '') return refuse(`${shown(cwd, configAbs)}: target '${name}' has no module path; fix it first`);
    targets.set(name, p);
  }
  for (const [name, abs] of asked) {
    const rel = relTo(root, abs);
    const prev = targets.get(name);
    if (prev !== undefined && path.resolve(root, prev) !== abs) kept.push(`kept ${shown(cwd, configAbs)}: target '${name}' is ${prev}, not ${rel} (edit the file to change it)`);
    else if (prev === undefined) targets.set(name, rel);
  }
  const loaded = new Map<string, Target>();
  for (const [name, p] of targets) {
    const t = loadTarget(root, name, p);
    if ('errors' in t) return refuse(`target '${name}': ${t.errors.join('; ')}`);
    loaded.set(name, t);
  }
  const named = typeof cfg['defaultTarget'] === 'string' ? cfg['defaultTarget'] : undefined;
  if (def !== undefined && !targets.has(def)) return refuse(`--default names '${def}', which is not a target (${[...targets.keys()].join(', ')})`, 2);
  let defaultTarget = named;
  if (named !== undefined && def !== undefined && def !== named) kept.push(`kept ${shown(cwd, configAbs)}: the default target is '${named}', not '${def}' (edit the file to change it)`);
  if (named === undefined) {
    defaultTarget = def ?? [...targets.keys()][0];
    if (def === undefined && targets.size > 1) notes.push(`the default target is '${defaultTarget}', the first named (--default <name> chooses another)`);
  }

  // The layout.
  for (const d of LAYOUT) {
    const abs = path.join(root, d);
    if (!fs.existsSync(abs)) {
      fs.mkdirSync(abs, { recursive: true });
      did.push(`created ${shown(cwd, abs)}/`);
    }
  }

  // The constraint libraries: the protocol's, then each target's.
  const libraries: string[] = [PROTOCOL_LIBRARY, ...[...loaded].map(([name, t]) => libraryOf(t, path.resolve(root, targets.get(name) ?? '')))];
  for (const lib of libraries) {
    for (const src of libraryFiles(lib)) {
      const dest = path.join(root, 'spec', 'constraints', path.basename(src));
      writeFile(dest, fs.readFileSync(src), `copied ${shown(cwd, src)} to ${shown(cwd, dest)}`, `differs from ${shown(cwd, src)}`);
    }
  }

  // spec/config.json.
  const next: Record<string, unknown> = { ...cfg, targets: Object.fromEntries(targets) };
  if (defaultTarget !== undefined) next['defaultTarget'] = defaultTarget;
  if (existing === null || !same(next, cfg)) {
    writeJson(configAbs, next);
    did.push(`${existing === null ? 'wrote' : 'updated'} ${shown(cwd, configAbs)}: targets ${[...targets].map(([n, p]) => `${n} (${p})`).join(', ')}; default ${defaultTarget ?? '(none)'}`);
  }

  // What each target sets up.
  const ignore = [...CORE_IGNORE];
  for (const [name, t] of loaded) {
    if (t.init === undefined) continue;
    const plan: InitPlan = t.init(setupContext(root, path.resolve(root, targets.get(name) ?? ''), next, name));
    for (const f of plan.files ?? []) {
      const abs = path.resolve(root, f.path);
      writeFile(abs, Buffer.from(f.content), `wrote ${shown(cwd, abs)} (target ${name})`, `differs from what target ${name} writes`);
    }
    for (const j of plan.json ?? []) applyJson(path.resolve(root, j.path), j.fields, j.create ?? {}, `target ${name}`);
    ignore.push(...(plan.ignore ?? []));
    notes.push(...(plan.notes ?? []).map((n) => `${name}: ${n}`));
  }

  // The package script, in the nearest package.json from the current directory.
  const top = repoTop(fs.existsSync(root) ? root : cwd);
  const pkg = nearestPackage(cwd, top);
  if (pkg === null) notes.push('no package.json: run the tool as node <path of workflow>/tools/specgraph.ts --root <spec root> <command>, or create one (npm init -y) and run init again for the "spec" script');
  else {
    const dir = path.dirname(pkg);
    const tool = relTo(dir, TOOL);
    const script = `node ${tool} --root ${relTo(dir, root) || '.'}`;
    const cur = readJson(pkg);
    if (cur === null || 'error' in cur || !isPlainObject(cur.value)) kept.push(`kept ${shown(cwd, pkg)}: it is ${cur !== null && 'error' in cur ? cur.error : 'not a JSON object'}, so init could not add the "spec" script (${script})`);
    else {
      const scripts = isPlainObject(cur.value['scripts']) ? { ...cur.value['scripts'] } : {};
      const had = scripts['spec'];
      if (had !== undefined && had !== script) kept.push(`kept ${shown(cwd, pkg)}: script "spec" is '${String(had)}', not '${script}'`);
      else if (had === undefined) {
        writeJson(pkg, { ...cur.value, scripts: { ...scripts, spec: script } });
        did.push(`added script "spec" to ${shown(cwd, pkg)}: ${script}`);
      }
    }
  }

  // The ignore lines, in the repository's .gitignore (where the package script is, outside a repository).
  const gi = path.join(top ?? (pkg !== null ? path.dirname(pkg) : cwd), '.gitignore');
  const text = fs.existsSync(gi) ? fs.readFileSync(gi, 'utf8') : '';
  const present = new Set(splitLines(text).map((l) => l.trim()));
  const add = [...new Set(ignore)].filter((l) => !present.has(l));
  if (add.length > 0) {
    fs.writeFileSync(gi, text + (text !== '' && !text.endsWith('\n') ? '\n' : '') + add.map((l) => `${l}\n`).join(''));
    did.push(`added to ${shown(cwd, gi)}: ${add.join(' ')}`);
  }

  const out: string[] = [`init: spec root ${shown(cwd, root)}`];
  for (const l of [...did, ...kept]) out.push(`  ${l}`);
  for (const n of notes) out.push(`note: ${n}`);
  out.push(did.length === 0 ? `init: nothing to do: the project is already set up${kept.length > 0 ? ` (${kept.length} kept as they are, above)` : ''}` : `init: ${did.length} ${did.length === 1 ? 'change' : 'changes'}${kept.length > 0 ? `, ${kept.length} kept as they are` : ''}`);
  out.push('');
  const status = run(['--root', root, 'status'], cwd);
  return { code: status.code, stdout: out.join('\n') + '\n' + status.stdout, stderr: status.stderr };

  /** Write `abs` when absent; report it when it exists and differs. */
  function writeFile(abs: string, content: Buffer, done: string, differs: string): void {
    if (!fs.existsSync(abs)) {
      fs.mkdirSync(path.dirname(abs), { recursive: true });
      fs.writeFileSync(abs, content);
      did.push(done);
    } else if (!fs.readFileSync(abs).equals(content)) kept.push(`kept ${shown(cwd, abs)}: it ${differs} (not overwritten)`);
  }

  /**
   * Set top-level fields of the JSON file `abs` (creating it with `create` and them when absent),
   * keeping a field already set to another value.
   */
  function applyJson(abs: string, fields: Record<string, unknown>, create: Record<string, unknown>, by: string): void {
    const cur = readJson(abs);
    if (cur === null) {
      writeJson(abs, { ...create, ...fields });
      did.push(`wrote ${shown(cwd, abs)}: ${Object.entries(fields).map(([k, v]) => `"${k}": ${JSON.stringify(v)}`).join(', ')} (${by})`);
      return;
    }
    if ('error' in cur || !isPlainObject(cur.value)) {
      kept.push(`kept ${shown(cwd, abs)}: it is ${'error' in cur ? cur.error : 'not a JSON object'}, so ${by} could not set ${Object.keys(fields).join(', ')}`);
      return;
    }
    const v = cur.value;
    const set: string[] = [];
    const out = { ...v };
    for (const [k, want] of Object.entries(fields)) {
      if (!(k in v)) {
        out[k] = want;
        set.push(`"${k}": ${JSON.stringify(want)}`);
      } else if (!same(v[k], want)) kept.push(`kept ${shown(cwd, abs)}: "${k}" is ${JSON.stringify(v[k])}, not ${JSON.stringify(want)} as ${by} asks`);
    }
    if (set.length > 0) {
      writeJson(abs, out);
      did.push(`set ${set.join(', ')} in ${shown(cwd, abs)} (${by})`);
    }
  }
}

// ---------------------------------------------------------------------------
// doctor

/** Whether Node `version` (v22.18.0) is at least `min` (22.18). */
export function nodeAtLeast(version: string, min: string): boolean {
  const v = version.replace(/^v/, '').split('.').map(Number);
  const m = min.split('.').map(Number);
  for (let i = 0; i < m.length; i++) {
    const a = v[i] ?? 0;
    const b = m[i] ?? 0;
    if (a !== b) return a > b;
  }
  return true;
}

/** The frontmatter of a spec file; empty when it has none (the graph reports that). */
function frontmatterOf(abs: string): Map<string, string | string[]> {
  return parseFrontmatter(splitLines(fs.readFileSync(abs, 'utf8')), abs, []).fm;
}

function doctor(root: string, cwd: string, json: boolean): RunResult {
  const lines: DoctorLine[] = [];
  const ok = (message: string): void => void lines.push({ status: 'ok', message });
  const fail = (message: string): void => void lines.push({ status: 'fail', message });
  const note = (message: string): void => void lines.push({ status: 'note', message });

  // Node.
  if (nodeAtLeast(process.version, MIN_NODE)) ok(`node ${process.version} (${MIN_NODE} or later)`);
  else fail(`node ${process.version}: the tool needs Node ${MIN_NODE} or later`);

  // git, and the project in a repository.
  const gv = spawnSync('git', ['--version'], { encoding: 'utf8' });
  if (gv.error || gv.status !== 0) fail('git is not on the PATH: the tool needs git (locks, compare, mutate --changed, fetch-upstream)');
  else {
    const top = fs.existsSync(root) ? repoTop(root) : null;
    if (top === null) fail(`${gv.stdout.trim()}; but ${shown(cwd, root)} is not inside a git repository (git init)`);
    else ok(`${gv.stdout.trim()}; ${shown(cwd, root)} is inside the repository at ${shown(cwd, top)}`);
  }

  // spec/config.json and the targets.
  const configAbs = path.join(root, 'spec', 'config.json');
  const raw = readJson(configAbs);
  let cfg: Record<string, unknown> = {};
  let project: ReturnType<typeof loadProjectTargets> | null = null;
  if (raw === null) fail(`no ${shown(cwd, configAbs)}: run init --target <name>=<path of the target's module>`);
  else if ('error' in raw) fail(`${shown(cwd, configAbs)} is ${raw.error}`);
  else if (!isPlainObject(raw.value)) fail(`${shown(cwd, configAbs)} is not a JSON object`);
  else {
    cfg = raw.value;
    project = loadProjectTargets(root);
    if (!project.declared) fail(`${shown(cwd, configAbs)} names no "targets"`);
    for (const e of project.errors) fail(`${shown(cwd, configAbs)}: ${e.message}`);
    if (project.declared && project.errors.length === 0) ok(`${shown(cwd, configAbs)} names ${project.list.map((t) => t.name).join(', ') || 'no target'}; ${project.list.length === 1 ? 'its module loads' : 'each module loads'}`);
  }
  const configured = new Set(modulePaths(root, cfg).keys());
  const loaded = project?.list ?? [];

  // A default target, where a node or a constraint needs one; targets nobody configured.
  const needDefault: string[] = [];
  const unknownTarget: string[] = [];
  for (const [dir, key] of [['nodes', 'target'], ['constraints', 'targets']] as const) {
    for (const abs of listFiles(path.join(root, 'spec', dir)).filter((f) => f.endsWith('.md'))) {
      const v = frontmatterOf(abs).get(key);
      const rel = shown(cwd, abs);
      if (v === undefined) needDefault.push(rel);
      else for (const n of typeof v === 'string' ? [v] : v) if (!configured.has(n)) unknownTarget.push(`${rel} names target '${n}', which spec/config.json does not configure (${[...configured].join(', ') || 'none'}): ${dir === 'constraints' ? 'remove the file, or configure the target' : 'configure the target, or change the node'}`);
    }
  }
  const def = typeof cfg['defaultTarget'] === 'string' ? cfg['defaultTarget'] : null;
  if (def !== null) ok(`default target ${def}`);
  else if (needDefault.length > 0) fail(`no "defaultTarget" in spec/config.json, and ${needDefault.length} ${needDefault.length === 1 ? 'file names' : 'files name'} no target (${needDefault.slice(0, 3).join(', ')}${needDefault.length > 3 ? ', …' : ''})`);
  else if (raw !== null) ok('no default target, and nothing needs one');
  for (const u of unknownTarget) fail(u);

  // Each target's own requirements.
  const mods = modulePaths(root, cfg);
  for (const t of loaded) {
    const mod = mods.get(t.name);
    if (t.doctor === undefined || mod === undefined) continue;
    for (const l of t.doctor(setupContext(root, mod, cfg, t.name))) lines.push({ status: l.status, message: `${t.name}: ${l.message}` });
  }

  // Constraint copies that differ from the libraries.
  const libs = [PROTOCOL_LIBRARY, ...loaded.flatMap((t) => {
    const mod = mods.get(t.name);
    return mod === undefined ? [] : [libraryOf(t, mod)];
  })];
  const library = new Map<string, string>();
  for (const lib of libs) for (const f of libraryFiles(lib)) if (!library.has(path.basename(f))) library.set(path.basename(f), f);
  let matching = 0;
  for (const abs of libraryFiles(path.join(root, 'spec', 'constraints'))) {
    const src = library.get(path.basename(abs));
    if (src === undefined) continue;
    if (fs.readFileSync(abs).equals(fs.readFileSync(src))) matching++;
    else note(`${shown(cwd, abs)} differs from ${shown(cwd, src)} (a narrowed scope, or a copy of another version: read the difference)`);
  }
  if (matching > 0) ok(`${matching} constraint ${matching === 1 ? 'copy matches its library' : 'copies match their libraries'}`);

  const failed = lines.filter((l) => l.status === 'fail').length;
  const notes = lines.filter((l) => l.status === 'note').length;
  if (json) return { code: failed > 0 ? 1 : 0, stdout: JSON.stringify({ root, ok: failed === 0, checks: lines }, null, 2) + '\n', stderr: '' };
  const tag = { ok: 'ok  ', fail: 'FAIL', note: 'note' } as const;
  const out = [`doctor: spec root ${shown(cwd, root)}`, ...lines.map((l) => `${tag[l.status]}  ${l.message}`)];
  out.push(failed > 0 ? `doctor: ${failed} failed${notes > 0 ? `, ${notes} ${notes === 1 ? 'note' : 'notes'}` : ''}` : `doctor: all checks passed${notes > 0 ? ` (${notes} ${notes === 1 ? 'note' : 'notes'})` : ''}`);
  return { code: failed > 0 ? 1 : 0, stdout: out.join('\n') + '\n', stderr: '' };
}
