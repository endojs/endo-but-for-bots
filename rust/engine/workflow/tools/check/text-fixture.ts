// Fixture projects of the example text target (workflow/examples/text-target/): the core's
// tests drive the tool through it, so they need no other target.
import * as fs from 'node:fs';
import * as path from 'node:path';
import { ALPHA5_MD, ALPHA_MD, BETA_MD, type Fixture, PROTOCOL_CONSTRAINTS, REPO, constraintLibraryOf, emptyProject } from './fixture.ts';

/** The text target's module and its constraint library. */
export const TEXT_TARGET = path.join(REPO, 'examples', 'text-target', 'target.ts');
export const TEXT_CONSTRAINTS = constraintLibraryOf(TEXT_TARGET, 'text');

const SECTIONS = `## Vectors
- see checks

## Decisions
None.

## Open questions
None.
`;

export const TEXT_ALPHA_MD = `---
id: alpha
kind: behaviour
depends: []   # leaf
upstream: [none]
---
# Alpha

Adds numbers.

## Contract
\`add(a, b)\` returns a number and never fails.

## Requirements
- **ALPHA-ADD-1** \`add(a, b)\` returns the sum of a and b.
- **ALPHA-ADD-2** \`add\` is commutative
  for all finite inputs.

${SECTIONS}`;

export const TEXT_BETA_MD = `---
id: beta
kind: behaviour
depends: [alpha]
upstream: []
---
# Beta

Doubles numbers using alpha.

## Contract
\`double(x)\` returns a number.

## Requirements
- **BETA-DBL-1** \`double(x)\` returns \`add(x, x)\`.

${SECTIONS}`;

/**
 * The units of the shared fixture graph (ALPHA_MD, BETA_MD of fixture.ts) as text: alpha's
 * add.txt cites both of its requirements, its checks cite them and TXT-1; beta cites its one.
 */
export const TEXT_GOOD_FILES: Record<string, string> = {
  'spec/nodes/alpha.md': ALPHA_MD,
  'spec/nodes/beta.md': BETA_MD,
  'gen/alpha/main.txt': `add and Pair, from add.txt and types.txt
`,
  'gen/alpha/types.txt': `Pair is two numbers
`,
  'gen/alpha/add.txt': `req: ALPHA-ADD-1, ALPHA-ADD-2
add returns a + b
`,
  'gen/alpha/check/add.checks': `ALPHA-ADD-1: contains a + b
ALPHA-ADD-2: contains a + b
TXT-1: lacks TODO
`,
  'gen/beta/main.txt': `uses add of alpha

req: BETA-DBL-1
double returns add(x, x)
`,
  'gen/beta/check/double.checks': `BETA-DBL-1, TXT-1: contains add(x, x)
`,
};

/** The five-requirement alpha of fixture.ts (ALPHA5_MD) as text, over TEXT_GOOD_FILES. */
export const TEXT_ALPHA5_FILES: Record<string, string> = {
  'spec/nodes/alpha.md': ALPHA5_MD,
  'gen/alpha/main.txt': `add, neg and mul, from add.txt, neg.txt and mul.txt
`,
  'gen/alpha/neg.txt': `req: ALPHA-NEG-1
neg returns -x
`,
  'gen/alpha/mul.txt': `req: ALPHA-MUL-1, ALPHA-MUL-2
mul returns a * b
`,
  'gen/alpha/check/more.checks': `ALPHA-NEG-1: contains -x
ALPHA-MUL-1: contains a * b
ALPHA-MUL-2: contains a * b
`,
};

/** The end-to-end test's graph: prose contracts. */
export const TEXT_E2E_FILES: Record<string, string> = {
  'spec/nodes/alpha.md': TEXT_ALPHA_MD,
  'spec/nodes/beta.md': TEXT_BETA_MD,
  'gen/alpha/main.txt': `req: ALPHA-ADD-1
add returns the sum of a and b
req: ALPHA-ADD-2
add is commutative
`,
  'gen/alpha/check/add.checks': `ALPHA-ADD-1: contains the sum of a and b
ALPHA-ADD-2: contains commutative
`,
  'gen/beta/main.txt': `req: BETA-DBL-1
double returns add(x, x)
`,
  'gen/beta/check/double.checks': `BETA-DBL-1: contains add(x, x)
`,
};

/** The spec/config.json of a project that uses the text target (by its absolute path) under each name given; the first is the default. */
export function textConfig(names: string[] = ['text'], extra: Record<string, unknown> = {}): string {
  return JSON.stringify({ targets: Object.fromEntries(names.map((n) => [n, TEXT_TARGET])), defaultTarget: names[0], ...extra }, null, 2) + '\n';
}

/**
 * A fixture project of the text target: spec/config.json naming it as `text` (the default), the
 * protocol's and the text target's constraint libraries in spec/constraints/, and `files` over
 * TEXT_GOOD_FILES (only `files` when `bare`).
 */
export function makeTextFixture(files: Record<string, string> = {}, opts: { bare?: boolean } = {}): Fixture {
  const f = emptyProject();
  for (const lib of [PROTOCOL_CONSTRAINTS, TEXT_CONSTRAINTS]) fs.cpSync(lib, path.join(f.root, 'spec', 'constraints'), { recursive: true });
  f.write('spec/config.json', textConfig());
  for (const [rel, content] of Object.entries(opts.bare === true ? files : { ...TEXT_GOOD_FILES, ...files })) f.write(rel, content);
  return f;
}
