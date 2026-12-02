import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

const [mode, compiler, expectedJson = '[]'] = process.argv.slice(2);
const expected: string[] = JSON.parse(expectedJson);
const env = { ...process.env };
for (const key of Object.keys(env)) {
  if (/^(?:CARGO_|RUST)/.test(key)) delete env[key];
}

function invoke(command: string, args: string[]) {
  const run = spawnSync(command, args, { encoding: 'utf8', env, maxBuffer: 16 * 1024 * 1024 });
  if (run.error || run.signal) throw Error(run.error?.message ?? `${command} terminated by ${run.signal}`);
  return run;
}

function cargo(args: string[]) {
  const run = invoke('rustup', ['run', compiler!, 'cargo', ...args, '--frozen']);
  if (run.status !== 0) throw Error((run.stderr || run.stdout).trim());
  return run.stdout;
}

try {
  const observed = invoke('rustup', ['run', compiler!, 'rustc', '-vV']);
  if (observed.status !== 0 || observed.stdout.replace(/^host:.*\n/m, '') !== readFileSync('compiler.txt', 'utf8')) {
    throw Error('installed rustc identity differs from compiler.txt');
  }
  if (mode === 'impl') {
    cargo(['check', '--lib']);
    console.log(JSON.stringify({ results: [] }));
  } else {
    const output = cargo(['test', '--test', 'checks', '--no-run', '--message-format=json']);
    const artifacts = output.trim().split('\n').map(line => JSON.parse(line))
      .filter(info => info.reason === 'compiler-artifact' && info.target.name === 'checks' &&
        info.target.kind.length === 1 && info.target.kind[0] === 'test' && info.profile.test && info.executable);
    if (artifacts.length !== 1) throw Error('expected one Cargo test executable for target checks');
    const executable: string = artifacts[0].executable;
    const listing = invoke(executable, ['--list', '--format', 'terse']);
    const names = listing.stdout.trim().split('\n').map(line => /^([a-z][a-z0-9_]*): test$/.exec(line)?.[1]);
    if (listing.status !== 0 || names.some(name => name === undefined) ||
        JSON.stringify(names.sort()) !== JSON.stringify([...expected].sort())) {
      throw Error(`compiled tests differ from citations: ${listing.stdout.trim()} (expected ${expected.join(', ')})`);
    }
    const results = expected.map(name => {
      const run = invoke(executable, ['--exact', name, '--test-threads', '1']);
      const lines = run.stdout.split(/\r?\n/);
      if (run.status === 0 && lines.includes(`test ${name} ... ok`) &&
          lines.some(line => /^test result: ok\. 1 passed; 0 failed; 0 ignored;/.test(line))) {
        return { name, outcome: 'pass', error: '' };
      }
      if (run.status === 101 && lines.includes(`test ${name} ... FAILED`) &&
          lines.includes(`---- ${name} stdout ----`) && lines.includes('Error: "specgraph assertion"') &&
          lines.some(line => /^test result: FAILED\. 0 passed; 1 failed; 0 ignored;/.test(line)) &&
          !lines.some(line => line.includes(' panicked at '))) {
        return { name, outcome: 'assertion', error: '' };
      }
      return { name, outcome: 'errored', error: (run.stderr.trim() || lines.find(line => line.startsWith('Error: ')) ||
        `test ${name} did not report one completed verdict`).split('\n')[0]!.slice(0, 200) };
    });
    console.log(JSON.stringify({ results }));
  }
} catch (error) {
  console.error(String(error));
  process.exitCode = 1;
}
