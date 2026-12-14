// The core names and imports no target:
//   1. the core (workflow/tools/*.ts) imports only node: built-ins and other core modules at run
//      time, never the `typescript` package, and no string literal or identifier in it names a
//      target or a target's tools;
//   2. the core runs without the `typescript` package: `status` on a text-target project with
//      a loader hook that refuses it;
//   3. example targets import the core only as types and get runtime services through `host`.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import * as fs from 'node:fs';
import * as path from 'node:path';
import test from 'node:test';
import ts from 'typescript';
import { REPO } from './fixture.ts';
import { makeTextFixture } from './text-fixture.ts';

const TOOLS = path.join(REPO, 'tools');

/** The core's modules: the .ts files directly in workflow/tools/. */
const coreFiles = (): string[] => fs.readdirSync(TOOLS).filter((f) => f.endsWith('.ts')).sort().map((f) => path.join(TOOLS, f));

/** Words of an identifier (camelCase, PascalCase, snake_case and SCREAMING_CASE split), lowercased. */
const words = (id: string): string[] => id.replace(/([a-z0-9])([A-Z])/g, '$1 $2').replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2').split(/[\s_$]+/).filter((w) => w !== '').map((w) => w.toLowerCase());

/** Identifier words that name a target or its tools. */
const NAMED_WORDS = new Set(['ts', 'tla', 'tlc', 'sany', 'tsc', 'tsconfig', 'java', 'typescript']);
/** Text in a string literal that names a target or its tools. */
const NAMED_TEXT: RegExp[] = [/^ts$/, /^tla$/, /\btla\b/i, /\bTLC\b/, /\bSANY\b/, /\btsc\b/, /tsconfig/, /\.test\.ts\b/, /\bindex\.ts\b/, /--test\b/, /AssertionError/, /ERR_ASSERTION/, /\bjava\b/i, / \.ts\b/, /\bcheck\/\w+\.ts\b/];

/** Where the loader refuses an npm directory, the in-place walk skips it, or init ignores it. */
const NODE_MODULES_OK = new Set(['targets.ts', 'init.ts', 'inplace.ts']);

/** What a file of the core names: `<file>:<line>: <what>`. */
function namings(file: string): string[] {
  const text = fs.readFileSync(file, 'utf8');
  const sf = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const base = path.basename(file);
  const out: string[] = [];
  const at = (n: ts.Node): string => `${base}:${sf.getLineAndCharacterOfPosition(n.getStart(sf)).line + 1}`;
  const visit = (n: ts.Node): void => {
    if (ts.isImportDeclaration(n) || ts.isExportDeclaration(n)) return; // module specifiers: the import scan's
    if (ts.isIdentifier(n) || ts.isPrivateIdentifier(n)) {
      const hit = words(n.text).find((w) => NAMED_WORDS.has(w));
      if (hit !== undefined) out.push(`${at(n)}: identifier ${n.text}`);
    } else if (ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n) || ts.isTemplateHead(n) || ts.isTemplateMiddle(n) || ts.isTemplateTail(n) || ts.isRegularExpressionLiteral(n)) {
      const s = ts.isRegularExpressionLiteral(n) ? n.text.replaceAll('\\', '') : n.text;
      if (ts.isCallExpression(n.parent) && n.parent.expression.kind === ts.SyntaxKind.ImportKeyword) return;
      const hit = NAMED_TEXT.find((re) => re.test(s)) ?? (s === '.ts' ? /\.ts/ : undefined);
      if (hit !== undefined) out.push(`${at(n)}: ${ts.isRegularExpressionLiteral(n) ? 'regex' : 'string'} ${JSON.stringify(s.length > 60 ? `${s.slice(0, 57)}...` : s)}`);
      if (s.includes('node_modules') && !NODE_MODULES_OK.has(base)) out.push(`${at(n)}: string names node_modules`);
    }
    ts.forEachChild(n, visit);
  };
  visit(sf);
  return out;
}

/** A module's imports and re-exports: specifier, whether only types, line. */
function importsOf(file: string): { spec: string; typeOnly: boolean; line: number }[] {
  const text = fs.readFileSync(file, 'utf8');
  const sf = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const out: { spec: string; typeOnly: boolean; line: number }[] = [];
  const line = (n: ts.Node): number => sf.getLineAndCharacterOfPosition(n.getStart(sf)).line + 1;
  const visit = (n: ts.Node): void => {
    if ((ts.isImportDeclaration(n) || ts.isExportDeclaration(n)) && n.moduleSpecifier !== undefined && ts.isStringLiteral(n.moduleSpecifier)) {
      const clause = ts.isImportDeclaration(n) ? n.importClause : undefined;
      const typeOnly = ts.isImportDeclaration(n)
        ? clause !== undefined && (clause.isTypeOnly || (clause.name === undefined && clause.namedBindings !== undefined && ts.isNamedImports(clause.namedBindings) && clause.namedBindings.elements.length > 0 && clause.namedBindings.elements.every((e) => e.isTypeOnly)))
        : n.isTypeOnly || (n.exportClause !== undefined && ts.isNamedExports(n.exportClause) && n.exportClause.elements.every((e) => e.isTypeOnly));
      out.push({ spec: n.moduleSpecifier.text, typeOnly, line: line(n) });
    } else if (ts.isCallExpression(n) && n.expression.kind === ts.SyntaxKind.ImportKeyword) {
      const a = n.arguments[0];
      out.push({ spec: a !== undefined && ts.isStringLiteral(a) ? a.text : '(computed)', typeOnly: false, line: line(n) });
    }
    ts.forEachChild(n, visit);
  };
  visit(sf);
  return out;
}

test('separation: the core imports only node: built-ins and core modules at run time', () => {
  const core = new Set(coreFiles());
  const findings: string[] = [];
  for (const file of core) {
    for (const i of importsOf(file)) {
      if (i.spec.startsWith('node:')) continue;
      const resolved = i.spec.startsWith('.') ? path.resolve(path.dirname(file), i.spec) : null;
      if (resolved !== null && core.has(resolved)) continue;
      if (i.typeOnly && resolved !== null && core.has(resolved)) continue;
      findings.push(`${path.basename(file)}:${i.line}: ${i.typeOnly ? 'type ' : ''}import of '${i.spec}'`);
    }
  }
  assert.deepEqual(findings, []);
});

test('separation: no string literal or identifier of the core names a target or its tools', () => {
  const findings = coreFiles().flatMap(namings);
  assert.deepEqual(findings, []);
});

test('separation: the core runs without the typescript package', () => {
  const f = makeTextFixture();
  try {
    const hook = path.join(f.root, 'no-typescript.mjs');
    fs.writeFileSync(
      hook,
      [
        "import { registerHooks } from 'node:module';",
        'registerHooks({ resolve(specifier, context, next) {',
        "  if (specifier === 'typescript' || specifier.startsWith('typescript/')) throw new Error('the core imported typescript');",
        '  return next(specifier, context);',
        '} });',
        '',
      ].join('\n'),
    );
    const r = spawnSync(process.execPath, ['--import', hook, path.join(TOOLS, 'specgraph.ts'), '--root', f.root, 'status'], { encoding: 'utf8' });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /alpha {2}missing/);
    const c = spawnSync(process.execPath, ['--import', hook, path.join(TOOLS, 'specgraph.ts'), '--root', f.root, 'check'], { encoding: 'utf8' });
    assert.equal(c.status, 0, c.stdout + c.stderr);
  } finally {
    f.cleanup();
  }
});

/** Example target modules, excluding checks. */
function targetFiles(): string[] {
  const out: string[] = [];
  const walk = (d: string): void => {
    for (const e of fs.readdirSync(d, { withFileTypes: true }).sort((a, b) => (a.name < b.name ? -1 : 1))) {
      if (e.name === 'node_modules' || e.name === 'check' || e.name.startsWith('.')) continue;
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (e.isFile() && e.name.endsWith('.ts')) out.push(p);
    }
  };
  walk(path.join(REPO, 'examples'));
  return out;
}

test('separation: a target imports the core only as types', () => {
  const files = targetFiles();
  assert.ok(files.some((f) => f.endsWith(path.join('text-target', 'target.ts'))), 'expected to scan the example text target');
  const findings: string[] = [];
  for (const file of files) {
    for (const i of importsOf(file)) {
      if (!i.spec.startsWith('.')) continue;
      const resolved = path.resolve(path.dirname(file), i.spec);
      const inCore = resolved.startsWith(TOOLS + path.sep);
      if (inCore && !(i.typeOnly && path.basename(resolved) === 'target-api.ts')) findings.push(`${path.relative(path.join(REPO, '..'), file)}:${i.line}: ${i.typeOnly ? 'type ' : ''}import of '${i.spec}'`);
    }
  }
  assert.deepEqual(findings, []);
});
