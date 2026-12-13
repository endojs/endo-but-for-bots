// @ts-check
import '@endo/init';
import { decodeBase64 } from '@endo/base64';
import { Fail, makeError, q, X } from '@endo/errors';
import { E } from '@endo/eventual-send';
import harden from '@endo/harden';
import { encodeHex } from '@endo/hex';
import { makeTcpNetLayer } from '@endo/ocapn/netlayer/tcp-testing';
import { syrupCodec } from '@endo/ocapn/syrup';
import { statSync, writeSync } from 'node:fs';
import { access, cp, mkdtemp } from 'node:fs/promises';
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

/** @typedef {Awaited<ReturnType<typeof makeThixotropeDaemon>>} Daemon */
/** @typedef {ReturnType<Daemon['getWorker']>} Vat */
/** @typedef {ReturnType<typeof makeMeasuredEngine>['timings']} Timings */
/** @typedef {{ answers: number[], inspections: number }} ReadResults */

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
/** @param {string} target @param {string} text */
const recordWrite = (target, text, append = false) => {
  if (storeCounts === undefined) return;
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
/** @param {string} trialPath */
const makeStore = trialPath =>
  makeFsStore(
    {
      paths: powers.paths,
      syncFiles: harden({
        ...syncFiles,
        writeTextAtomic: (path, text, options) => {
          syncFiles.writeTextAtomic(path, text, options);
          recordWrite(relative(trialPath, path), text);
        },
        appendTextDurable: (path, text) => {
          syncFiles.appendTextDurable(path, text);
          recordWrite(relative(trialPath, path), text, true);
        },
      }),
    },
    trialPath,
  );

const bootPaths = ['boot.js', 'worker-peer.js'].map(name =>
  fileURLToPath(new URL(`../dist-ironhorse/${name}`, import.meta.url)),
);
const start = async (trialPath = statePath) => {
  const store = makeStore(trialPath);
  const rawEngine = makeIronhorseEngine(powers, {
    workerBinary: '/app/worker',
    bootPaths,
    storePath: join(trialPath, 'heaps'),
  });
  const { engine, timings } = makeMeasuredEngine(rawEngine, powers.timers);
  const daemon = await makeThixotropeDaemon(powers, {
    store,
    engine,
    codec: syrupCodec,
    makeNetlayer: makeTcpNetLayer,
    idleSleepMs: undefined,
    snapshotEveryDeliveries: undefined,
  });
  return { daemon, store, timings };
};

/** @param {readonly Vat[]} vats */
const awakeCount = vats => vats.filter(vat => vat.isAwake()).length;

/**
 * @param {Workload} workload
 * @param {Daemon} daemon
 * @param {readonly Vat[]} vats
 * @param {Timings} timings
 * @param {(results: ReadResults) => Promise<void>} operation
 */
const measure = async (workload, daemon, vats, timings, operation) => {
  const beforeWorkers = daemon.inspectWorkers();
  const awakeBefore = awakeCount(vats);
  const before = timings();
  const counts = makeStoreCounts();
  /** @type {ReadResults} */
  const results = { answers: [], inspections: 0 };
  storeCounts = counts;
  const deviceSample = await measureDeviceSample(() =>
    operation(results),
  ).finally(() => {
    storeCounts = undefined;
  });
  const after = timings();
  const awakeAfter = awakeCount(vats);
  const afterWorkers = daemon.inspectWorkers();
  const workerTimings = vats.map(({ workerId }) => {
    const beforeRow = beforeWorkers.find(row => row.workerId === workerId);
    const afterRow = afterWorkers.find(row => row.workerId === workerId);
    if (beforeRow === undefined || afterRow === undefined) {
      throw makeError(X`Missing worker inspection row for ${q(workerId)}`);
    }
    return {
      workerId,
      before: beforeRow.timings,
      after: afterRow.timings,
    };
  });
  return {
    workload,
    ...deviceSample,
    awakeBefore,
    awakeAfter,
    ...results,
    wakes: after.wake.count - before.wake.count,
    deliveries: after.delivery.count - before.delivery.count,
    snapshots: after.snapshot.count - before.snapshot.count,
    workerTimings,
    store: counts,
  };
};

/** @param {{read: () => Promise<bigint>}} caller @param {readonly Vat[]} vats */
const readCounter = async (caller, vats) => {
  (await E(caller).read()) === 1n || Fail`Counter read did not return one`;
  // A reply can settle before its crank finishes processing outbound
  // frames. Queue an already-awake wake on each transport to drain them.
  awakeCount(vats) === vats.length ||
    Fail`Counter read did not wake both workers`;
  await Promise.all(vats.map(vat => vat.wake()));
  return 1;
};

/**
 * @param {{read: () => Promise<bigint>}} caller
 * @param {Daemon} daemon
 * @param {readonly Vat[]} vats
 * @param {Timings} timings
 */
const measureReads = (caller, daemon, vats, timings) =>
  measure('reads', daemon, vats, timings, async ({ answers }) => {
    for (let i = 0; i < sampleCount; i += 1) {
      // eslint-disable-next-line no-await-in-loop
      answers.push(await readCounter(caller, vats));
    }
  });

/** @typedef {Awaited<ReturnType<typeof measure>> & {
 *   extraPublications: number,
 *   extraBytes: number,
 *   hubBytesBefore: number,
 *   hubBytesAfter: number,
 *   verifiedPublications: number,
 *   verifiedCounter: number,
 * }} HubTrial */

/** @type {HubTrial[]} */
const hubTrials = [];

/** @param {string} name */
const publicationKey = name => encodeHex(textEncoder.encode(name));

/**
 * @param {number} extraPublications
 * @param {string} publication
 * @param {readonly string[]} workerIds
 */
const measureHubGrowth = async (extraPublications, publication, workerIds) => {
  const trialPath = await mkdtemp('/state/ironhorse-daemon-');
  await cp(statePath, trialPath, { recursive: true });
  const seedStore = makeStore(trialPath);
  const seed = seedStore.getHubState();
  const refId = seed.publications[publicationKey(publication)];
  (refId !== undefined && seed.refs[refId]?.dead === false) ||
    Fail`Fixture publication does not name a live reference`;
  const publications = { ...seed.publications };
  for (let i = 0; i < extraPublications; i += 1) {
    const key = publicationKey(
      `resident-read-fixture-${i.toString(16).padStart(4, '0')}`,
    );
    !Object.hasOwn(publications, key) ||
      Fail`Fixture publication name collides`;
    publications[key] = refId;
  }
  const extraBytes =
    textEncoder.encode(JSON.stringify(publications)).byteLength -
    textEncoder.encode(JSON.stringify(seed.publications)).byteLength;
  if (extraPublications > 0) {
    // The daemon restores these ordinary publication rows from the same
    // state file it replaces during the sample.
    seedStore.setHubState({ ...seed, publications });
  }

  const publicationNames = Object.keys(publications);
  /** @param {ReturnType<typeof makeStore>} store */
  const assertPublications = store => {
    const state = store.getHubState();
    (state.refs[refId]?.dead === false &&
      Object.keys(state.publications).length === publicationNames.length &&
      publicationNames.every(
        key => state.publications[key] === publications[key],
      )) ||
      Fail`Fixture publication state changed`;
  };
  const hubPath = join(trialPath, 'hub.json');

  const running = await start(trialPath);
  /** @type {HubTrial} */
  let trial;
  try {
    const vats = workerIds.map(id => running.daemon.getWorker(id));
    const caller = await running.daemon.lookup(publication);
    await readCounter(caller, vats);
    const { size: hubBytesBefore } = statSync(hubPath);
    assertPublications(running.store);
    const sample = await measureReads(
      caller,
      running.daemon,
      vats,
      running.timings,
    );
    const { size: hubBytesAfter } = statSync(hubPath);
    trial = {
      ...sample,
      extraPublications,
      extraBytes,
      hubBytesBefore,
      hubBytesAfter,
      verifiedPublications: 0,
      verifiedCounter: 0,
    };
    hubTrials.push(trial);
    assertPublications(running.store);
  } finally {
    await running.daemon.shutdown();
  }

  const restarted = await start(trialPath);
  try {
    assertPublications(restarted.store);
    const caller = await restarted.daemon.lookup(publication);
    const vats = workerIds.map(id => restarted.daemon.getWorker(id));
    await readCounter(caller, vats);
    assertPublications(restarted.store);
    trial.verifiedPublications = extraPublications;
    trial.verifiedCounter = 1;
  } finally {
    await restarted.daemon.shutdown();
  }
};

let { daemon, store, timings } = await start();
/** @type {Awaited<ReturnType<typeof measure>>[]} */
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
  awakeCount(vats) === 0 || Fail`Workers did not both sleep during setup`;
  await Promise.all(checkpointStates().map(assertCheckpoint));

  /** @param {Workload} workload @param {(results: ReadResults) => Promise<void>} operation */
  const observe = async (workload, operation) => {
    samples.push(await measure(workload, daemon, vats, timings, operation));
  };

  await observe('control', async () => {});
  await observe('asleep', waitQuietInterval);
  // The host can release answers after setup and wake a sleeping worker.
  // Keep those deliveries in the observation and reset before inspection.
  if (awakeCount(vats) > 0) await sleep();
  const initial = checkpointStates();
  await Promise.all(initial.map(assertCheckpoint));
  await observe('inspect', async results => {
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
      results.inspections += 1;
    }
  });
  await observe('firstRead', async ({ answers }) => {
    answers.push(await readCounter(caller, vats));
  });
  await observe('resident', waitQuietInterval);
  samples.push(await measureReads(caller, daemon, vats, timings));
  await observe('sleep', sleep);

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
  ({ daemon, store, timings } = await start());
  const restored = await daemon.lookup(publication);
  (await E(restored).read()) === 1n ||
    Fail`Published caller did not return one after restart`;
  await daemon.shutdown();
  const workerIds = vats.map(vat => vat.workerId);
  for (const extraPublications of [0, 128, 2048]) {
    // eslint-disable-next-line no-await-in-loop
    await measureHubGrowth(extraPublications, publication, workerIds);
  }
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
      writeSync(
        2,
        `Incomplete trial ${JSON.stringify({ samples, hubTrials })}\n`,
      );
  }
}
writeSync(
  1,
  `IH-DAEMON ${JSON.stringify({ samples, verifiedCounter: 1, hubTrials })}\n`,
);
