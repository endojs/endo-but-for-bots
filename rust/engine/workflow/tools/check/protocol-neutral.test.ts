// The protocol names no target: the workflow's documents (its top-level markdown files, the
// general briefs and the protocol constraint) do not name an implementation language,
// formalism or the tools of one, outside a labelled illustration. What is specific to a target
// belongs to the target's own documents (`targets/<name>/`). One test per document, so a
// failure names the file.
//
// An illustration is a fenced block whose opening fence is immediately preceded (one blank
// line allowed) by a line reading exactly `Illustration (target \`<name>\`):`, for a target in
// ILLUSTRATION_TARGETS. Allowed anywhere: paths of the tool's own programs (`tools/<name>.ts`,
// `workflow/tools/<name>.ts`, with subdirectories), the reference targets' names in backticks,
// and paths under `targets/`.
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import test from 'node:test';
import { REPO } from './fixture.ts';

/** The targets an illustration may be labelled with. */
const ILLUSTRATION_TARGETS = ['ts', 'tla'];

/**
 * Target vocabulary, as [label, regex source]. Written with one character in a class (or
 * escaped) where the plain word would otherwise trip this file's own check if it were scanned.
 */
const FORBIDDEN: [string, RegExp][] = [
  ['TypeScript', /typescrip[t]/i],
  ['JavaScript', /javascrip[t]/i],
  ['tsc', /(?<![\w-])ts[c](?![\w-])/],
  ['tsconfig', /tsconfi[g]/i],
  ['node --test', /node\s+--tes[t]/],
  ['node:test', /node:tes[t]\b/],
  ['node:assert', /node:asser[t]\b/],
  ['.test.ts', /\.test\.t[s]\b/],
  ['index.ts', /\bindex\.t[s]\b/],
  ['// req:', /\/\/ req(-none)?:/],
  ['\\* req:', /\\\* req(-none)?:/],
  ['TLA+', /\bTL[A]\+/],
  ['TLC', /\bTL[C]\b/],
  ['SANY', /\bSAN[Y]\b/],
  ['Java', /\bJav[a]\b/],
  ['.tla', /\.tl[a]\b/],
  ['.cfg', /\.cf[g]\b/],
];

/** Spans allowed anywhere, removed before the forbidden patterns are matched. */
const ALLOWED: RegExp[] = [
  // the tool's own programs: tools/<name>.ts, workflow/tools/<dir>/<name>.ts
  /(?:\bworkflow\/)?\btools\/(?:[\w.-]+\/)*[\w.-]+\.ts\b/g,
  // paths under targets/ (a reference target's documents, briefs, constraints)
  /(?<![\w-])(?:\.\.\/)*targets\/[^\s`)\]>"']*/g,
  // a reference target's name in backticks
  new RegExp(`\`(?:${ILLUSTRATION_TARGETS.join('|')})\``, 'g'),
];

const LABEL = new RegExp(`^Illustration \\(target \`(?:${ILLUSTRATION_TARGETS.join('|')})\`\\):$`);
const FENCE = /^ {0,3}(`{3,}|~{3,})/;

/** The protocol documents, relative to the workflow directory. */
export function protocolDocuments(wf: string): string[] {
  const md = (dir: string): string[] =>
    fs.existsSync(path.join(wf, dir))
      ? fs
          .readdirSync(path.join(wf, dir), { withFileTypes: true })
          .filter((e) => e.isFile() && e.name.endsWith('.md'))
          .map((e) => (dir === '' ? e.name : `${dir}/${e.name}`))
      : [];
  return [...md(''), ...md('briefs'), ...md('constraints')].sort();
}

/** Findings for one document's text: `<line>: '<match>' (<label>)` for each forbidden term outside an illustration. */
export function findings(text: string): string[] {
  const lines = text.split('\n');
  const out: string[] = [];
  let fence: string | undefined; // the open fence's marker, while inside a block
  let illustration = false;
  lines.forEach((line, i) => {
    const f = FENCE.exec(line);
    if (fence !== undefined) {
      // a closing fence: the same character, at least as long, nothing else on the line
      const m = f?.[1];
      if (m !== undefined && m[0] === fence[0] && m.length >= fence.length && line.trim() === m) {
        fence = undefined;
        illustration = false;
        return;
      }
      if (illustration) return;
    } else if (f?.[1] !== undefined) {
      fence = f[1];
      const prev = lines[i - 1];
      const prev2 = lines[i - 2];
      illustration = (prev !== undefined && LABEL.test(prev)) || (prev !== undefined && prev.trim() === '' && prev2 !== undefined && LABEL.test(prev2));
      if (illustration) return;
    }
    let rest = line;
    for (const a of ALLOWED) rest = rest.replace(a, ' ');
    for (const [label, re] of FORBIDDEN) {
      const m = re.exec(rest);
      if (m) out.push(`${i + 1}: '${m[0]}' (${label})`);
    }
  });
  return out;
}

const docs = protocolDocuments(REPO);

test('protocol documents: the scan finds the workflow documents', () => {
  for (const d of ['README.md', 'briefs/README.md', 'briefs/coordinator.md', 'constraints/traceability.md']) assert.ok(docs.includes(d), d);
});

test('protocol documents: the scanner allows labelled illustrations, tool paths, target names and paths, and nothing else', () => {
  const label = 'Illustration (target `ts`):';
  assert.deepEqual(findings(`${label}\n\n\`\`\`ts\nexport function f(): void {} // in index.ts\n\`\`\`\n`), []);
  assert.deepEqual(findings(`${label}\n\`\`\`\nnode --test\n\`\`\`\n`), []);
  // a fence after two blank lines, or after another line, or with an unlabelled block, is no illustration
  assert.deepEqual(findings(`${label}\n\n\n\`\`\`\nindex.ts\n\`\`\`\n`), ['5: \'index.ts\' (index.ts)']);
  assert.deepEqual(findings(`Illustration (target \`rust\`):\n\`\`\`\nindex.ts\n\`\`\`\n`), ['3: \'index.ts\' (index.ts)']);
  assert.deepEqual(findings('```\nTLA+\n```\nafter the block, tsconfig\n'), ['2: \'TLA+\' (TLA+)', '4: \'tsconfig\' (tsconfig)']);
  // only the labelled block is exempt: text after it is scanned again
  assert.deepEqual(findings(`${label}\n\`\`\`\nTLC\n\`\`\`\nTLC\n`), ['5: \'TLC\' (TLC)']);
  // allowed spans
  assert.deepEqual(findings('Run `node <workflow>/tools/specgraph.ts`; see workflow/tools/check/fixture.ts.\n'), []);
  assert.deepEqual(findings('Targets `ts` and `tla` keep briefs in `../../targets/ts/briefs/index.ts` and targets/tla/briefs/x.tla.\n'), []);
  // forbidden outside: one finding per term per line
  assert.deepEqual(findings('Write TypeScript; cite with // req: X in index.ts, run tsc and node --test on a.test.ts.\n'), [
    "1: 'TypeScript' (TypeScript)",
    "1: 'tsc' (tsc)",
    "1: 'node --test' (node --test)",
    "1: '.test.ts' (.test.ts)",
    "1: 'index.ts' (index.ts)",
    "1: '// req:' (// req:)",
  ]);
  assert.deepEqual(findings('A model.tla with a model.cfg, checked by TLC after SANY, on Java.\n'), [
    "1: 'TLC' (TLC)",
    "1: 'SANY' (SANY)",
    "1: 'Java' (Java)",
    "1: '.tla' (.tla)",
    "1: '.cfg' (.cfg)",
  ]);
  // words that merely contain a forbidden one are not findings
  assert.deepEqual(findings('tscript, etsc, the tsc-like, javabean, configuration, Atla, .tlax\n'), []);
});

for (const doc of docs) {
  test(`protocol documents: ${doc} names no target outside a labelled illustration`, () => {
    assert.deepEqual(findings(fs.readFileSync(path.join(REPO, doc), 'utf8')), []);
  });
}
