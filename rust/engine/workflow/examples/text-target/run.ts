// The text target's checker: `node run.ts [<unit dir>] [--with <dir> | --impl <file>]... <check
// file>...`, run from the project root (or a copy of it). Reads the unit's implementation (its
// *.txt files outside check/, citation lines left out; an in-place unit's, each `--impl` file)
// and that of the units it depends on (each `--with` directory, or `--impl` file of an in-place
// one: what the unit's text may use), and runs each check line of the check files, in order; prints `{"results":[{ name, file, ids, outcome, error }]}` on one line and exits 0. A
// `stop` line ends the run: the checks after it report nothing (the target counts them as not
// run).

import * as fs from 'node:fs';
import * as path from 'node:path';

const ID = '[A-Z][A-Z0-9]*(?:-[A-Z0-9]+)+';
const CHECK = new RegExp(`^(${ID}(?:\\s*,\\s*${ID})*)\\s*:\\s*(\\S+)\\s*(.*)$`);

const args = process.argv.slice(2);
const dirs: string[] = args[0] !== undefined && !args[0].startsWith('--') ? [args.shift() ?? ''] : [];
const implFiles: string[] = [];
while (args[0] === '--with' || args[0] === '--impl') {
  (args.shift() === '--with' ? dirs : implFiles).push(args.shift() ?? '');
}
const checkFiles = args;

/** The implementation lines of the unit and of the units it depends on, citation lines left out. */
const implLines: string[] = [];
const walk = (dir: string, top: string): void => {
  if (!fs.existsSync(dir)) return;
  for (const e of fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))) {
    const p = path.join(dir, e.name);
    if (e.isDirectory() && p !== path.join(top, 'check')) walk(p, top);
    else if (e.isFile() && e.name.endsWith('.txt')) {
      for (const l of fs.readFileSync(p, 'utf8').split('\n')) if (!/^\s*req(-none)?:/.test(l)) implLines.push(l);
    }
  }
};
for (const d of dirs) walk(d, d);
for (const f of implFiles) for (const l of fs.readFileSync(f, 'utf8').split('\n')) if (!/^\s*req(-none)?:/.test(l)) implLines.push(l);

type Outcome = 'pass' | 'assertion' | 'errored' | 'skipped';
const results: { name: string; file: string; ids: string[]; outcome: Outcome; error: string }[] = [];
const some = (pred: (l: string) => boolean): boolean => implLines.some(pred);
run: for (const file of checkFiles) {
  for (const raw of fs.readFileSync(file, 'utf8').split('\n')) {
    const t = raw.trim();
    if (t === '' || t.startsWith('#')) continue;
    if (t === 'stop') break run;
    const skip = /^skip\s+(.*)$/.exec(t);
    const m = CHECK.exec(skip ? (skip[1] ?? '') : t);
    const ids = m ? [...new Set((m[1] ?? '').split(/\s*,\s*/))].sort() : [];
    const result = (outcome: Outcome, error = ''): void => {
      results.push({ name: t, file, ids, outcome, error });
    };
    const text = m?.[3] ?? '';
    if (skip) result('skipped');
    else if (!m) result('errored', `malformed check line: ${t}`);
    else if (m[2] === 'contains') result(some((l) => l.includes(text)) ? 'pass' : 'assertion');
    else if (m[2] === 'lacks') result(some((l) => l.includes(text)) ? 'assertion' : 'pass');
    else if (m[2] === 'has') result(some((l) => l.trim() === text) ? 'pass' : 'assertion');
    else if (m[2] === 'agrees') {
      const lines = implLines.map((l) => l.trim()).filter((l) => l.startsWith(text));
      result(lines.length >= 2 && new Set(lines).size === 1 ? 'pass' : 'assertion');
    }
    else result('errored', `unknown verb '${m[2] ?? ''}' (expected contains, lacks, has or agrees)`);
  }
}
process.stdout.write(`${JSON.stringify({ results })}\n`);
