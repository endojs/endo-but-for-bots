// @ts-check

// Offline authoring aid for the pinned class inventory. Run with Node 22.23.4,
// the version used to derive the inventory. Acorn only inspects the source.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { runInThisContext } from 'node:vm';

const [corpus, reportPath, mode] = process.argv.slice(2);
if (!corpus || !reportPath || (mode !== undefined && mode !== '--deferred')) {
  throw Error(
    'Pass the pinned corpus, its --inventory report, and optionally --deferred',
  );
}

const acornPath = 'internal/deps/acorn/acorn/dist/acorn';
// @ts-expect-error Node's bundled source registry is outside its public types.
const acornSource = process.binding('natives')[acornPath];
const acorn = {};
runInThisContext(`(function (exports, module) {${acornSource}\n})`)(acorn, {
  exports: acorn,
});

/** @typedef {{ path: string, variant: string, outcome: string, includes: string[], features: string[], negative?: { phase: string } }} Case */
/** @typedef {{ type?: string, [key: string]: any }} AstNode */

/** @param {unknown} node @param {Set<string>} facts */
const inspect = (node, facts) => {
  if (node === null || typeof node !== 'object') return;
  const ast = /** @type {AstNode} */ (node);
  switch (ast.type) {
    case 'ClassDeclaration':
    case 'ClassExpression':
      facts.add('class');
      if (ast.superClass) facts.add('derived');
      break;
    case 'PrivateIdentifier':
      facts.add('private');
      break;
    case 'PropertyDefinition':
      facts.add('field');
      break;
    case 'StaticBlock':
      facts.add('static-block');
      break;
    case 'MetaProperty':
      if (ast.meta.name === 'new') facts.add('new-target');
      break;
    case 'CallExpression':
    case 'NewExpression':
      if (
        ['eval', 'Function', 'AsyncFunction', 'GeneratorFunction'].includes(
          ast.callee.name,
        )
      ) {
        facts.add('runtime-compilation');
      }
      break;
    case 'FunctionDeclaration':
    case 'FunctionExpression':
      if (ast.async && ast.generator) facts.add('async-generator');
      break;
    default:
      break;
  }
  for (const child of Object.values(ast)) inspect(child, facts);
};

/** @param {string} path */
const isCompanion = path => {
  const namespace =
    /^(?:test\/language\/|test\/built-ins\/Function\/|test\/staging\/sm\/class\/)/u.test(
      path,
    ) || path === 'test/staging/sm/destructuring/array-default-class.js';
  return (
    namespace &&
    /class|\/super\/[^/]*-cls-|^test\/language\/(?:arguments-object\/cls-|global-code\/)|\/optional-chaining\/call-expression-super-no-base\.js$/iu.test(
      path,
    )
  );
};

/** @param {Case} entry @param {string} body @param {Set<string>} reasons */
const classifyInvalid = ({ path, features }, body, reasons) => {
  if (/\bclass\s+(?:\w+\s+)?extends\b/u.test(body)) reasons.add('derived');
  const file = path.slice(path.lastIndexOf('/') + 1);
  if (/#[$\w]|private/u.test(file) || /#[$\w]/u.test(body))
    reasons.add('private');
  if (/static\s*\{/u.test(body)) reasons.add('static-block');
  const field =
    features.includes('class-fields-public') ||
    /\/elements\/(?:fields-|.*-init-err-|.*-field-no-asi-|.*grammar-field-)/u.test(
      path,
    );
  if (field && !reasons.has('private')) reasons.add('field');
  // These forbidden constructor and prototype spellings have an independent
  // class early error even though their tokens resemble an async generator.
  const special =
    /grammar-(?:special-meth-ctor-async-gen|static-async-gen-meth-prototype)/u.test(
      path,
    );
  if (/\basync\s+(?:function\s*)?\*/u.test(body) && !special)
    reasons.add('async-generator');
  if (body.includes('@') && path.includes('/decorator/'))
    reasons.add('decorator');
  if (body.includes('new.target')) reasons.add('new-target');
};

const report = JSON.parse(readFileSync(reportPath, 'utf8'));
if (
  report.corpusRevision !== '380d42b73e4b386bdd4364655ca130b03c3ba735' ||
  report.corpusTreeSha256 !==
    '2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0' ||
  report.adapter !== null
) {
  throw Error(
    'Expected the pinned corpus and the selector inventory without an engine',
  );
}

const deferred = mode === '--deferred';
const rows = [];
for (const entry of /** @type {Case[]} */ (report.cases)) {
  const { path, variant, outcome, includes, negative } = entry;
  if (variant !== 'strict' || outcome !== 'unexecuted') continue;
  const classRoot =
    /^test\/language\/(?:expressions|statements)\/class\//u.test(path);
  if (!classRoot && !isCompanion(path)) continue;
  const source = readFileSync(join(corpus, path), 'utf8');
  if (!/\bclass\b/u.test(source)) continue;
  const body = source.split('---*/').at(-1) ?? '';
  const facts = new Set();
  try {
    inspect(
      acorn.parse(`"use strict";\n${source}`, {
        ecmaVersion: 2025,
        allowHashBang: true,
      }),
      facts,
    );
  } catch {
    facts.add('invalid');
  }
  if (
    !classRoot &&
    !facts.has('class') &&
    !(facts.has('invalid') && /\bclass\s*(?:[$\w]+\s*)?\{/u.test(body))
  ) {
    continue;
  }

  const reasons = new Set(facts);
  reasons.delete('class');
  reasons.delete('invalid');
  const uncommented = body.replace(/\/\*[\s\S]*?\*\/|\/\/[^\n]*/gu, '');
  if (facts.has('invalid')) classifyInvalid(entry, uncommented, reasons);
  if (reasons.has('runtime-compilation') && /(?<![$\w])#\w+/u.test(body))
    reasons.add('private');
  if (uncommented.includes('$262.evalScript'))
    reasons.add('multi-script-fixture');
  if (path === 'test/staging/sm/class/parenExprToString.js')
    reasons.add('source-text-policy');

  if (deferred !== reasons.size > 0) continue;
  const classification = deferred
    ? [...reasons].sort().join(',')
    : (negative?.phase ?? 'evaluate');
  rows.push(
    [`${path}#${variant}`, classification, includes.join(',') || '-'].join(
      '\t',
    ),
  );
}

const heading = deferred ? 'dependencies' : 'phase';
process.stdout.write(
  `case_id\t${heading}\tincludes\n${rows.sort().join('\n')}\n`,
);
