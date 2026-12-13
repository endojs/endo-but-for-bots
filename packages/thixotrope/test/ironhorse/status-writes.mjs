// @ts-check
import '@endo/init';
import harden from '@endo/harden';
import { writeSync } from 'node:fs';
import { readFile, readdir, readlink } from 'node:fs/promises';
import { relative } from 'node:path';
import { performance } from 'node:perf_hooks';
import process from 'node:process';
import { setTimeout as delay } from 'node:timers/promises';
import { isDeepStrictEqual } from 'node:util';

import { measureDeviceSample } from '../../scripts/device-sample.mjs';
import sampler from '../../scripts/sample-ironhorse-service.mjs';
import { connectLocalControl } from '../../src/control/local-control.js';
import { serveThixotrope } from '../../src/control/supervisor.js';
import { makeNodePowers } from '../../src/platform/node/powers.js';

if (process.platform !== 'linux') throw Error('Status sampling requires Linux');

const statePath = '/state/daemon';
const drainMs = 1000;
const encoder = new TextEncoder();
const makeCounts = () => ({
  hub: { writes: 0, bytes: 0 },
  sessions: { writes: 0, bytes: 0 },
  endpoint: { writes: 0, bytes: 0 },
  tables: { writes: 0, bytes: 0 },
  journal: { writes: 0, bytes: 0 },
  meta: { writes: 0, bytes: 0 },
  other: { writes: 0, bytes: 0 },
});
const gap = makeCounts();
const settling = makeCounts();
/** @type {ReturnType<typeof makeCounts> | undefined} */
let recording;

/**
 * @param {string} path
 * @param {string} payload
 */
const recordWrite = (path, payload) => {
  if (recording === undefined) return;
  const target = relative(statePath, path);
  let category = recording.other;
  if (target === 'hub.json') category = recording.hub;
  else if (/^workers\/[^/]+\/journal\.jsonl$/.test(target))
    category = recording.journal;
  else if (/^workers\/[^/]+\/meta\.json$/.test(target))
    category = recording.meta;
  else if (/^sessions\/[^/]+\/meta\.json$/.test(target))
    category = recording.sessions;
  else if (target === `workers/${'e'.repeat(32)}/tables.json`)
    category = recording.endpoint;
  else if (/^workers\/[^/]+\/tables\.json$/.test(target))
    category = recording.tables;
  category.writes += 1;
  category.bytes += encoder.encode(payload).byteLength;
};

const powers = makeNodePowers();
const { syncFiles } = powers;
/** @type {typeof powers} */
const observedPowers = harden({
  ...powers,
  syncFiles: harden({
    ...syncFiles,
    writeTextAtomic(path, payload, options) {
      syncFiles.writeTextAtomic(path, payload, options);
      recordWrite(path, payload);
    },
    appendTextDurable(path, payload) {
      syncFiles.appendTextDurable(path, payload);
      recordWrite(path, payload);
    },
  }),
});

/** @param {string} socketPath */
const findNativeListener = async socketPath => {
  const sockets = await readFile('/proc/self/net/unix', 'utf8');
  const inode = sampler.parseListener(sockets, socketPath);
  const children = (
    await readFile(`/proc/self/task/${process.pid}/children`, 'utf8')
  ).trim();
  if (!children) throw Error('Supervisor has no child processes');
  const listeners = await Promise.all(
    children.split(/\s+/).map(async pid => {
      await null;
      const proc = `/proc/${pid}`;
      try {
        const argv = (await readFile(`${proc}/cmdline`, 'utf8')).split('\0');
        if (!argv[1]?.endsWith('/adapter-process-entry.js')) return undefined;
        const dir = `${proc}/fd`;
        const links = await Promise.all(
          (await readdir(dir)).map(fd =>
            readlink(`${dir}/${fd}`).catch(error => {
              if (error.code !== 'ENOENT') throw error;
              return undefined;
            }),
          ),
        );
        if (links.includes(`socket:[${inode}]`)) return `${pid}:${inode}`;
      } catch (error) {
        if (/** @type {NodeJS.ErrnoException} */ (error).code !== 'ENOENT')
          throw error;
      }
      return undefined;
    }),
  );
  const match = listeners.find(Boolean);
  if (!match)
    throw Error('Native control adapter does not own the control socket');
  return match;
};

const supervisor = await serveThixotrope(observedPowers, statePath);
const { socketPath } = supervisor;
/** @typedef {Awaited<ReturnType<typeof connectLocalControl>>} Client */
/** @typedef {{workers: readonly {awake: boolean, pending: boolean, pendingSnapshot?: unknown}[]}} Status */
/** @param {(client: Client) => Promise<void>} operation */
const withClient = async operation => {
  const client = await connectLocalControl(powers, socketPath);
  try {
    await operation(client);
  } finally {
    await client.close();
    await client.closed;
  }
};

/**
 * @param {Client} client
 * @returns {Promise<Status>}
 */
const status = client => client.call('status');

let workerCount = 0;
const samples = [];
try {
  // Keep even the first listener check inside the supervisor cleanup boundary.
  // eslint-disable-next-line @jessie.js/safe-await-separator
  const listener = await findNativeListener(socketPath);
  /** @type {Status | undefined} */
  let baseline;
  // Avoid status traffic during the default idle delay.
  await delay(30_000);
  await withClient(async client => {
    await null;
    const deadline = performance.now() + 90_000;
    for (;;) {
      const remaining = deadline - performance.now();
      if (remaining <= 0)
        throw Error('Startup workers did not all settle asleep');
      const timeout = new AbortController();
      let current;
      try {
        // eslint-disable-next-line no-await-in-loop
        current = await Promise.race([
          status(client),
          delay(Math.ceil(remaining), undefined, {
            signal: timeout.signal,
          }).then(() => {
            throw Error('Status polling timed out');
          }),
        ]);
      } finally {
        timeout.abort();
      }
      if (
        Array.isArray(current.workers) &&
        current.workers.length > 0 &&
        current.workers.every(
          worker =>
            worker.awake === false &&
            worker.pending === false &&
            worker.pendingSnapshot === undefined,
        )
      ) {
        baseline = current;
        return;
      }
      // eslint-disable-next-line no-await-in-loop
      await delay(2000);
    }
  });
  if (baseline === undefined) throw Error('Missing sleeping worker baseline');
  workerCount = baseline.workers.length;

  // Drain the polling connection before checking for ongoing host writes.
  await delay(drainMs);
  recording = settling;
  await delay(drainMs);
  if (Object.values(settling).some(category => category.writes > 0))
    throw Error('Host writes continued after startup settling');
  recording = undefined;
  /** @param {Client} client */
  const checkStatus = async client => {
    const current = await status(client);
    if (!isDeepStrictEqual(current, baseline))
      throw Error('Status changed from the sleeping worker baseline');
  };

  for (const workload of /** @type {const} */ ([
    'control',
    'fresh',
    'shared',
    'shared',
    'fresh',
    'control',
  ])) {
    const counts = makeCounts();
    let calls = 0;
    let connections = 0;
    /** @param {Client} client */
    const query = async client => {
      await checkStatus(client);
      calls += 1;
    };
    /** @param {(client: Client) => Promise<void>} use */
    const connect = use =>
      withClient(async client => {
        connections += 1;
        await use(client);
      });
    try {
      // eslint-disable-next-line no-await-in-loop
      const deviceSample = await measureDeviceSample(async () => {
        await null;
        recording = counts;
        if (workload === 'fresh') {
          for (let i = 0; i < 4; i += 1) {
            // eslint-disable-next-line no-await-in-loop
            await connect(query);
          }
        } else if (workload === 'shared') {
          await connect(async client => {
            await null;
            for (let i = 0; i < 4; i += 1) {
              // eslint-disable-next-line no-await-in-loop
              await query(client);
            }
          });
        }
        await delay(drainMs / 2);
        const before = JSON.stringify(counts);
        await delay(drainMs / 2);
        if (JSON.stringify(counts) !== before)
          throw Error('Host writes continued during status settling');
      });
      samples.push({
        workload,
        calls,
        connections,
        ...counts,
        ...deviceSample,
      });
    } finally {
      recording = gap;
    }
  }
  recording = undefined;
  await withClient(checkStatus);
  if ((await findNativeListener(socketPath)) !== listener)
    throw Error('Native control listener changed during sampling');
} finally {
  await supervisor.close();
  await supervisor.stopped;
}

writeSync(
  1,
  `IH-STATUS ${JSON.stringify({ workerCount, nativeAdapter: true, samples, gap })}\n`,
);
