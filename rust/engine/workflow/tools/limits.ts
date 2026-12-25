// Size limits: `status` warns about a behaviour node longer than `limits.nodeLines` lines and a
// requirement longer than `limits.requirementChars` characters (spec/config.json, "limits", over
// the defaults below). Warnings only: nothing is refused, and no unit's state depends on them.
//
// The defaults come from the first project built with the workflow: its five nodes ran from
// about 1,040 to about 1,410 lines, and the node limit sits just under the largest, so that only
// that node is flagged; its requirements had a median of about 310 characters, and the
// requirement limit flags the longest 1% (the few that are several rules, or a table, in one
// bullet). WRITING-SPECS.md, section 8, says when to split.

import * as fs from 'node:fs';
import * as path from 'node:path';
import { type Issue, type Spec, isPlainObject, plural, splitLines } from './specgraph.ts';

export interface Limits {
  /** `status` warns about a behaviour node longer than this many lines. */
  nodeLines: number;
  /** `status` warns about a behaviour node's requirement longer than this many characters (its text, whitespace runs counted as one). */
  requirementChars: number;
}

export const DEFAULT_LIMITS: Limits = { nodeLines: 1400, requirementChars: 2000 };

const KEYS = Object.keys(DEFAULT_LIMITS) as (keyof Limits)[];

/** spec/config.json `{ "limits": { ... } }` over the defaults; a malformed value is an error and leaves the default. JSON errors are loadSelective's to report. */
export function loadLimits(root: string, errors: Issue[]): Limits {
  const file = 'spec/config.json';
  const out: Limits = { ...DEFAULT_LIMITS };
  let v: unknown;
  try {
    v = JSON.parse(fs.readFileSync(path.join(root, file), 'utf8'));
  } catch {
    return out;
  }
  const lim = isPlainObject(v) ? v['limits'] : undefined;
  if (lim === undefined) return out;
  if (!isPlainObject(lim)) {
    errors.push({ file, line: 0, message: `'limits' must be an object: { ${KEYS.map((k) => `"${k}": <n>`).join(', ')} }` });
    return out;
  }
  for (const [k, x] of Object.entries(lim)) {
    const key = KEYS.find((y) => y === k);
    if (key === undefined) errors.push({ file, line: 0, message: `limits.${k}: unknown key (expected ${KEYS.join(', ')})` });
    else if (typeof x !== 'number' || !Number.isInteger(x) || x < 1) errors.push({ file, line: 0, message: `limits.${k}: must be an integer >= 1 (got ${JSON.stringify(x)})` });
    else out[key] = x;
  }
  return out;
}

/** The number of lines of a file's text, as a line count tool gives it (a final newline ends the last line, it does not start one). */
export function lineCount(text: string): number {
  const lines = splitLines(text);
  if (lines.length > 0 && lines[lines.length - 1] === '') lines.pop();
  return lines.length;
}

/** status's warnings: each behaviour node past `nodeLines`, each of its requirements past `requirementChars`. */
export function sizeWarnings(spec: Spec): Issue[] {
  const { nodeLines, requirementChars } = spec.limits;
  const out: Issue[] = [];
  for (const n of [...spec.nodes.values()].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0))) {
    let lines = 0;
    try {
      lines = lineCount(fs.readFileSync(path.join(spec.root, n.file), 'utf8'));
    } catch {
      continue;
    }
    if (lines > nodeLines) {
      out.push({ file: n.file, line: 0, message: `size: node ${n.id} is ${plural(lines, 'line')} long (limits.nodeLines: ${nodeLines}); split it where its parts change independently` });
    }
    for (const r of n.requirements) {
      if (r.text.length > requirementChars) {
        out.push({ file: r.file, line: r.line, message: `size: ${r.id} is ${plural(r.text.length, 'character')} long (limits.requirementChars: ${requirementChars}); one checkable statement per requirement: split it` });
      }
    }
  }
  return out;
}
