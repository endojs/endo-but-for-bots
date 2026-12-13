// @ts-check
import '@endo/init';
import { encodeBase64 } from '@endo/base64';
import { E } from '@endo/eventual-send';
import { Far } from '@endo/far';
import harden from '@endo/harden';
import { encodeHex } from '@endo/hex';
import { frozenBytes } from '@endo/immutable-arraybuffer';
import { makeOcapn } from '@endo/ocapn';
import { syrupCodec } from '@endo/ocapn/syrup';
import { deepStrictEqual, equal, ok } from 'node:assert/strict';
import { constants } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rm, stat } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { isAbsolute, join, resolve } from 'node:path';
import process from 'node:process';
import { DatabaseSync } from 'node:sqlite';
import {
  setImmediate as waitTurn,
  setTimeout as waitDelay,
} from 'node:timers/promises';
import { fileURLToPath, pathToFileURL } from 'node:url';

import { makeDurableWorkerTransport } from '../src/core/durable-worker-transport.js';
import { makeIronhorseEngine } from '../src/ironhorse/ironhorse-engine.js';
import { makeIronhorseLimits } from '../src/ironhorse/ironhorse-limits.js';
import { makePipeNetwork } from '../src/net/pipe-network.js';
import { makeNodePowers } from '../src/platform/node/powers.js';
import { makeFsStore } from '../src/store/store-fs.js';

/** @import { WorkerEngine } from '../src/core/worker-engine.js' */
/** @import { ThixotropeWorkerShell } from '../src/core/worker-peer.js' */
/** @import { Client } from '@endo/ocapn/client/types' */

/** @typedef {{ t: 'f', b64: string }} Frame */
/** @typedef {{ b64: string, sequenceNumber: number }} NumberedFrame */
/** @typedef {{ inbound: Frame, outbound: NumberedFrame[], batch?: Frame[] }} Delivery */
/** @typedef {{ retainedEntries: number, counter: number }} Recovery */
/** @typedef {{ step: (count: number) => void, verify: () => Recovery }} Guest */
/** @typedef {{ fetch: (swissnum: Uint8Array) => Promise<ThixotropeWorkerShell> }} Bootstrap */

// Build thixotrope-ironhorse-worker in release mode and run bundle-ironhorse-worker.mjs
// before running this script with an absolute directory for the closed control seeds.
const [seedDirectory, ...extra] = process.argv.slice(2);
ok(
  seedDirectory && isAbsolute(seedDirectory) && extra.length === 0,
  'Usage: node packages/thixotrope/scripts/measure-ironhorse-arrays.mjs /absolute/seed-directory',
);
const packagePath = fileURLToPath(new URL('../', import.meta.url));
const workerBinary = resolve(
  process.env.THIXOTROPE_IRONHORSE_WORKER ??
    join(packagePath, '../../target/release/thixotrope-ironhorse-worker'),
);
const bootPaths = ['boot.js', 'worker-peer.js'].map(name =>
  resolve(
    process.env.THIXOTROPE_BOOT_DIR ?? join(packagePath, 'dist-ironhorse'),
    name,
  ),
);
const powers = makeNodePowers();
// Guest evaluation builds the retained array under the crank budget.
const limits = makeIronhorseLimits({ crankBudget: 100_000_000n });
const workerId = 'a'.repeat(32);
const retainedEntries = 100_000;
const shellName = frozenBytes(new TextEncoder().encode('shell'));
const workloads = harden([
  { name: 'empty', counts: [0, 0, 0, 0] },
  { name: 'populated', counts: [3, 3, 3, 3] },
  { name: 'alternating', counts: [0, 3, 0, 3] },
]);
const guestSource = `
(() => {
  const retained = [];
  for (let i = 0; i < ${retainedEntries}; i += 1) {
    retained[i] = { marker: i };
  }
  let counter = 0;
  return Far('ArrayCheckpointFixture', {
    step: count => {
      counter += 1;
      if (count === 0) return;
      if (count !== 3) throw Error('Unexpected outbound batch size');
      E.sendOnly(recorder).mark('sync', counter);
      Promise.resolve()
        .then(() => E.sendOnly(recorder).mark('job', counter))
        .then(() => E.sendOnly(recorder).mark('nested', counter));
    },
    verify: () => {
      if (retained.length !== ${retainedEntries}) {
        throw Error('Restored array length differs');
      }
      for (let i = 0; i < retained.length; i += 1) {
        if (retained[i]?.marker !== i) {
          throw Error('Restored array entry differs at ' + i);
        }
      }
      return harden({ counter, retainedEntries: retained.length });
    },
  });
})()
`;

/** @param {string} path */
const sizeIfPresent = async path => {
  const info = await stat(path).catch(error => {
    if (/** @type {NodeJS.ErrnoException} */ (error).code === 'ENOENT') {
      return undefined;
    }
    throw error;
  });
  return info?.size;
};

/**
 * @template T
 * @param {Promise<T>} reply
 * @param {string} operation
 */
const waitForReply = (reply, operation) => {
  const controller = new AbortController();
  const deadline = waitDelay(limits.requestTimeoutMs, undefined, {
    signal: controller.signal,
  }).then(() => {
    throw Error(`Timed out waiting for ${operation}`);
  });
  return Promise.race([reply, deadline]).finally(() => controller.abort());
};

/** @param {string} path */
const readSections = path => {
  // Only open fully folded databases. An ordinary read-only SQLite connection
  // can create sidecars, which would change the following reopen's workload.
  const image = pathToFileURL(path);
  image.searchParams.set('immutable', '1');
  const db = new DatabaseSync(image, { readOnly: true });
  try {
    const read = db.prepare('SELECT bytes FROM small_sections WHERE id = ?');
    const meter = read.get(5)?.bytes;
    const arrays = read.get(6)?.bytes;
    ok(meter instanceof Uint8Array && arrays instanceof Uint8Array);
    return {
      meterHex: encodeHex(meter),
      arrayBytes: arrays.byteLength,
      arraySha256: powers.hashes.sha256Hex(arrays),
    };
  } finally {
    db.close();
  }
};

/** @param {{ name: string, counts: readonly number[] }} workload */
const measureArrays = async ({ name, counts }) => {
  const statePath = await mkdtemp(join(tmpdir(), 'thix-array-checkpoint-'));
  const storePath = join(statePath, 'heaps');
  const processes = powers.processes;
  let workerProfile = '';
  /** @type {Delivery[] | undefined} */
  let deliveries;
  /** @type {Delivery | undefined} */
  let current;
  /** @type {number | undefined} */
  let walBytes;
  const rawEngine = makeIronhorseEngine(
    {
      ...powers,
      processes: harden({
        ...processes,
        spawn: (executable, args, options) => {
          if (!args.includes('--lock-state')) {
            workerProfile = args[1];
          }
          return processes.spawn(executable, args, options);
        },
      }),
    },
    { workerBinary, bootPaths, storePath, ...limits },
  );
  /** @param {unknown} ref */
  const heapPath = ref => {
    ok(typeof ref === 'string' && /^[a-f0-9]{64}$/.test(ref));
    return join(storePath, 'snapshots', `${ref}.sqlite`);
  };
  /** @type {WorkerEngine} */
  const engine = harden({
    ...rawEngine,
    start: async options => {
      const incarnation = await rawEngine.start({
        ...options,
        onOutboundBatch: frames => {
          if (current !== undefined) {
            equal(current.batch, undefined, 'One native batch per delivery');
            current.batch = frames.map(({ t, b64 }) => {
              ok(t === 'f' && typeof b64 === 'string');
              return { t, b64 };
            });
          }
          options.onOutboundBatch?.(frames);
        },
      });
      ok(incarnation.checkpointToken, 'Expected incremental worker');
      return harden({
        ...incarnation,
        deliver: message => {
          const captured = deliveries;
          if (captured === undefined) return incarnation.deliver(message);
          const { t, b64 } = message;
          ok(t === 'f' && typeof b64 === 'string');
          /** @type {Delivery} */
          const delivery = { inbound: { t, b64 }, outbound: [] };
          current = delivery;
          return incarnation
            .deliver(message)
            .then(() => {
              ok(delivery.batch !== undefined, 'Missing native outbound batch');
              deepStrictEqual(
                delivery.outbound.map(frame => ({ t: 'f', b64: frame.b64 })),
                delivery.batch,
                'Transport changed outbound bytes or order',
              );
              captured.push(delivery);
            })
            .finally(() => {
              current = undefined;
            });
        },
        snapshot: async (prepare, sleeping) => {
          const ref = await incarnation.snapshot(prepare, sleeping);
          if (options.snapshot !== null) {
            walBytes = await sizeIfPresent(`${heapPath(ref)}-wal`);
          }
          return ref;
        },
      });
    },
  });
  /** @type {(() => Promise<void>) | undefined} */
  let release;
  /** @type {ReturnType<typeof makeDurableWorkerTransport> | undefined} */
  let transport;
  /** @type {Awaited<ReturnType<typeof makeOcapn>> | undefined} */
  let client;
  try {
    ok(engine.acquireStore);
    release = await engine.acquireStore(statePath);
    const store = makeFsStore(powers, statePath).provideWorkerStore(workerId);
    const pipe = makePipeNetwork({
      codec: syrupCodec,
      workerId,
      role: 'host',
      send: bytes => {
        ok(transport?.write(bytes), 'Host frame was refused');
      },
    });
    let receivedSequence = 0;
    transport = makeDurableWorkerTransport(powers, {
      workerId,
      store,
      engine,
      debugLabel: name,
      onFrame: () => {
        throw Error('Expected native batches');
      },
      onFrames: frames => {
        for (const { bytes, sequenceNumber } of frames) {
          current?.outbound.push({ b64: encodeBase64(bytes), sequenceNumber });
          if (sequenceNumber > receivedSequence) {
            equal(sequenceNumber, receivedSequence + 1);
            receivedSequence = sequenceNumber;
            pipe.deliver(bytes);
          }
        }
      },
    });
    client = await makeOcapn({
      randomBytes: powers.random.randomBytes,
      codec: syrupCodec,
      network: pipe.network,
      logger: powers.logging,
      enableImportCollection: false,
      debugLabel: 'array-checkpoint-host',
    });
    const session = await /** @type {Client<Bootstrap>} */ (
      /** @type {unknown} */ (client)
    ).provideSession(pipe.peerLocation);
    const shell = await waitForReply(
      E(session.getBootstrap()).fetch(shellName),
      'worker shell',
    );
    /** @type {Array<[string, number]>} */
    const markers = [];
    const recorder = Far('ArrayCheckpointRecorder', {
      /**
       * @param {string} mark
       * @param {number} counter
       */
      mark: (mark, counter) => {
        markers.push([mark, counter]);
      },
    });
    const guest = /** @type {Guest} */ (
      await waitForReply(
        E(shell).evaluate(guestSource, { recorder }),
        'fixture creation',
      )
    );
    await waitTurn();
    await transport.sleep();
    equal(transport.isAwake(), false);
    const { snapshot, outboundBase } = store.getMeta();
    ok(snapshot?.token && outboundBase === receivedSequence);
    deepStrictEqual(store.readJournal(), []);
    const path = heapPath(snapshot.ref);
    equal(
      await sizeIfPresent(`${path}-wal`),
      undefined,
      'Seed heap must be folded',
    );
    const seed = {
      token: snapshot.token,
      cut: snapshot.cut,
      outboundBase,
      ...readSections(path),
    };
    equal(
      await sizeIfPresent(`${path}-wal`),
      undefined,
      'Seed heap must remain folded',
    );
    await copyFile(
      path,
      join(seedDirectory, `${name}.sqlite`),
      constants.COPYFILE_EXCL,
    );
    const cycles = [];
    for (const expectedFrames of counts) {
      const counter = cycles.length + 1;
      const previous = cycles.at(-1)?.replay.checkpoint ?? seed;
      deliveries = [];
      E.sendOnly(guest).step(expectedFrames);
      // The host schedules sends through eventual-send and the pipe's writer.
      // Wait a turn for the journal append and use wake as the delivery barrier.
      // eslint-disable-next-line no-await-in-loop
      await waitTurn();
      // eslint-disable-next-line no-await-in-loop
      await transport.wake();
      // eslint-disable-next-line no-await-in-loop
      await waitTurn();
      equal(deliveries.length, 1, 'Expected one live OCapN delivery');
      const [live] = deliveries;
      equal(live.outbound.length, expectedFrames);
      deepStrictEqual(store.readJournal(), [{ b64: live.inbound.b64 }]);
      const expectedMarkers =
        expectedFrames === 0
          ? []
          : ['sync', 'job', 'nested'].map(mark => [mark, counter]);
      deepStrictEqual(markers.splice(0), expectedMarkers, 'Live marker order');

      deliveries = [];
      // eslint-disable-next-line no-await-in-loop
      await transport.crash();
      equal(transport.isAwake(), false);
      // eslint-disable-next-line no-await-in-loop
      await transport.wake();
      equal(deliveries.length, 1, 'Expected one replayed journal frame');
      const [replayed] = deliveries;
      deepStrictEqual(
        replayed,
        live,
        'Replay changed the input, output or sequence',
      );
      // eslint-disable-next-line no-await-in-loop
      await waitTurn();
      deepStrictEqual(markers, [], 'Replay duplicated a live effect');

      walBytes = undefined;
      // eslint-disable-next-line no-await-in-loop
      await transport.sleep();
      equal(transport.isAwake(), false);
      ok(walBytes !== undefined, 'Missing WAL observation before worker close');
      const meta = store.getMeta();
      ok(meta.snapshot?.token && meta.snapshot.token !== previous.token);
      equal(meta.snapshot.ref, snapshot.ref);
      equal(meta.snapshot.cut, previous.cut + 1);
      equal(meta.outboundBase, previous.outboundBase + expectedFrames);
      deepStrictEqual(store.readJournal(), []);
      // eslint-disable-next-line no-await-in-loop
      const walAfterClose = await sizeIfPresent(`${path}-wal`);
      equal(walAfterClose, undefined, 'Checkpoint must be folded after close');
      cycles.push({
        expectedFrames,
        inbound: live.inbound,
        live: { outbound: live.outbound },
        replay: {
          outbound: replayed.outbound,
          checkpoint: {
            token: meta.snapshot.token,
            cut: meta.snapshot.cut,
            outboundBase: meta.outboundBase,
            walBytes,
            ...readSections(path),
          },
        },
      });
    }
    deliveries = undefined;
    const recovered = await waitForReply(
      E(guest).verify(),
      'retained array check',
    );
    deepStrictEqual(
      { ...recovered },
      { counter: counts.length, retainedEntries },
      'The final guest read must account for every input and retained entry',
    );
    return { name, workerProfile, seed, cycles, recovered };
  } finally {
    try {
      try {
        client?.shutdown();
      } finally {
        await transport?.retire();
      }
    } finally {
      try {
        await release?.();
      } finally {
        await rm(statePath, { recursive: true, force: true });
      }
    }
  }
};

await mkdir(seedDirectory, { recursive: true });
const [workerSha256, ...bootSha256] = await Promise.all(
  [workerBinary, ...bootPaths].map(path => powers.hashes.sha256File(path)),
);
const results = [];
for (const workload of workloads) {
  // eslint-disable-next-line no-await-in-loop, @jessie.js/safe-await-separator
  const result = await measureArrays(workload);
  results.push(result);
}
process.stdout.write(
  `${JSON.stringify({ workerSha256, bootSha256, retainedEntries, limits, workloads: results }, null, 2)}\n`,
);
