// @ts-check
import '@endo/init';
import { decodeBase64 } from '@endo/base64';
import { Fail, makeError, q, X } from '@endo/errors';
import { E } from '@endo/eventual-send';
import harden from '@endo/harden';
import { makeTcpNetLayer } from '@endo/ocapn/netlayer/tcp-testing';
import { syrupCodec } from '@endo/ocapn/syrup';
import { writeSync } from 'node:fs';
import { access, mkdtemp } from 'node:fs/promises';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

import { makeMeasuredEngine } from '../src/control/measured-engine.js';
import { makeThixotropeDaemon } from '../src/core/daemon.js';
import {
  callerSource,
  counterSource,
} from '../src/ironhorse/demo-counter-vats.js';
import { makeIronhorseEngine } from '../src/ironhorse/ironhorse-engine.js';
import { makeNodePowers } from '../src/platform/node/powers.js';
import { makeFsStore } from '../src/store/store-fs.js';
import { measureDeviceSample, waitQuietInterval } from './device-sample.mjs';

/** @import { WorkerMeta } from '../src/store/store.js' */

/** @typedef {'control' | 'asleep' | 'inspect' | 'firstRead' | 'resident' | 'reads' | 'sleep'} Workload */
const statePath = await mkdtemp('/state/ironhorse-daemon-');
const powers = makeNodePowers();
const { syncFiles } = powers;
const sampleCount = 5;
const textEncoder = new TextEncoder();
const makeStoreCounts = () => ({
  hub: { writes: 0, bytes: 0 },
  journal: { writes: 0, bytes: 0, appends: 0, gcAnswers: 0 },
  metadata: { writes: 0, bytes: 0 },
  other: { writes: 0, bytes: 0 },
});

/** @type {ReturnType<typeof makeStoreCounts> | undefined} */
let storeCounts;
/** @param {string} path @param {string} text */
const recordWrite = (path, text, append = false) => {
  if (storeCounts === undefined) return;
  const target = relative(statePath, path);
  let category = storeCounts.other;
  if (target === 'hub.json') {
    category = storeCounts.hub;
  } else if (/^workers\/[^/]+\/journal\.jsonl$/.test(target)) {
    category = storeCounts.journal;
    if (append) {
      storeCounts.journal.appends += 1;
      const { b64 } = JSON.parse(text);
      if (typeof b64 === 'string') {
        const reader = syrupCodec.makeReader(decodeBase64(b64));
        reader.enterRecord();
        if (reader.readSelectorAsString() === 'op:gc-answers') {
          storeCounts.journal.gcAnswers += 1;
        }
      }
    }
  } else if (/^workers\/[^/]+\/meta\.json$/.test(target)) {
    category = storeCounts.metadata;
  }
  category.writes += 1;
  category.bytes += textEncoder.encode(text).byteLength;
};
const makeStore = () =>
  makeFsStore(
    {
      paths: powers.paths,
      syncFiles: harden({
        ...syncFiles,
        writeTextAtomic: (path, text, options) => {
          syncFiles.writeTextAtomic(path, text, options);
          recordWrite(path, text);
        },
        appendTextDurable: (path, text) => {
          syncFiles.appendTextDurable(path, text);
          recordWrite(path, text, true);
        },
      }),
    },
    statePath,
  );

const rawEngine = makeIronhorseEngine(powers, {
  workerBinary: '/app/worker',
  bootPaths: ['boot.js', 'worker-peer.js'].map(name =>
    fileURLToPath(new URL(`../dist-ironhorse/${name}`, import.meta.url)),
  ),
  storePath: join(statePath, 'heaps'),
});
const { engine, timings } = makeMeasuredEngine(rawEngine, powers.timers);
const start = () => {
  const store = makeStore();
  return makeThixotropeDaemon(powers, {
    store,
    engine,
    codec: syrupCodec,
    makeNetlayer: makeTcpNetLayer,
    idleSleepMs: undefined,
    snapshotEveryDeliveries: undefined,
  }).then(daemon => ({ daemon, store }));
};

let { daemon, store } = await start();
/** @type {unknown[]} */
const samples = [];
let verified = false;
try {
  const counterVat = await daemon.createWorker({ debugLabel: 'counter' });
  const callerVat = await daemon.createWorker({ debugLabel: 'caller' });
  const counter = await counterVat.evaluate(counterSource);
  const caller = await callerVat.evaluate(callerSource, { counter });
  const publication = daemon.publish(caller);
  (await E(caller).incr()) === 1n || Fail`Counter did not reach one`;

  const vats = harden([callerVat, counterVat]);
  const awakeCount = () => vats.filter(vat => vat.isAwake()).length;
  const sleep = async () => {
    for (const vat of vats) {
      // eslint-disable-next-line no-await-in-loop
      await vat.sleep();
    }
  };
  const checkpointStates = () =>
    vats.map(({ workerId }) => {
      const workerStore = store.provideWorkerStore(workerId);
      return {
        workerId,
        ...workerStore.getMeta(),
        journalLength: workerStore.journalLength(),
        remaining: workerStore.readJournal().length,
      };
    });
  /**
   * @param {WorkerMeta & {workerId: string, journalLength: number, remaining: number}} row
   */
  const assertCheckpoint = async ({
    workerId,
    snapshot,
    pendingSnapshot,
    journalLength,
    remaining,
  }) => {
    if (
      snapshot?.token === undefined ||
      snapshot.cut !== journalLength ||
      journalLength <= 0 ||
      pendingSnapshot !== undefined ||
      remaining !== 0
    ) {
      throw makeError(
        X`Worker ${q(workerId)} has no fully published incremental checkpoint`,
      );
    }
    await access(
      join(statePath, 'heaps', 'snapshots', `${snapshot.ref}.sqlite`),
    );
  };

  await sleep();
  awakeCount() === 0 || Fail`Workers did not both sleep during setup`;
  await Promise.all(checkpointStates().map(assertCheckpoint));

  /** @type {number[]} */
  let answers = [];
  let inspections = 0;
  /** @param {Workload} workload @param {() => Promise<void>} operation */
  const measure = async (workload, operation) => {
    const awakeBefore = awakeCount();
    const before = timings();
    const counts = makeStoreCounts();
    answers = [];
    inspections = 0;
    storeCounts = counts;
    const deviceSample = await measureDeviceSample(operation).finally(() => {
      storeCounts = undefined;
    });
    const after = timings();
    samples.push({
      workload,
      ...deviceSample,
      awakeBefore,
      awakeAfter: awakeCount(),
      inspections,
      answers,
      wakes: after.wake.count - before.wake.count,
      deliveries: after.delivery.count - before.delivery.count,
      snapshots: after.snapshot.count - before.snapshot.count,
      store: counts,
    });
  };

  await measure('control', async () => {});
  await measure('asleep', waitQuietInterval);
  // The host can release answers after setup and wake a sleeping worker.
  // Keep those deliveries in the observation and reset before inspection.
  if (awakeCount() > 0) await sleep();
  const initial = checkpointStates();
  await Promise.all(initial.map(assertCheckpoint));
  await measure('inspect', async () => {
    for (let i = 0; i < sampleCount; i += 1) {
      const rows = daemon.inspectWorkers();
      (rows.length === initial.length &&
        initial.every(baseline =>
          rows.some(
            row =>
              row.workerId === baseline.workerId &&
              !row.awake &&
              row.journalLength === baseline.journalLength &&
              row.snapshot?.cut === baseline.snapshot?.cut &&
              row.snapshot?.ref === baseline.snapshot?.ref &&
              row.snapshot?.token === baseline.snapshot?.token &&
              row.pendingSnapshot === undefined,
          ),
        )) ||
        Fail`Inspection changed the sleeping workers or their checkpoints`;
      inspections += 1;
    }
  });
  const read = async () => {
    (await E(caller).read()) === 1n || Fail`Counter read did not return one`;
    answers.push(1);
    // A reply can settle before its crank finishes processing outbound
    // frames. Queue an already-awake wake on each transport to drain them.
    awakeCount() === vats.length ||
      Fail`Counter read did not wake both workers`;
    await Promise.all(vats.map(vat => vat.wake()));
  };
  await measure('firstRead', read);
  await measure('resident', waitQuietInterval);
  await measure('reads', async () => {
    for (let i = 0; i < sampleCount; i += 1) {
      // eslint-disable-next-line no-await-in-loop
      await read();
    }
  });
  await measure('sleep', sleep);

  const final = checkpointStates();
  await Promise.all(final.map(assertCheckpoint));
  final.every(({ snapshot }, index) => {
    const previous = initial[index].snapshot;
    return (
      snapshot?.cut !== undefined &&
      previous?.cut !== undefined &&
      snapshot.ref === previous.ref &&
      snapshot.token !== previous.token &&
      snapshot.cut > previous.cut
    );
  }) || Fail`Sleep did not advance both checkpoints on their original heaps`;

  await daemon.shutdown();
  ({ daemon, store } = await start());
  const restored = await daemon.lookup(publication);
  (await E(restored).read()) === 1n ||
    Fail`Published caller did not return one after restart`;
  verified = true;
} finally {
  try {
    await daemon.shutdown();
  } catch (error) {
    verified = false;
    throw error;
  } finally {
    // Preserve completed windows in the guest log even on assertion failure.
    if (!verified)
      writeSync(2, `Incomplete trial ${JSON.stringify(samples)}\n`);
  }
}
writeSync(1, `IH-DAEMON ${JSON.stringify({ samples, verifiedCounter: 1 })}\n`);
