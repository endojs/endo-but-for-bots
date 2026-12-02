// @ts-check
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { loadFixtureModules } from './fixture-modules.mjs';

const executable =
  process.env.PIGIRON_CHROME ??
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const root = fileURLToPath(new URL('../../../', import.meta.url));

/** @param {{command: string, shortBudget?: number, transfer?: unknown}} command */
const native = command => {
  const binary =
    process.env.PIGIRON_NATIVE ?? join(root, 'target/debug/pigiron-browser');
  const run = spawnSync(binary, [], {
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
    input: `${JSON.stringify(command)}\n`,
  });
  if (run.status !== 0) {
    throw Error(`native fixture failed: ${run.stderr || run.error}`);
  }
  return JSON.parse(run.stdout).result;
};
const control = native({ command: 'native' });
const retry = native({
  command: 'native',
  shortBudget: control.resume.settle.consumed - 1,
});
const exported = native({ command: 'nativeExport' });
if (JSON.stringify(exported.seed) !== JSON.stringify(control.seed)) {
  throw Error('native export did not produce the seed observation');
}
const { transfer: nativeExport } = exported;
const wasm =
  process.env.PIGIRON_WASM ??
  join(root, 'target/wasm32-wasip1/debug/pigiron-browser.wasm');
const modules = await loadFixtureModules([
  'indexed-store.mjs',
  'vm-worker.mjs',
  'vm.test.mjs',
  'transfer-fixture.mjs',
]);
const artifact = await readFile(wasm);
const profile = await mkdtemp(join(tmpdir(), 'pigiron-browser-vm-'));
/** @type {(report: any) => void} */
let receive;
const server = createServer(async (request, response) => {
  if (request.method === 'POST' && request.url === '/report') {
    request.setEncoding('utf8');
    let data = '';
    for await (const chunk of request) {
      data += chunk;
    }
    response.writeHead(204).end();
    receive(JSON.parse(data));
    return;
  }

  if (request.url?.startsWith('/?phase=')) {
    response
      .writeHead(200, { 'content-type': 'text/html; charset=utf-8' })
      .end('<!doctype html><script type="module" src="/vm.test.mjs"></script>');
  } else if (request.url === '/native.json') {
    response
      .writeHead(200, { 'content-type': 'application/json' })
      .end(JSON.stringify({ control, retry, nativeExport }));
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

try {
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const address = server.address();
  if (!address || typeof address === 'string') {
    throw Error('expected loopback server address');
  }

  const version = spawnSync(executable, ['--version'], { encoding: 'utf8' });
  console.log(
    JSON.stringify({
      browser: version.stdout?.trim(),
      mode: 'headless',
      origin: `http://127.0.0.1:${address.port}`,
    }),
  );
  let browserExport;
  for (const phase of ['seed', 'resume', 'verify']) {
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
    const exited = once(child, 'exit');
    let stderr = '';
    child.stderr.on('data', chunk => {
      stderr += chunk;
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
            30000,
          );
        }),
      ]);
      if (!result.ok) {
        throw Error(result.error);
      }
      if (phase === 'seed') {
        ({ browserExport, ...result.evidence } = result.evidence);
      }
      console.log(JSON.stringify({ phase, ...result.evidence }));
    } finally {
      clearTimeout(timer);
      child.kill('SIGTERM');
      await exited;
    }
    if (phase === 'seed') {
      const result = native({
        command: 'nativeImport',
        transfer: browserExport,
      });
      if (
        JSON.stringify(result.resume) !== JSON.stringify(control.resume) ||
        JSON.stringify(result.verify) !== JSON.stringify(control.verify)
      ) {
        throw Error(
          `browser-to-native transfer did not preserve resume parity: ${JSON.stringify(result)}`,
        );
      }
      console.log(JSON.stringify({ phase: 'browserToNative', result }));
    }
  }
} finally {
  server.close();
  await rm(profile, { recursive: true, force: true, maxRetries: 3 });
}
