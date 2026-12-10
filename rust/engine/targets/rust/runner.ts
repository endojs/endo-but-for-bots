import { spawnSync } from 'node:child_process';
import { appendFileSync, readFileSync } from 'node:fs';
import { basename, resolve } from 'node:path';

import { manifestMatches, unitId } from './profile.ts';

const [mode, compiler, groupsJson = '[]', dependenciesJson = '[]'] = process.argv.slice(2);
const groups: { path: string; names: string[] }[] = JSON.parse(groupsJson);
const dependencies: string[] = JSON.parse(dependenciesJson);
const env = { ...process.env };
for (const key of Object.keys(env)) {
  if (/^(?:CARGO_|RUST)/.test(key)) delete env[key];
}

function invoke(command: string, args: string[]) {
  const run = spawnSync(command, args, { encoding: 'utf8', env, maxBuffer: 16 * 1024 * 1024 });
  if (run.error || run.signal) throw Error(run.error?.message ?? `${command} terminated by ${run.signal}`);
  return run;
}

function cargo(args: string[], lockMode = '--frozen') {
  const run = invoke('rustup', ['run', compiler!, 'cargo', ...args, lockMode]);
  if (run.status !== 0) throw Error((run.stderr || run.stdout).trim());
  return run.stdout;
}

function test(executable: string, name: string, qualifiedName: string) {
  const run = invoke(executable, ['--exact', name, '--test-threads', '1']);
  const lines = run.stdout.split(/\r?\n/);
  if (run.status === 0 && lines.includes(`test ${name} ... ok`) &&
      lines.some(line => /^test result: ok\. 1 passed; 0 failed; 0 ignored;/.test(line))) {
    return { name: qualifiedName, outcome: 'pass', error: '' };
  }
  if (run.status === 101 && lines.includes(`test ${name} ... FAILED`) &&
      lines.includes(`---- ${name} stdout ----`) && lines.includes('Error: "specgraph assertion"') &&
      lines.some(line => /^test result: FAILED\. 0 passed; 1 failed; 0 ignored;/.test(line)) &&
      !lines.some(line => line.includes(' panicked at '))) {
    return { name: qualifiedName, outcome: 'assertion', error: '' };
  }
  return { name: qualifiedName, outcome: 'errored', error: (run.stderr.trim() || lines.find(line => line.startsWith('Error: ')) ||
    `test ${name} did not report one completed verdict`).split('\n')[0]!.slice(0, 200) };
}

function validateClosure() {
  const root = basename(process.cwd());
  const allowed = new Set([root, ...dependencies]);
  const visited = new Set<string>();
  function visit(id: string) {
    if (!unitId.test(id) || !allowed.has(id)) throw Error(`unmounted Rust dependency ${id}`);
    if (visited.has(id)) return;
    visited.add(id);
    const path = id === root ? 'Cargo.toml' : `../${id}/Cargo.toml`;
    const observed = readFileSync(path, 'utf8');
    const direct = [...observed.matchAll(/^ironhorse-([a-z][a-z0-9-]*) = \{ path = "\.\.\/\1" \}$/gm)]
      .map(match => match[1]!);
    if (!manifestMatches(observed, id, [...new Set(direct)])) {
      throw Error(`${id} uses noncanonical generated Cargo metadata`);
    }
    direct.forEach(visit);
  }
  visit(root);
  if (visited.size !== allowed.size) throw Error('Cargo path dependencies differ from the mounted graph closure');
}

function runChecks() {
  if (groups.length === 0) throw Error('no Rust check files');
  const targets = groups.map(({ path, names }) => {
    if (path !== 'check/checks.rs' && !/^check\/adv-[a-z0-9][a-z0-9_-]*\.rs$/.test(path)) throw Error(`invalid test target path ${path}`);
    if (names.length === 0 || new Set(names).size !== names.length) throw Error(`missing or duplicate test names in ${path}`);
    const name = basename(path, '.rs');
    if (name !== 'checks') appendFileSync('Cargo.toml', `\n[[test]]\nname = "${name}"\npath = "${path}"\n`);
    return { name, path, names };
  });
  const wide = targets.filter(target => target.name.startsWith('adv-wide-'));
  const executables = compileTests(targets.filter(target => !target.name.startsWith('adv-wide-')), false);
  if (wide.length > 0) {
    appendFileSync('Cargo.toml', [
      '',
      '[profile.specgraph-wide]',
      'inherits = "dev"',
      'opt-level = 2',
      'debug-assertions = false',
      'overflow-checks = true',
      '',
    ].join('\n'));
    for (const [name, executable] of compileTests(wide, true)) executables.set(name, executable);
  }
  return targets.flatMap(target => target.names.map(name =>
    test(executables.get(target.name)!, name, target.name === 'checks' ? name : `${target.name}::${name}`)));
}

type TestTarget = { name: string; path: string; names: string[] };

function compileTests(targets: TestTarget[], wide: boolean): Map<string, string> {
  if (targets.length === 0) return new Map();
  const profile = wide ? ['--profile', 'specgraph-wide'] : [];
  const output = cargo(['test', ...profile, ...targets.flatMap(target => ['--test', target.name]), '--no-run', '--message-format=json']);
  const artifacts = output.trim().split('\n').map(line => JSON.parse(line))
    .filter(info => info.reason === 'compiler-artifact' && info.target.kind.length === 1 &&
      info.target.kind[0] === 'test' && info.profile.test && info.executable);
  if (artifacts.length !== targets.length) throw Error('unexpected number of compiled Cargo test executables');
  return new Map(targets.map(target => {
    const matches = artifacts.filter(info => info.target.name === target.name &&
      resolve(info.target.src_path) === resolve(target.path));
    if (matches.length !== 1) throw Error(`missing unambiguous executable for ${target.path}`);
    if (wide) {
      const actual = matches[0].profile;
      if (actual.opt_level !== '2' || actual.debug_assertions !== false || actual.overflow_checks !== true) {
        throw Error(`Cargo returned an unexpected wide-check profile for ${target.path}`);
      }
    }
    const executable: string = matches[0].executable;
    const listing = invoke(executable, ['--list', '--format', 'terse']);
    const listed = listing.stdout.trim().split('\n').map(line => /^([a-z][a-z0-9_]*): test$/.exec(line)?.[1]);
    if (listing.status !== 0 || listed.some(name => name === undefined) ||
        JSON.stringify(listed.sort()) !== JSON.stringify([...target.names].sort())) {
      throw Error(`compiled tests differ from citations in ${target.path}: ${listing.stdout.trim()} (expected ${target.names.join(', ')})`);
    }
    return [target.name, executable];
  }));
}

try {
  const observed = invoke('rustup', ['run', compiler!, 'rustc', '-vV']);
  if (observed.status !== 0 || observed.stdout.replace(/^host:.*\n/m, '') !== readFileSync('compiler.txt', 'utf8')) {
    throw Error('installed rustc identity differs from compiler.txt');
  }
  validateClosure();
  for (const id of dependencies) {
    // Cargo verifies each dependency's standalone lock as well as the root resolution.
    cargo(['check', '--manifest-path', `../${id}/Cargo.toml`, '--lib']);
  }
  if (mode === 'lockfile') {
    cargo(['generate-lockfile'], '--offline');
    process.stdout.write(readFileSync('Cargo.lock', 'utf8'));
  } else if (mode === 'impl') {
    cargo(['check', '--lib']);
    console.log(JSON.stringify({ results: [] }));
  } else {
    console.log(JSON.stringify({ results: runChecks() }));
  }
} catch (error) {
  console.error(String(error));
  process.exitCode = 1;
}
