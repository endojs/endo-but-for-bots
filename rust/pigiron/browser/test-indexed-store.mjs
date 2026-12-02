// @ts-check
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, rm } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { loadFixtureModules } from './fixture-modules.mjs';

const executable =
  process.env.PIGIRON_CHROME ??
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const profile = await mkdtemp(join(tmpdir(), 'pigiron-indexed-store-'));
const modules = await loadFixtureModules([
  'indexed-store.mjs',
  'indexed-store.test.mjs',
]);

/** @typedef {{ok: boolean, error?: string, trace: unknown[]}} Report */
/** @type {(report: Report) => void} */
let receive;
const server = createServer(async (request, response) => {
  if (request.method === 'POST' && request.url === '/report') {
    request.setEncoding('utf8');
    let data = '';
    for await (const chunk of request) data += chunk;
    response.writeHead(204).end();
    receive(JSON.parse(data));
    return;
  }
  if (request.url?.startsWith('/?phase=')) {
    response.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
    response.end(
      '<!doctype html><script type="module" src="/indexed-store.test.mjs"></script>',
    );
    return;
  }
  const file = modules.get(request.url ?? '');
  if (!file) {
    response.writeHead(404).end();
    return;
  }
  response
    .writeHead(200, { 'content-type': 'text/javascript; charset=utf-8' })
    .end(file);
});
server.listen(0, '127.0.0.1');
await once(server, 'listening');
const address = server.address();
if (!address || typeof address === 'string')
  throw new Error('Expected loopback server address');

/** @param {string} phase */
const run = async phase => {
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
      `http://127.0.0.1:${address.port}/?phase=${phase}`,
    ],
    { stdio: ['ignore', 'ignore', 'pipe'] },
  );
  let stderr = '';
  child.stderr.on('data', chunk => {
    stderr += chunk;
  });
  const exited = once(child, 'exit');
  let timer;
  try {
    /** @type {Report} */
    const result = await Promise.race([
      report,
      exited.then(([code, signal]) => {
        throw new Error(
          `Chrome exited before reporting ${phase} (${code ?? signal}): ${stderr}`,
        );
      }),
      new Promise((_, reject) => {
        timer = setTimeout(
          () => reject(new Error(`Timed out during ${phase}: ${stderr}`)),
          20000,
        );
      }),
    ]);
    if (!result.ok)
      throw new Error(`${result.error}\n${JSON.stringify(result.trace)}`);
    console.log(JSON.stringify({ phase, ...result }));
  } finally {
    clearTimeout(timer);
    child.kill(phase === 'reopen' ? 'SIGTERM' : 'SIGKILL');
    await exited;
  }
};

try {
  const version = spawn(executable, ['--version'], {
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  for await (const chunk of version.stdout) process.stdout.write(chunk);
  await run('before-submission');
  await run('seed');
  await run('reopen');
} finally {
  server.close();
  await rm(profile, { recursive: true, force: true, maxRetries: 3 });
}
