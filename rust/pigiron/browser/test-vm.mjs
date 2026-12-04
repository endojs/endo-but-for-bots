// @ts-check
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, rmSync } from 'node:fs';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { loadFixtureModules } from './fixture-modules.mjs';
import {
  checkForInPoints,
  damageForInImage,
  forInDamageCases,
} from './for-in-checkpoint.mjs';

const executable =
  process.env.PIGIRON_CHROME ??
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const root = fileURLToPath(new URL('../../../', import.meta.url));

/** @param {{command: string, profile: string, shortBudget?: number, shortSetupBudget?: number, transfer?: unknown, database?: string}} command */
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
/**
 * @param {string} command
 * @param {string} profile
 * @param {{transfer?: unknown, shortBudget?: number, shortSetupBudget?: number}} [options]
 */
const sqlite = (command, profile, options) => {
  const directory = mkdtempSync(join(tmpdir(), 'pigiron-browser-sqlite-'));
  try {
    const result = native({
      command,
      profile,
      database: join(directory, 'handoff.db'),
      ...options,
    });
    if (result.backend !== 'sqlite') {
      throw Error(`native SQLite handoff failed: ${JSON.stringify(result)}`);
    }
    return result;
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
};
/** @import { WireTransfer } from './transfer-fixture.mjs' */

/** @param {WireTransfer} image */
function checkNativePromiseTransferFailures(image) {
  const prefix = new TextEncoder().encode('script-promise-finally/');
  const malformed = structuredClone(image);
  const wrapper = malformed.points.find(
    ([[space, key], record]) =>
      space === 3 &&
      record.length === 25 &&
      prefix.every((byte, index) => key[index] === byte),
  );
  if (!wrapper) throw Error('missing Promise wrapper in browser checkpoint');
  wrapper[1].fill(0, 9, 17);

  const wrongMetadata = structuredClone(image);
  const constructor = wrongMetadata.points.find(
    ([[space, key], record]) =>
      space === 1 && key[0] === 1 && record[0] === 0x0e,
  );
  if (!constructor)
    throw Error('missing constructible closure in browser checkpoint');
  constructor[1].push(0);

  const downgrade = structuredClone(image);
  downgrade.head.formatVersion = '9';
  for (const entry of downgrade.history) entry.head.formatVersion = '9';
  for (const [transfer, diagnostic] of /** @type {const} */ ([
    [malformed, 'zero Promise finally capture identity'],
    [wrongMetadata, 'invalid constructible closure metadata'],
    [downgrade, 'invalid constructible closure metadata'],
  ])) {
    const reply = native({
      command: 'nativeImport',
      profile: 'promise-methods',
      transfer,
    });
    if (typeof reply.error !== 'string' || !reply.error.includes(diagnostic)) {
      throw Error(
        `native import did not reject the malformed Promise checkpoint: ${diagnostic}`,
      );
    }
  }
  return 3;
}

/** @param {WireTransfer} image */
function checkNativeForInTransferFailures(image) {
  checkForInPoints(image);
  const cases = forInDamageCases(image);
  for (const damage of cases) {
    const reply = native({
      command: 'nativeImport',
      profile: 'for-in',
      transfer: damageForInImage(image, damage),
    });
    if (
      typeof reply.error !== 'string' ||
      !reply.error.includes(damage.importDiagnostic)
    ) {
      throw Error(
        `native import did not reject ${damage.name}: ${reply.error}`,
      );
    }
  }
  return cases.length;
}

const expectedOutputs = {
  proxy62: [[41], [8, 42], [43]],
  'boxed-scalars': [[22], [8, 23], [24]],
  'durable-set': [[24], [8, 25], [26]],
  'set-composition': [[30], [8, 31], [32]],
  'native-errors': [[33], [8, 34], [35]],
  'aggregate-error': [[36], [8, 37], [38]],
  generators: [[39], [8, 40], [41]],
  'promise-combinators': [[42], [8, 43], [44]],
  'template-literals': [[45], [8, 46], [47]],
  'uint8array-iteration': [[48], [8, 49], [50]],
  'base-classes': [[52], [8, 53], [54]],
  'new-target': [[56], [8, 57], [58]],
  'derived-classes': [[60], [8, 61], [62]],
  'reflect-call': [[64], [8, 65], [66]],
  'arguments-object': [[68], [8, 69], [70]],
  'public-class-elements': [[72], [8, 73], [74]],
  'private-class-elements': [[76], [8, 77], [78]],
  'optional-chains-and-logical-assignment': [[80], [8, 81], [82]],
  'async-iteration': [[84], [8, 85], [86]],
  'async-generators': [[88], [8, 89], [90]],
  'assignment-patterns': [[92], [8, 93], [94]],
  'guest-symbols': [[190], [8, 191, 194, 195, 192, 193, 199], [196]],
  exponentiation: [[230], [8, 231, 232, 233, 234], [235, 236]],
  bitwise: [
    [240],
    [8, [127, 255, 255, 255], [192, 0, 0, 0], 241, [128, 0, 0, 0], 242],
    [
      243,
      [255, 255, 255, 255],
      [128, 0, 0, 0],
      [192, 0, 0, 0],
      [255, 255, 255, 255],
      [0, 0, 0, 0],
      [128, 0, 0, 0],
      244,
    ],
  ],
  coalescing: [
    [204, 201, 204, 202, 205, 206, 207, 203, 208, 209],
    [8, 210, 211, 212, 213, 214, 215, 216, 217, 218, 219],
    [220],
  ],
  'array-methods': [[180], [8, 181, 182, 183, 184, 185], [186]],
  'exact-math': [[170], [8, 171, 172, 173, 174], [175]],
  'object-methods': [
    [160, 161],
    [8, 162, 163, 164, 164, 165],
    [164, 166],
  ],
  'object-rest-spread': [[150], [8, 152, 153, 154], [155]],
  spread: [[140], [8, 142, 143, 109], [144]],
  'bound-functions': [[110], [8, 112, 17, 113, 114], [115]],
  'for-in': [[102, 103, 107], [8, 90, 101, 104, 105, 106], [108]],
  protected: [
    [1, 2, 3],
    [8, 9, 4, 7, 5, 6],
    [10, 11, 12],
  ],
  bindings: [[13], [8, 14, 15, 16, 20, 22], [17, 21]],
  iterators: [[27], [8, 28, 29, 32, 33, 30], [31]],
  binary: [[41], [8, 42], [43]],
  'large-byte-views': [[96], [8, 97], [98]],
  'named-async-functions': [[100], [8, 101], [102]],
  'array-reduction': [[104], [8, 103], [105]],
  'regexp-properties': [[107], [8, 108], [109]],
  'string-from-code-point': [[110], [8, 111], [112]],
  'array-string': [[113], [8, 114], [115]],
  'bigint-objects': [[116], [8, 117], [118]],
  'bigint-comparisons': [[119], [8, 120, 121], [122]],
  'bigint-operators': [[119], [8, 42], [122]],
  json: [[123], [8, 42], [124]],
  'object-descriptors': [[123], [8, 42], [124]],
  map: [[51], [8, 52, 53], [54]],
  'promise-methods': [
    [71, 71, 71, 71, 72, 73],
    [8, 90, 84, 85, 86, 71, 81, 82, 83, 88, 76, 87],
    [91, 92, 93, 94, 95],
  ],
  'string-iterators': [
    [61, 62],
    [8, 90, 63, 64, 65],
    [66, 67, 68],
  ],
  patterns: [
    [
      21, 22, 16, 17, 11, 12, 31, 32, 26, 27, 21, 22, 51, 52, 46, 47, 41, 42,
      71, 72, 66, 67, 61, 62,
    ],
    [8, 90, 13, 14, 19, 25, 24, 29, 35, 34, 44, 49, 54, 56, 69, 74, 76],
    [27, 37, 57, 77],
  ],
};
const profiles = [
  'async',
  'protected',
  'bindings',
  'iterators',
  'binary',
  'map',
  'patterns',
  'string-iterators',
  'promise-methods',
  'for-in',
  'bound-functions',
  'spread',
  'object-rest-spread',
  'object-methods',
  'exact-math',
  'array-methods',
  'guest-symbols',
  'coalescing',
  'exponentiation',
  'bitwise',
  'boxed-scalars',
  'durable-set',
  'set-composition',
  'native-errors',
  'aggregate-error',
  'generators',
  'promise-combinators',
  'template-literals',
  'uint8array-iteration',
  'base-classes',
  'new-target',
  'derived-classes',
  'reflect-call',
  'arguments-object',
  'public-class-elements',
  'private-class-elements',
  'optional-chains-and-logical-assignment',
  'async-iteration',
  'async-generators',
  'assignment-patterns',
  'large-byte-views',
  'named-async-functions',
  'array-reduction',
  'regexp-properties',
  'string-from-code-point',
  'array-string',
  'bigint-objects',
  'bigint-comparisons',
  'bigint-operators',
  'json',
  'object-descriptors',
];
const optionalConsumerProfile = 'consumer-invoke-regexp43';
const proxyConsumerProfile = 'consumer-invoke-proxy62';
const consumerProfiles = new Map([
  [proxyConsumerProfile, 'proxy62'],
  ['consumer-invoke', 'exponentiation'],
  ['consumer-invoke-bitwise', 'bitwise'],
  ['consumer-invoke-boxed-scalars', 'boxed-scalars'],
  ['consumer-invoke-durable-set', 'durable-set'],
  ['consumer-invoke-set-composition', 'set-composition'],
  ['consumer-invoke-native-errors', 'native-errors'],
  ['consumer-invoke-aggregate-error', 'aggregate-error'],
  ['consumer-invoke-generators', 'generators'],
  ['consumer-invoke-promise-combinators', 'promise-combinators'],
  ['consumer-invoke-template-literals', 'template-literals'],
  ['consumer-invoke-uint8array-iteration', 'uint8array-iteration'],
  ['consumer-invoke-base-classes', 'base-classes'],
  ['consumer-invoke-new-target', 'new-target'],
  ['consumer-invoke-derived-classes', 'derived-classes'],
  ['consumer-invoke-reflect-call', 'reflect-call'],
  ['consumer-invoke-arguments-object', 'arguments-object'],
  ['consumer-invoke-public-class-elements', 'public-class-elements'],
  ['consumer-invoke-private-class-elements', 'private-class-elements'],
  [
    'consumer-invoke-optional-chains-and-logical-assignment',
    'optional-chains-and-logical-assignment',
  ],
  ['consumer-invoke-async-iteration', 'async-iteration'],
  ['consumer-invoke-async-generators', 'async-generators'],
  ['consumer-invoke-assignment-patterns', 'assignment-patterns'],
  ['consumer-invoke-large-byte-views', 'large-byte-views'],
  ['consumer-invoke-named-async-functions', 'named-async-functions'],
  ['consumer-invoke-array-reduction', 'array-reduction'],
  ['consumer-invoke-regexp-properties', 'regexp-properties'],
  ['consumer-invoke-string-from-code-point', 'string-from-code-point'],
  ['consumer-invoke-array-string', 'array-string'],
  ['consumer-invoke-bigint-objects', 'bigint-objects'],
  ['consumer-invoke-bigint-comparisons', 'bigint-comparisons'],
  ['consumer-invoke-bigint-operators', 'bigint-operators'],
  ['consumer-invoke-json', 'json'],
  ['consumer-invoke-object-descriptors', 'object-descriptors'],
  [optionalConsumerProfile, 'regexp43'],
]);
const sqliteScriptProfiles = new Set([
  'proxy62',
  'set-composition',
  'native-errors',
  'aggregate-error',
  'generators',
  'promise-combinators',
  'template-literals',
  'uint8array-iteration',
  'base-classes',
  'new-target',
  'derived-classes',
  'reflect-call',
  'arguments-object',
  'public-class-elements',
  'private-class-elements',
  'optional-chains-and-logical-assignment',
  'async-iteration',
  'async-generators',
  'assignment-patterns',
  'large-byte-views',
  'named-async-functions',
  'array-reduction',
  'regexp-properties',
  'string-from-code-point',
  'array-string',
  'bigint-objects',
  'bigint-comparisons',
  'bigint-operators',
  'json',
  'object-descriptors',
]);
const selection = process.env.PIGIRON_VM_PROFILE;
const denseProfile = 'dense-large-byte-views';
if (
  selection !== undefined &&
  selection !== denseProfile &&
  selection !== 'proxy62' &&
  !consumerProfiles.has(selection) &&
  !profiles.includes(selection)
) {
  throw Error(`unknown PIGIRON_VM_PROFILE: ${selection}`);
}
const selectedProfiles =
  selection === undefined
    ? [
        ...profiles,
        ...[...consumerProfiles.keys()].filter(
          profile => profile !== optionalConsumerProfile,
        ),
      ]
    : [selection];
const fixtures = new Map(
  selectedProfiles.map(profile => {
    if (profile === denseProfile) return [profile, {}];
    const scriptProfile = consumerProfiles.get(profile);
    if (scriptProfile) {
      const { backend, transfer, reply, retry } = sqlite(
        'consumerNativeExport',
        scriptProfile,
      );
      return [
        profile,
        {
          backend,
          control: { reply },
          nativeExport: transfer,
          retry: retry ?? null,
        },
      ];
    }
    const useSqlite = sqliteScriptProfiles.has(profile);
    const run = (
      /** @type {{shortBudget?: number, shortSetupBudget?: number}} */ options,
    ) =>
      useSqlite
        ? sqlite('scriptSqlite', profile, options)
        : native({ command: 'native', profile, ...options });
    const control = run({});
    const retry = run({
      shortBudget: control.resume.settle.consumed - 1,
      shortSetupBudget: [
        'patterns',
        'string-iterators',
        'promise-methods',
        'for-in',
        'bound-functions',
        'spread',
        'object-rest-spread',
        'object-methods',
        'exact-math',
        'array-methods',
        'guest-symbols',
        'coalescing',
        'exponentiation',
        'bitwise',
        'boxed-scalars',
        'durable-set',
        'set-composition',
        'native-errors',
        'aggregate-error',
        'generators',
        'promise-combinators',
        'template-literals',
        'uint8array-iteration',
        'base-classes',
        'new-target',
        'derived-classes',
        'reflect-call',
        'arguments-object',
        'public-class-elements',
        'private-class-elements',
        'optional-chains-and-logical-assignment',
        'async-iteration',
        'async-generators',
        'assignment-patterns',
        'large-byte-views',
        'named-async-functions',
        'array-reduction',
        'regexp-properties',
        'string-from-code-point',
        'array-string',
        'bigint-objects',
        'bigint-comparisons',
        'bigint-operators',
        'json',
        'object-descriptors',
      ].includes(profile)
        ? control.seed.setup.consumed - 1
        : undefined,
    });
    const exported = [
      'proxy62',
      'large-byte-views',
      'named-async-functions',
      'array-reduction',
      'regexp-properties',
      'string-from-code-point',
      'array-string',
      'bigint-objects',
      'bigint-comparisons',
      'bigint-operators',
      'json',
      'object-descriptors',
    ].includes(profile)
      ? sqlite('scriptSqliteExport', profile)
      : native({ command: 'nativeExport', profile });
    if (JSON.stringify(exported.seed) !== JSON.stringify(control.seed)) {
      throw Error(
        `native export did not produce the ${profile} seed observation`,
      );
    }
    if (['exponentiation', 'bitwise'].includes(profile)) {
      const suffix = Array.from('unrelatedPayload').flatMap(char => [
        0,
        char.charCodeAt(0),
      ]);
      const unrelated = exported.transfer.points.filter(
        ([[space, key]]) =>
          space === 1 &&
          key[0] === 2 &&
          suffix.every((byte, index) => key.at(index - suffix.length) === byte),
      );
      if (unrelated.length !== 128) {
        throw Error('expected 128 unrelated heap properties in the checkpoint');
      }
    }
    if (profile === 'binary') {
      const pages = exported.transfer.points.filter(
        ([[space, key]]) => space === 1 && key[0] === 5,
      );
      // The byte-out helper creates one more page for the observation.
      if (pages.length !== 4) {
        throw Error('expected two shared pages, one copy, and one output page');
      }
    }
    if (Object.hasOwn(expectedOutputs, profile)) {
      const outputs = [
        control.seed.state.batches.at(-1),
        control.resume.state.batches.at(-1),
        control.verify.state.batches.at(-1),
      ].map(batch => batch.map(record => record.payload));
      const expected = expectedOutputs[profile].map(batch =>
        batch.map(payload =>
          typeof payload === 'number' ? [payload] : payload,
        ),
      );
      if (JSON.stringify(outputs) !== JSON.stringify(expected)) {
        throw Error(
          `${profile} fixture produced unexpected output: ${JSON.stringify(outputs)}`,
        );
      }
    }
    return [profile, { control, retry, nativeExport: exported.transfer }];
  }),
);
const wasm =
  process.env.PIGIRON_WASM ??
  join(root, 'target/wasm32-wasip1/debug/pigiron-browser.wasm');
const modules = await loadFixtureModules([
  'dense-byte-hardening.test.mjs',
  'indexed-store.mjs',
  'vm-worker.mjs',
  'vm.test.mjs',
  'consumer-transfer.test.mjs',
  'transfer-fixture.mjs',
  'large-byte-views-checkpoint.mjs',
  'regexp-properties-checkpoint.mjs',
  'string-from-code-point-checkpoint.mjs',
  'for-in-checkpoint.mjs',
  'spread-checkpoint.mjs',
  'object-literal-checkpoint.mjs',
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
      .end(
        `<!doctype html><script type="module" src="/${
          request.url.endsWith(`profile=${denseProfile}`)
            ? 'dense-byte-hardening.test.mjs'
            : request.url.includes('profile=consumer-invoke')
              ? 'consumer-transfer.test.mjs'
              : 'vm.test.mjs'
        }"></script>`,
      );
  } else if (request.url?.startsWith('/native.json?profile=')) {
    const profile = new URL(request.url, 'http://127.0.0.1').searchParams.get(
      'profile',
    );
    response
      .writeHead(200, { 'content-type': 'application/json' })
      .end(JSON.stringify(fixtures.get(profile ?? '')));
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
  for (const [executionProfile, fixture] of fixtures) {
    let browserExport;
    let revokedExport;
    const phases = consumerProfiles.has(executionProfile)
      ? [
          'consumer-invoke-large-byte-views',
          'consumer-invoke-named-async-functions',
          'consumer-invoke-array-reduction',
          'consumer-invoke-regexp-properties',
          'consumer-invoke-string-from-code-point',
          'consumer-invoke-array-string',
          'consumer-invoke-bigint-objects',
          'consumer-invoke-bigint-comparisons',
          'consumer-invoke-bigint-operators',
          'consumer-invoke-json',
          'consumer-invoke-object-descriptors',
        ].includes(executionProfile)
        ? ['consumer-seed', 'transfer']
        : ['transfer']
      : [
            'protected',
            'patterns',
            'string-iterators',
            'promise-methods',
            'for-in',
            'bound-functions',
            'spread',
            'object-rest-spread',
            'object-methods',
            'exact-math',
            'array-methods',
            'guest-symbols',
            'coalescing',
            'exponentiation',
            'bitwise',
            'boxed-scalars',
            'durable-set',
            'set-composition',
            'native-errors',
            'aggregate-error',
            'generators',
            'promise-combinators',
            'template-literals',
            'uint8array-iteration',
            'base-classes',
            'new-target',
            'derived-classes',
            'reflect-call',
            'arguments-object',
            'public-class-elements',
            'private-class-elements',
            'optional-chains-and-logical-assignment',
            'async-iteration',
            'async-generators',
            'assignment-patterns',
            'large-byte-views',
            'named-async-functions',
            'array-reduction',
            'regexp-properties',
            'string-from-code-point',
            'array-string',
            'bigint-objects',
            'bigint-comparisons',
            'bigint-operators',
            'json',
            'object-descriptors',
          ].includes(executionProfile)
        ? ['seed', 'abort', 'resume', 'verify']
        : ['seed', 'resume', 'verify'];
    for (const phase of executionProfile === denseProfile
      ? ['seed', 'harden', 'verify']
      : executionProfile === proxyConsumerProfile
        ? ['consumer-seed', 'consumer-abort', 'transfer']
        : executionProfile === 'proxy62'
          ? ['seed', 'abort', 'resume', 'verify']
          : phases) {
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
          `http://127.0.0.1:${address.port}/?phase=${phase}&profile=${executionProfile}`,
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
              () =>
                reject(Error(`Chrome timed out during ${phase}: ${stderr}`)),
              executionProfile === denseProfile && phase === 'seed'
                ? 180_000
                : 30_000,
            );
          }),
        ]);
        if (!result.ok) {
          throw Error(result.error);
        }
        if (
          executionProfile !== denseProfile &&
          (phase === 'seed' ||
            phase === 'transfer' ||
            (phase === 'resume' && executionProfile === 'proxy62'))
        ) {
          ({ browserExport, revokedExport, ...result.evidence } =
            result.evidence);
        }
        console.log(
          JSON.stringify({
            profile: executionProfile,
            phase,
            ...result.evidence,
          }),
        );
      } finally {
        clearTimeout(timer);
        child.kill('SIGTERM');
        await exited;
      }
      if (phase === 'transfer') {
        const { reply } = sqlite(
          'consumerNativeImport',
          consumerProfiles.get(executionProfile) ?? 'exponentiation',
          { transfer: browserExport },
        );
        if (JSON.stringify(reply) !== JSON.stringify(fixture.control.reply)) {
          throw Error(
            `consumer IndexedDB-to-SQLite transfer did not preserve reply parity: ${JSON.stringify(reply)}`,
          );
        }
        console.log(
          JSON.stringify({
            profile: executionProfile,
            phase: 'browserToSqlite',
            reply,
          }),
        );
      }
      if (phase === 'resume' && executionProfile === 'proxy62') {
        const { verify } = sqlite(
          'proxySqliteImportRevoked',
          executionProfile,
          {
            transfer: revokedExport,
          },
        );
        if (JSON.stringify(verify) !== JSON.stringify(fixture.control.verify)) {
          throw Error('revoked Proxy did not survive the SQLite round trip');
        }
        console.log(
          JSON.stringify({
            profile: executionProfile,
            phase: 'revokedBrowserToSqlite',
            verify,
          }),
        );
      }
      if (phase === 'seed' && executionProfile !== denseProfile) {
        const useRetry = executionProfile !== 'async';
        const expected = useRetry ? fixture.retry : fixture.control;
        const options = {
          shortBudget: useRetry
            ? fixture.retry.resume.exhausted.initial
            : undefined,
          transfer: browserExport,
        };
        const importedIntoSqlite = [
          'proxy62',
          'large-byte-views',
          'named-async-functions',
          'array-reduction',
          'regexp-properties',
          'string-from-code-point',
          'array-string',
          'bigint-objects',
          'bigint-comparisons',
          'bigint-operators',
          'json',
          'object-descriptors',
        ].includes(executionProfile);
        const result = importedIntoSqlite
          ? sqlite('scriptSqliteImport', executionProfile, options)
          : native({
              command: 'nativeImport',
              profile: executionProfile,
              ...options,
            });
        if (
          JSON.stringify(result.resume) !== JSON.stringify(expected.resume) ||
          JSON.stringify(result.verify) !== JSON.stringify(expected.verify)
        ) {
          throw Error(
            `browser-to-native transfer did not preserve resume parity: ${JSON.stringify(result)}`,
          );
        }
        const rejected =
          executionProfile === 'promise-methods'
            ? checkNativePromiseTransferFailures(browserExport)
            : executionProfile === 'for-in'
              ? checkNativeForInTransferFailures(browserExport)
              : undefined;
        console.log(
          JSON.stringify({
            profile: executionProfile,
            phase: importedIntoSqlite ? 'browserToSqlite' : 'browserToNative',
            result,
            rejected,
          }),
        );
      }
    }
  }
} finally {
  server.close();
  await rm(profile, { recursive: true, force: true, maxRetries: 3 });
}
