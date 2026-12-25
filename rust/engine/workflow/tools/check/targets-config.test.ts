// The targets a project names in spec/config.json ("targets", "defaultTarget"): loaded from
// their modules, used for nodes and constraints, and refused when they cannot be; and the
// errors of a project that names none.
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import test from 'node:test';
import { loadSpec } from '../specgraph.ts';
import type { Fixture } from './fixture.ts';
import { TEXT_TARGET, makeTextFixture } from './text-fixture.ts';

const errorsOf = (f: Fixture): string[] => loadSpec(f.root).errors.map((e) => `${e.file}: ${e.message}`);
/** The text target's module path relative to the fixture's spec root, as a project writes it. */
const rel = (f: Fixture): string => path.relative(f.root, TEXT_TARGET).split(path.sep).join('/');
const config = (f: Fixture, v: unknown): void => f.write('spec/config.json', JSON.stringify(v));
/** A target module of the test's own, which claims a command and an evidence directory. */
const CLAIMING = "export default (_host: unknown, name: string) => ({ api: 1, name, evidenceDirs: ['ev'], commands: { hello: { usage: '  hello', async: false, run: () => ({ code: 0, stdout: '', stderr: '' }) } } });\n";

function withFixture(fn: (f: Fixture) => void): void {
  const f = makeTextFixture();
  try {
    fn(f);
  } finally {
    f.cleanup();
  }
}

test('targets config: the named modules are the targets, by a path relative to the spec root; the project checks', () => {
  withFixture((f) => {
    const before = f.run('--json', 'status').stdout;
    config(f, { targets: { text: rel(f) }, defaultTarget: 'text' });
    const spec = loadSpec(f.root);
    assert.deepEqual(spec.errors, []);
    assert.deepEqual([spec.targetList.map((t) => t.name), spec.defaultTarget], [['text'], 'text']);
    assert.equal(f.run('--json', 'status').stdout, before);
    const r = f.run('check', '--allow-unlocked-changes');
    assert.equal(r.code, 0, r.stdout);
  });
});

test('targets config: only the named targets exist; a node or constraint without one needs defaultTarget', () => {
  withFixture((f) => {
    config(f, { targets: { text: rel(f) }, defaultTarget: 'text' });
    f.edit('spec/nodes/alpha.md', 'depends: []', 'depends: []\ntarget: tla');
    assert.ok(errorsOf(f).includes('spec/nodes/alpha.md: \'target\' must be one of text (got "tla")'), errorsOf(f).join('\n'));
    f.edit('spec/nodes/alpha.md', 'depends: []\ntarget: tla', 'depends: []');
    config(f, { targets: { text: rel(f) } });
    const e = errorsOf(f);
    assert.ok(e.includes('spec/nodes/alpha.md: no \'target\', and spec/config.json names no "defaultTarget"'), e.join('\n'));
    assert.ok(e.some((x) => /^spec\/constraints\/traceability\.md: no 'targets', and spec\/config\.json names no "defaultTarget"$/.test(x)), e.join('\n'));
  });
});

test('targets config: modules that cannot be targets are refused, naming the path and the cause', () => {
  withFixture((f) => {
    f.write('tgt/none.ts', 'export const x = 1;\n');
    f.write('tgt/api.ts', 'export default (_host: unknown, name: string) => ({ api: 99, name });\n');
    f.write('tgt/awaits.ts', 'await Promise.resolve();\nexport default () => ({});\n');
    fs.mkdirSync(path.join(f.root, 'node_modules', 'x'), { recursive: true });
    config(f, { targets: { text: rel(f), gone: 'tgt/gone.ts', none: 'tgt/none.ts', api: 'tgt/api.ts', awaits: 'tgt/awaits.ts', npm: 'node_modules/x/t.ts', Bad: 'x.ts' }, defaultTarget: 'text' });
    const e = errorsOf(f);
    for (const want of [
      "spec/config.json: target 'gone': tgt/gone.ts does not exist",
      "spec/config.json: target 'none': tgt/none.ts has no default export that makes the target (a TargetFactory of tools/target-api.ts)",
      "spec/config.json: target 'api': implements target API 99, not 1",
      "spec/config.json: target 'awaits': tgt/awaits.ts uses top-level await, so it cannot be loaded synchronously",
      "spec/config.json: target 'npm': node_modules/x/t.ts is under node_modules, where Node does not run TypeScript: copy the target directory into the repository, as for workflow/",
      "spec/config.json: target 'Bad': a target name is lowercase letters, digits and hyphens, starting with a letter",
    ]) assert.ok(e.includes(want), `${want}\n--- got:\n${e.join('\n')}`);
  });
});

test('targets config: two targets may not claim one command or evidence directory; defaultTarget names one of them', () => {
  withFixture((f) => {
    f.write('tgt/claims.ts', CLAIMING);
    config(f, { targets: { a: 'tgt/claims.ts', b: 'tgt/claims.ts', text: rel(f) }, defaultTarget: 'c' });
    const e = errorsOf(f);
    assert.ok(e.includes("spec/config.json: targets 'a' and 'b' both claim the command 'hello'"), e.join('\n'));
    assert.ok(e.includes("spec/config.json: targets 'a' and 'b' both claim the evidence directory 'ev'"), e.join('\n'));
    assert.ok(e.includes("spec/config.json: 'defaultTarget' names 'c', which is not a configured target (a, b, text)"), e.join('\n'));
  });
});

test('targets config: the keys a config may hold, with and without "targets"', () => {
  withFixture((f) => {
    config(f, { other: 1 });
    assert.ok(errorsOf(f).includes("spec/config.json: unknown key 'other' (expected selective, limits, targets, defaultTarget)"));
    config(f, { targets: { text: rel(f) }, defaultTarget: 'text', other: 1 });
    assert.deepEqual(errorsOf(f), ["spec/config.json: unknown key 'other' (expected selective, limits, targets, defaultTarget)"]);
  });
});

test('targets config: a project that names no targets has none: each node is an error, and the commands that read units refuse', () => {
  withFixture((f) => {
    f.rm('spec/config.json');
    assert.deepEqual(errorsOf(f), ['spec/nodes/alpha.md: no target is configured (spec/config.json "targets")', 'spec/nodes/beta.md: no target is configured (spec/config.json "targets")']);
    config(f, { defaultTarget: 'text' });
    assert.deepEqual(errorsOf(f), [
      'spec/nodes/alpha.md: no target named \'text\' is configured (spec/config.json "targets")',
      'spec/nodes/beta.md: no target named \'text\' is configured (spec/config.json "targets")',
      "spec/config.json: 'defaultTarget' names 'text', which is not a configured target (none)",
    ]);
    const s = f.run('status');
    assert.equal(s.code, 1);
    assert.match(s.stdout, /graph invalid: 3 error\(s\)/);
    for (const cmd of [['check'], ['lock', 'alpha'], ['plan', 'alpha'], ['trace', 'ALPHA-ADD-1']]) {
      const r = f.run(...cmd);
      assert.equal(r.code, 1, cmd.join(' '));
      assert.match(r.stderr, new RegExp(`^${cmd[0] ?? ''}: no target is configured: spec/config.json names none in "targets" \\(each a name and the path of its module, relative to the spec root\\)$`, 'm'));
    }
    // the usage lists the core's commands alone
    assert.doesNotMatch(f.run('--help').stdout, /hello/);
    f.write('tgt/claims.ts', CLAIMING);
    config(f, { targets: { text: rel(f), x: 'tgt/claims.ts' }, defaultTarget: 'text' });
    assert.match(f.run('--help').stdout, /\n {2}hello$/m);
  });
});
