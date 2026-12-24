// Targets: what a unit is written in and how it is checked; the loader of the targets a project
// uses.
//
// One spec graph drives units of more than one target. Everything else (the lock, status,
// staleness, plan, redfirst, the lock forms, recheck, holes, trace and impact) is the same for
// every target; what differs sits behind the interface of target-api.ts. A target is known by
// the name nodes and constraints use (`target:`, `targets:`), a plain string.
//
// A project names its targets in spec/config.json:
//
//   { "targets": { "<name>": "<module path, relative to the spec root>", ... }, "defaultTarget": "<name>" }
//
// Each module's default export is a TargetFactory; it is loaded synchronously (require of an ES
// module), so loading a project stays synchronous. `defaultTarget` is the target of a node
// without `target:` and of a constraint without `targets:`. A project whose config names no
// targets has none: each of its nodes is then a graph error.

import * as fs from 'node:fs';
import { createRequire } from 'node:module';
import * as path from 'node:path';
import { ID_SRC, type Issue, cmp, isPlainObject, listFiles, parseIdList, relTo, runSupervised, runSupervisedAsync, runSupervisedBatch, sha256, unitFiles } from './specgraph.ts';
import { type Host, TARGET_API, type Target, type TargetFactory } from './target-api.ts';

export type { Target } from './target-api.ts';

/** The targets a project uses. */
export interface ProjectTargets {
  list: readonly Target[];
  /** The target of a node without `target:`; null when the config names no default. */
  defaultTarget: string | null;
  /** The config has a `targets` key. */
  declared: boolean;
  errors: Issue[];
}

/** What the core lends a target. */
export function host(): Host {
  return { runSupervised, runSupervisedAsync, runSupervisedBatch, unitFiles, parseIdList, ID_SOURCE: ID_SRC, sha256, listFiles, relTo, cmp };
}

/** A target from its factory, or the errors that refuse it. */
export function makeTarget(factory: TargetFactory, name: string): Target | { errors: string[] } {
  const t = factory(host(), name);
  if ('errors' in t) return t;
  if (t.api !== TARGET_API) return { errors: [`implements target API ${String(t.api)}, not ${TARGET_API}`] };
  if (t.name !== name) return { errors: [`calls itself '${t.name}', not the name the config gives it`] };
  return t;
}

const requireHere = createRequire(import.meta.url);

/** spec/config.json of the project at `root`, parsed; undefined when absent or not JSON (loadSelective reports that). */
function readConfig(root: string): unknown {
  const abs = path.join(root, 'spec', 'config.json');
  try {
    return fs.existsSync(abs) ? JSON.parse(fs.readFileSync(abs, 'utf8')) : undefined;
  } catch {
    return undefined;
  }
}

/**
 * The targets spec/config.json names, loaded; none when it names none. Errors (a module that is
 * missing, fails to load, exports no factory, implements another API, or claims a command or
 * evidence directory another target has) are graph errors of spec/config.json. JSON syntax
 * errors are loadSelective's to report.
 */
export function loadProjectTargets(root: string): ProjectTargets {
  const file = 'spec/config.json';
  const v = readConfig(root);
  const errors: Issue[] = [];
  const err = (message: string): void => {
    errors.push({ file, line: 0, message });
  };
  const cfg = isPlainObject(v) ? v : {};
  const dv = cfg['defaultTarget'];
  if (dv !== undefined && (typeof dv !== 'string' || dv === '')) err(`'defaultTarget' must be a target name (got ${JSON.stringify(dv)})`);
  const named = typeof dv === 'string' && dv !== '' ? dv : null;
  const tv = cfg['targets'];
  const list: Target[] = [];
  if (tv === undefined) {
    // No targets: each node is a graph error (loadSpec); a default names nothing either.
  } else if (!isPlainObject(tv)) err("'targets' must be an object: { \"<name>\": \"<module path, relative to the spec root>\" }");
  else {
    for (const [name, p] of Object.entries(tv)) {
      const t = loadTarget(root, name, p);
      if ('errors' in t) for (const e of t.errors) err(`target '${name}': ${e}`);
      else list.push(t);
    }
  }
  // Two targets may not claim the same command or evidence directory.
  for (const [what, of] of [['command', (t: Target) => Object.keys(t.commands ?? {})], ['evidence directory', (t: Target) => [...t.evidenceDirs]]] as const) {
    const seen = new Map<string, string>();
    for (const t of list) {
      for (const x of of(t)) {
        const prev = seen.get(x);
        if (prev !== undefined) err(`targets '${prev}' and '${t.name}' both claim the ${what} '${x}'`);
        else seen.set(x, t.name);
      }
    }
  }
  if (named !== null && !list.some((t) => t.name === named)) err(`'defaultTarget' names '${named}', which is not a configured target (${list.map((t) => t.name).join(', ') || 'none'})`);
  return { list, defaultTarget: named, declared: tv !== undefined, errors };
}

/** Why a target module at `modPath` is refused before it is loaded (it is under node_modules); null when it is not. */
export function refusedModulePath(p: string, modPath: string): string | null {
  return modPath.split(path.sep).includes('node_modules') ? `${p} is under node_modules, where Node does not run TypeScript: copy the target directory into the repository, as for workflow/` : null;
}

/**
 * The target `name`, from the module at `p` (relative to the spec root `root`), or why it is
 * refused (the messages of spec/config.json's errors, without the target's name).
 */
export function loadTarget(root: string, name: string, p: unknown): Target | { errors: string[] } {
  const bad = (why: string): { errors: string[] } => ({ errors: [why] });
  if (!/^[a-z][a-z0-9-]*$/.test(name)) return bad('a target name is lowercase letters, digits and hyphens, starting with a letter');
  if (typeof p !== 'string' || p === '') return bad('must be the path of its module, relative to the spec root');
  const modPath = path.resolve(root, p);
  const refused = refusedModulePath(p, modPath);
  if (refused !== null) return bad(refused);
  if (!fs.existsSync(modPath)) return bad(`${p} does not exist`);
  let mod: unknown;
  try {
    mod = requireHere(modPath);
  } catch (e) {
    const code = isPlainObject(e) && typeof e['code'] === 'string' ? e['code'] : '';
    return bad(code === 'ERR_REQUIRE_ASYNC_MODULE' ? `${p} uses top-level await, so it cannot be loaded synchronously` : `${p} failed to load: ${e instanceof Error ? e.message.split('\n')[0] ?? '' : String(e)}`);
  }
  const factory: unknown = isPlainObject(mod) ? mod['default'] : undefined;
  if (typeof factory !== 'function') return bad(`${p} has no default export that makes the target (a TargetFactory of tools/target-api.ts)`);
  // narrow: a module's default export, checked to be a function, called as the interface says
  return makeTarget(factory as TargetFactory, name);
}

/** The evidence directories of a project's targets, by spec root and the text of its config (they are read for every unit file listing). */
const evidenceCache = new Map<string, readonly string[]>();

/** The evidence directories of the targets the project at `root` names (never hashed into a lock). */
export function evidenceDirsOf(root: string): readonly string[] {
  const abs = path.join(root, 'spec', 'config.json');
  let text = '';
  try {
    text = fs.readFileSync(abs, 'utf8');
  } catch {
    text = '';
  }
  const key = `${path.resolve(root)}\0${text}`;
  const hit = evidenceCache.get(key);
  if (hit !== undefined) return hit;
  const dirs = [...new Set(loadProjectTargets(root).list.flatMap((t) => t.evidenceDirs))];
  evidenceCache.set(key, dirs);
  return dirs;
}

/** The project's targets, as its loaded spec records them. */
interface HasTargets {
  targetList: readonly Target[];
  defaultTarget: string | null;
  nodes: ReadonlyMap<string, { target: string }>;
}

/** The project's target called `name`; the default (or first) target for a name no target has (the graph reports it); null when the project has no target. */
export function targetNamed(spec: Omit<HasTargets, 'nodes'>, name: string): Target | null {
  const all = spec.targetList;
  return all.find((t) => t.name === name) ?? all.find((t) => t.name === spec.defaultTarget) ?? all[0] ?? null;
}

/** The target of unit `id`: its node's, or the default target for a unit without a node; null when the project has no target. */
export function targetOf(spec: HasTargets, id: string): Target | null {
  return targetNamed(spec, spec.nodes.get(id)?.target ?? spec.defaultTarget ?? '');
}
