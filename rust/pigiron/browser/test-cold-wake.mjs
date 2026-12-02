// @ts-check

import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { loadFixtureModules } from './fixture-modules.mjs';

const root = fileURLToPath(new URL('../../../', import.meta.url));
const executable =
  process.env.PIGIRON_CHROME ??
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const wasm =
  process.env.PIGIRON_WASM ??
  join(root, 'target/wasm32-wasip1/debug/pigiron-browser.wasm');
const native =
  process.env.PIGIRON_NATIVE ?? join(root, 'target/debug/pigiron-browser');
const control = spawnSync(native, [], {
  encoding: 'utf8',
  input: '{"command":"native"}\n',
});
assert.equal(control.status, 0, control.stderr || String(control.error));
const expected = JSON.parse(control.stdout).result;
const artifact = await readFile(wasm);
const modules = await loadFixtureModules([
  'cold-wake.test.mjs',
  'indexed-store.mjs',
  'vm-worker.mjs',
]);

const profile = await mkdtemp(join(tmpdir(), 'pigiron-chrome-cold-wake-'));
/** @type {(report: any) => void} */
let receive;
const server = createServer(async (request, response) => {
  if (request.method === 'POST' && request.url === '/report') {
    request.setEncoding('utf8');
    let data = '';
    for await (const chunk of request) data += chunk;
    response.writeHead(204).end();
    receive(JSON.parse(data));
  } else if (request.url?.startsWith('/?phase=')) {
    response
      .writeHead(200, { 'content-type': 'text/html; charset=utf-8' })
      .end(
        '<!doctype html><script type="module" src="/cold-wake.test.mjs"></script>',
      );
  } else if (request.url === '/pigiron-browser.wasm') {
    response
      .writeHead(200, { 'content-type': 'application/wasm' })
      .end(artifact);
  } else if (modules.has(request.url ?? '')) {
    response
      .writeHead(200, { 'content-type': 'text/javascript; charset=utf-8' })
      .end(modules.get(request.url ?? ''));
  } else {
    response.writeHead(404).end();
  }
});

/** @param {string} phase @param {number} size @param {string} origin */
const run = async (phase, size, origin) => {
  const report = new Promise(resolve => {
    receive = resolve;
  });
  const child = spawn(
    executable,
    [
      '--headless=new',
      '--no-first-run',
      '--no-default-browser-check',
      '--enable-logging=stderr',
      `--user-data-dir=${profile}`,
      `${origin}/?phase=${phase}&size=${size}`,
    ],
    { stdio: ['ignore', 'ignore', 'pipe'] },
  );
  const exited = once(child, 'exit');
  let stderr = '';
  child.stderr.on('data', chunk => {
    stderr = (stderr + chunk).slice(-8192);
  });
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let timer;
  try {
    const result = await Promise.race([
      report,
      exited.then(([code, signal]) => {
        throw Error(
          `Chrome exited during ${phase} (${code ?? signal}): ${stderr}`,
        );
      }),
      new Promise((_, reject) => {
        timer = setTimeout(
          () => reject(Error(`Chrome timed out during ${phase}: ${stderr}`)),
          300_000,
        );
      }),
    ]);
    assert.equal(result.ok, true, result.error);
    return result.evidence;
  } finally {
    clearTimeout(timer);
    child.kill('SIGTERM');
    await exited;
  }
};

try {
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const address = server.address();
  if (!address || typeof address === 'string')
    throw Error('Expected loopback server address');
  const origin = `http://127.0.0.1:${address.port}`;
  const version = spawnSync(executable, ['--version'], { encoding: 'utf8' });
  console.log(
    JSON.stringify({
      browser: version.stdout?.trim(),
      mode: 'headless',
      origin,
    }),
  );
  let first;
  for (const size of [1024, 1_000_000]) {
    const seed = await run('seed', size, origin);
    assert.deepEqual(seed.physicalCounts, [size, size]);
    assert.deepEqual(seed.result, expected.seed);
    console.log(JSON.stringify({ phase: 'seed', size, ...seed }));

    const wake = await run('wake', size, origin);
    assert.deepEqual(wake.result, expected.resume);
    assert.equal(wake.result.compileCount, 0);
    if (first) assert.deepEqual(wake, first);
    else first = wake;
    console.log(JSON.stringify({ phase: 'wake', size, ...wake }));

    const controls = await run('controls', size, origin);
    console.log(JSON.stringify({ phase: 'controls', size, ...controls }));
  }
} finally {
  server.close();
  await rm(profile, { recursive: true, force: true, maxRetries: 3 });
}
