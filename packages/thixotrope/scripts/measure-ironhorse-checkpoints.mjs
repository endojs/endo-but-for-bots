// @ts-check
import '@endo/init';
import { encodeBase64 } from '@endo/base64';
import { Fail, q } from '@endo/errors';
import harden from '@endo/harden';
import { execFile } from 'node:child_process';
import { writeSync } from 'node:fs';
import {
  access,
  mkdtemp,
  readFile,
  rm,
  stat,
  writeFile,
} from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { performance } from 'node:perf_hooks';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

import { makeDurableWorkerTransport } from '../src/core/durable-worker-transport.js';
import { makeIronhorseEngine } from '../src/ironhorse/ironhorse-engine.js';
import { makeNodePowers } from '../src/platform/node/powers.js';
import { makeFsStore } from '../src/store/store-fs.js';

/** @import { PlatformPowers } from '../src/platform/powers.js' */

/** @typedef {'control' | 'idle' | 'resident' | 'clean' | 'scalar' | 'sparse'} Workload */

// From the repository root:
//   cargo build --locked --release -p thixotrope-ironhorse-worker
//   node packages/thixotrope/scripts/measure-ironhorse-checkpoints.mjs
// Both modes use the same worker. Each reports five scalar-mutation samples
// after an untimed bootstrap, first checkpoint, and wake in a fresh directory.
// A separate incremental case measures five wake/sleep cycles without delivery
// on a published heap.
// In the write-measurement guest, pass --device-writes <legacy|incremental> <16|100>.
const workerBinary = fileURLToPath(
  new URL(
    '../../../target/release/thixotrope-ironhorse-worker',
    import.meta.url,
  ),
);
const basePowers = makeNodePowers();
const sampleCount = 5;
const workerId = 'b'.repeat(32);
const counterReplies = harden(
  Array.from({ length: sampleCount + 1 }, (_, count) =>
    encodeBase64(Uint8Array.of(count)),
  ),
);
const guestWorkerBinary = '/app/worker';
const guestStateRoot = '/state';
const guestWorkloads = harden(
  /** @type {const} */ ([
    'control',
    'idle',
    'resident',
    'clean',
    'scalar',
    'sparse',
  ]),
);
const quietMs = 25_000;
const runCommand = promisify(execFile);

const readDeviceCounters = async () => {
  await runCommand('sync', ['-f', guestStateRoot]);
  const deadline = performance.now() + 5_000;
  for (;;) {
    const fields = (await readFile('/sys/block/vda/stat', 'utf8'))
      .trim()
      .split(/\s+/);
    // Linux fields 5, 7, 9 and 16 are completed writes, written sectors,
    // I/O in progress and completed flushes.
    const values = [4, 6, 8, 15].map(index => fields[index]);
    if (!values.every(value => /^\d+$/.test(value))) {
      throw Error('Missing vda block counters');
    }
    const [writes, sectors, inFlight, flushes] = values.map(BigInt);
    if (inFlight === 0n) return { writes, sectors, flushes };
    if (performance.now() >= deadline) throw Error('vda did not drain');
    await delay(10);
  }
};

/** @param {bigint} value */
const jsonCount = value => {
  if (value > BigInt(Number.MAX_SAFE_INTEGER)) {
    throw Error('vda counter cannot be represented exactly in the result');
  }
  return Number(value);
};

/** @param {() => Promise<void>} operation */
const measureDeviceSample = async operation => {
  const before = await readDeviceCounters();
  const started = performance.now();
  await operation();
  const elapsedMs = performance.now() - started;
  const after = await readDeviceCounters();
  if (
    after.sectors < before.sectors ||
    after.writes < before.writes ||
    after.flushes < before.flushes ||
    (after.sectors > before.sectors && after.writes === before.writes)
  ) {
    throw Error('Inconsistent vda block counters');
  }
  return {
    sectorsBefore: jsonCount(before.sectors),
    sectorsAfter: jsonCount(after.sectors),
    writesBefore: jsonCount(before.writes),
    writesAfter: jsonCount(after.writes),
    flushesBefore: jsonCount(before.flushes),
    flushesAfter: jsonCount(after.flushes),
    elapsedMs,
  };
};

const waitQuietInterval = async () => {
  const end = performance.now() + quietMs;
  for (
    let remaining = quietMs;
    remaining > 0;
    remaining = end - performance.now()
  ) {
    await delay(Math.ceil(remaining));
  }
};

// The device workload uses a nonzero scalar seed, plus a different interior
// byte for each sparse edit. The verification commands only read guest state.
const verifyPristine = 0;
const increment = 1;
const verifyEdited = 2;
const firstSparseEdit = 3;
/** @param {number} payloadMiB */
const deviceBoot = payloadMiB => {
  const bytes = payloadMiB * 1024 ** 2;
  const commands = Array.from(
    { length: firstSparseEdit + sampleCount },
    (_, i) => encodeBase64(Uint8Array.of(i)),
  );
  const offsets = Array.from({ length: sampleCount }, (_, i) =>
    Math.floor((bytes * (i + 1)) / (sampleCount + 1)),
  );
  const replies = [
    ...counterReplies,
    encodeBase64(Uint8Array.of(sampleCount + 1)),
  ];
  return `
const payload = new Uint8Array(${bytes});
payload[0] = 7;
payload[payload.length - 1] = 9;
const commands = ${JSON.stringify(commands)};
const offsets = ${JSON.stringify(offsets)};
const replies = ${JSON.stringify(replies)};
let counter = 0;
globalThis.thixotropeDispatch = text => {
  const { t, b64 } = JSON.parse(text);
  if (t !== 'f') return;
  const command = commands.indexOf(b64);
  if (command === ${increment}) {
    counter += 1;
  } else if (command >= ${firstSparseEdit}) {
    const i = command - ${firstSparseEdit};
    const offset = offsets[i];
    if (payload[offset] !== 0) throw Error('Sparse edit did not target an untouched byte');
    payload[offset] = i + 1;
  } else if (command === ${verifyPristine} || command === ${verifyEdited}) {
    if (payload.length !== ${bytes} || payload[0] !== 7 || payload[payload.length - 1] !== 9) {
      throw Error('Restored payload length or endpoints changed');
    }
    for (let i = 0; i < offsets.length; i += 1) {
      const offset = offsets[i];
      const expected = command === ${verifyEdited} ? i + 1 : 0;
      if (payload[offset] !== expected || payload[offset - 1] !== 0 || payload[offset + 1] !== 0) {
        throw Error('Restored sparse payload differs at offset ' + offset);
      }
    }
  } else {
    throw Error('Unknown benchmark command');
  }
};
globalThis.thixotropeTakeOutbound = () => [{ t: 'f', b64: replies[counter] }];
`;
};

/** @param {number[]} samples */
const timings = samples => ({
  median: samples.toSorted((a, b) => a - b)[Math.floor(samples.length / 2)],
  samples,
});

/**
 * @param {number} payloadMiB
 * @param {'legacy' | 'incremental'} mode
 * @param {Workload} [workload]
 * @param {boolean} [device]
 */
const measure = async (
  payloadMiB,
  mode,
  workload = 'scalar',
  device = false,
) => {
  const statePath = await mkdtemp(
    join(device ? guestStateRoot : tmpdir(), 'thix-checkpoints-'),
  );
  let heapCopies = 0;
  let heapHashes = 0;
  let workerStarts = 0;
  let snapshotRequests = 0;
  let metadataAndJournalWrites = 0;
  /** @type {(() => Promise<void>) | undefined} */
  let release;

  try {
    /** @param {string} [text] */
    const countSnapshotRequest = text => {
      if (text === undefined) return;
      const { op } = JSON.parse(text);
      // The legacy snapshot path closes SQLite before copying the database.
      if (op === 'checkpoint' || op === 'close') snapshotRequests += 1;
    };
    /** @type {PlatformPowers['processes']} */
    const processes = harden({
      ...basePowers.processes,
      spawn: (executable, args, options) => {
        const child = basePowers.processes.spawn(executable, args, options);
        if (!args.includes('--lock-state')) {
          workerStarts += 1;
          return harden({
            ...child,
            input: fd => {
              const input = child.input(fd);
              if (fd !== 0 || input === undefined) return input;
              return harden({
                write: text => {
                  countSnapshotRequest(text);
                  input.write(text);
                },
                end: text => {
                  countSnapshotRequest(text);
                  input.end(text);
                },
              });
            },
          });
        }
        if (mode === 'incremental') return child;
        // Hide the helper capability so the host selects the pinned legacy
        // protocol. The native executable and delivery protocol stay the same.
        return harden({
          ...child,
          lines: fd =>
            fd !== 2
              ? child.lines(fd)
              : {
                  async *[Symbol.asyncIterator]() {
                    for await (const line of child.lines(fd)) {
                      const message = JSON.parse(line);
                      if (message.op === 'locked') {
                        delete message.incremental;
                        yield JSON.stringify(message);
                      } else {
                        yield line;
                      }
                    }
                  },
                },
        });
      },
    });
    /** @type {PlatformPowers['files']} */
    const files = harden({
      ...basePowers.files,
      copyFile: (source, destination) => {
        if (source.endsWith('.sqlite')) heapCopies += 1;
        return basePowers.files.copyFile(source, destination);
      },
    });
    /** @type {PlatformPowers['hashes']} */
    const hashes = harden({
      ...basePowers.hashes,
      sha256File: path => {
        if (path.endsWith('.sqlite')) heapHashes += 1;
        return basePowers.hashes.sha256File(path);
      },
    });

    const bootPath = join(statePath, 'boot.js');
    await writeFile(
      bootPath,
      device
        ? deviceBoot(payloadMiB)
        : `
const payload = new Uint8Array(${payloadMiB * 1024 ** 2});
payload[0] = 7;
payload[payload.length - 1] = 9;
const replies = ${JSON.stringify(counterReplies)};
let counter = 0;
globalThis.thixotropeDispatch = text => {
  const { t, b64 } = JSON.parse(text);
  if (t === 'f' && b64 !== replies[0]) counter += 1;
};
globalThis.thixotropeTakeOutbound = () => {
  if (payload[0] !== 7 || payload[payload.length - 1] !== 9) {
    throw Error('Retained payload endpoints changed');
  }
  return [{ t: 'f', b64: replies[counter] }];
};
`,
    );
    const engine = makeIronhorseEngine(
      { ...basePowers, files, hashes, processes },
      {
        workerBinary: device ? guestWorkerBinary : workerBinary,
        bootPaths: [bootPath],
        storePath: join(statePath, 'heaps'),
      },
    );
    const { acquireStore } = engine;
    if (!acquireStore) throw Error('IronHorse requires store ownership');
    release = await acquireStore(statePath);
    const workerPath = join(statePath, 'workers', workerId);
    const metaPath = join(workerPath, 'meta.json');
    const journalPath = join(workerPath, 'journal.jsonl');
    const { syncFiles } = basePowers;
    /** @param {string} path */
    const countStateWrite = path => {
      if (path === metaPath || path === journalPath) {
        metadataAndJournalWrites += 1;
      }
    };
    const store = makeFsStore(
      {
        ...basePowers,
        syncFiles: harden({
          ...syncFiles,
          writeTextAtomic: (path, text, options) => {
            countStateWrite(path);
            syncFiles.writeTextAtomic(path, text, options);
          },
          appendTextDurable: (path, text) => {
            countStateWrite(path);
            syncFiles.appendTextDurable(path, text);
          },
        }),
      },
      statePath,
    ).provideWorkerStore(workerId);
    /** @type {number[]} */
    const replies = [];
    const transport = makeDurableWorkerTransport(basePowers, {
      engine,
      store,
      workerId,
      onFrame: bytes => replies.push(bytes[0]),
    });
    /** @param {number} expected */
    const checkCounter = expected => {
      (replies.length === 1 && replies[0] === expected) ||
        Fail`Expected counter ${q(expected)}, received ${q(replies)}`;
      replies.length = 0;
    };

    await transport.wake();
    checkCounter(0);
    if (device || workload === 'idle') {
      // Seed the guest counter and journal cut outside the measurement.
      transport.write(Uint8Array.of(1), '1') ||
        Fail`Worker refused the initial counter increment`;
      await transport.wake();
      checkCounter(1);
    }
    await transport.sleep();
    if (!device && workload === 'scalar') await transport.wake();
    const { snapshot, pendingSnapshot } = store.getMeta();
    const ref = snapshot?.ref;
    if (typeof ref !== 'string') throw Error('Missing warmup snapshot');
    const { size: imageBytes } = await stat(
      join(statePath, 'heaps', 'snapshots', `${ref}.sqlite`),
    );
    if (device) {
      /** @param {number} cut */
      const checkPublishedCut = cut => {
        const meta = store.getMeta();
        (meta.snapshot?.cut === cut &&
          (mode === 'incremental') ===
            (typeof meta.snapshot.token === 'string') &&
          meta.pendingSnapshot === undefined &&
          meta.failure === undefined &&
          syncFiles.readText(journalPath) ===
            `${JSON.stringify({ base: cut })}\n`) ||
          Fail`Expected a published checkpoint with an empty journal at cut ${q(cut)}`;
      };
      /** @param {number} byte @param {number} cut @param {number} expected */
      const deliver = async (byte, cut, expected) => {
        transport.write(Uint8Array.of(byte), String(cut)) ||
          Fail`Worker refused input at cut ${q(cut)}`;
        await transport.wake();
        checkCounter(expected);
      };
      checkPublishedCut(1);
      if (workload === 'resident') await transport.wake();
      heapCopies = 0;
      heapHashes = 0;
      workerStarts = 0;
      snapshotRequests = 0;
      metadataAndJournalWrites = 0;
      let finalCut = 1;
      let verifiedCounter = 1;
      const samples = [];
      const quiet =
        workload === 'control' ||
        workload === 'idle' ||
        workload === 'resident';
      if (quiet) {
        const resident = workload === 'resident';
        transport.isAwake() === resident ||
          Fail`Unexpected initial worker state`;
        samples.push(
          await measureDeviceSample(async () => {
            if (workload !== 'control') await waitQuietInterval();
          }),
        );
        (transport.isAwake() === resident && replies.length === 0) ||
          Fail`The worker changed state during a quiet sample`;
      } else {
        for (let sample = 0; sample < sampleCount; sample += 1) {
          (!transport.isAwake() && replies.length === 0) ||
            Fail`The worker must start each cycle asleep`;
          samples.push(
            await measureDeviceSample(async () => {
              await transport.wake();
              replies.length === 0 || Fail`Wake replayed a checkpointed input`;
              if (workload === 'scalar') {
                finalCut += 1;
                verifiedCounter += 1;
                await deliver(increment, finalCut, verifiedCounter);
              } else if (workload === 'sparse') {
                finalCut += 1;
                await deliver(
                  firstSparseEdit + sample,
                  finalCut,
                  verifiedCounter,
                );
              }
              await transport.sleep();
            }),
          );
          !transport.isAwake() || Fail`The worker must end each cycle asleep`;
          checkPublishedCut(finalCut);
        }
      }
      const result = {
        payloadMiB,
        mode,
        workload,
        imageBytes,
        samples,
        heapCopies,
        heapHashes,
        workerStarts,
        snapshotRequests,
        metadataAndJournalWrites,
        finalCut,
        verifiedCounter,
      };
      // A resident quiet sample ends awake. Close it outside the measurement
      // so the verification always runs in a new incarnation.
      if (workload === 'resident') await transport.sleep();
      checkPublishedCut(finalCut);
      await transport.wake();
      replies.length === 0 ||
        Fail`Verification wake replayed checkpointed input`;
      await deliver(
        workload === 'sparse' ? verifyEdited : verifyPristine,
        finalCut + 1,
        verifiedCounter,
      );
      await transport.retire();
      return result;
    }
    if (workload === 'idle') {
      (typeof snapshot?.token === 'string' &&
        snapshot.cut === 1 &&
        pendingSnapshot === undefined) ||
        Fail`Idle case requires a published token at journal cut one`;
      (snapshotRequests === 1 && workerStarts === 1) ||
        Fail`Initial sleep recorded ${q(snapshotRequests)} snapshot requests and ${q(workerStarts)} worker starts; expected one of each`;
      metadataAndJournalWrites > 0 ||
        Fail`Idle warmup did not record any metadata or journal writes`;
    }
    /**
     * @param {number} expected
     * @param {number} hubSequence
     */
    const readCounter = async (expected, hubSequence) => {
      // The input byte 0 requests a counter read without incrementing.
      transport.write(Uint8Array.of(0), String(hubSequence)) ||
        Fail`Worker refused the final counter read`;
      await transport.wake();
      checkCounter(expected);
    };
    heapCopies = 0;
    heapHashes = 0;
    workerStarts = 0;
    snapshotRequests = 0;
    metadataAndJournalWrites = 0;

    const sleepMs = [];
    const wakeMs = [];
    if (workload === 'idle') {
      const metadata = syncFiles.readText(metaPath);
      const journal = syncFiles.readText(journalPath);
      for (let sample = 0; sample < sampleCount; sample += 1) {
        const startWake = performance.now();
        // eslint-disable-next-line no-await-in-loop
        await transport.wake();
        wakeMs.push(performance.now() - startWake);
        (transport.isAwake() && replies.length === 0) ||
          Fail`Idle wake did not start cleanly`;
        const startSleep = performance.now();
        // eslint-disable-next-line no-await-in-loop
        await transport.sleep();
        sleepMs.push(performance.now() - startSleep);
        (!transport.isAwake() && replies.length === 0) ||
          Fail`Idle sleep did not stop cleanly`;
        (metadataAndJournalWrites === 0 &&
          syncFiles.readText(metaPath) === metadata &&
          syncFiles.readText(journalPath) === journal) ||
          Fail`Idle wake/sleep changed the published metadata or journal`;
      }
    } else {
      for (let sample = 1; sample <= sampleCount; sample += 1) {
        transport.write(Uint8Array.of(sample), String(sample)) ||
          Fail`Worker refused sample ${q(sample)}`;
        // eslint-disable-next-line no-await-in-loop
        await transport.wake();
        checkCounter(sample);
        const startSleep = performance.now();
        // eslint-disable-next-line no-await-in-loop
        await transport.sleep();
        sleepMs.push(performance.now() - startSleep);
        const startWake = performance.now();
        // eslint-disable-next-line no-await-in-loop
        await transport.wake();
        wakeMs.push(performance.now() - startWake);
      }
      await readCounter(sampleCount, sampleCount + 1);
    }

    const expectedHeapOperations = mode === 'legacy' ? sampleCount * 2 : 0;
    const expectedStarts = mode === 'legacy' ? sampleCount * 2 : sampleCount;
    const expectedSnapshots = workload === 'idle' ? 0 : sampleCount;
    (heapCopies === expectedHeapOperations &&
      heapHashes === expectedHeapOperations &&
      workerStarts === expectedStarts &&
      snapshotRequests === expectedSnapshots) ||
      Fail`${q(mode)} ${q(workload)} recorded ${q(heapCopies)} heap copies, ${q(heapHashes)} heap hashes, ${q(workerStarts)} worker starts, and ${q(snapshotRequests)} snapshot requests; expected ${q(expectedHeapOperations)} copies and hashes, ${q(expectedStarts)} starts, and ${q(expectedSnapshots)} snapshot requests`;
    const result = {
      payloadMiB,
      mode,
      workload,
      imageBytes,
      heapCopies,
      heapHashes,
      workerStarts,
      snapshotRequests,
      ...(workload === 'idle' ? { metadataAndJournalWrites } : {}),
      sleepMs: timings(sleepMs),
      wakeMs: timings(wakeMs),
    };
    // Restore once more after the last idle sleep and check both retained
    // payload endpoints and the published guest counter outside the samples.
    if (workload === 'idle') {
      await transport.wake();
      await readCounter(1, 2);
    }
    await transport.retire();
    return result;
  } finally {
    try {
      await release?.();
    } finally {
      await rm(statePath, { recursive: true, force: true });
    }
  }
};

const main = async () => {
  const args = process.argv.slice(2);
  if (args[0] === '--device-writes') {
    const [, mode, payload] = args;
    if (
      args.length !== 3 ||
      (mode !== 'legacy' && mode !== 'incremental') ||
      (payload !== '16' && payload !== '100')
    ) {
      throw Error('Usage: --device-writes <legacy|incremental> <16|100>');
    }
    await access(guestWorkerBinary);
    for (const workload of guestWorkloads) {
      const row = await measure(Number(payload), mode, workload, true);
      writeSync(1, `IH-WRITES ${JSON.stringify(row)}\n`);
    }
    return;
  }
  await access(workerBinary);
  for (const payloadMiB of [1, 16, 100]) {
    for (const mode of /** @type {const} */ (['legacy', 'incremental'])) {
      // eslint-disable-next-line no-await-in-loop
      const result = await measure(payloadMiB, mode);
      basePowers.logging.log(JSON.stringify(result));
    }
  }
  for (const payloadMiB of [16, 100]) {
    // eslint-disable-next-line no-await-in-loop
    const result = await measure(payloadMiB, 'incremental', 'idle');
    basePowers.logging.log(JSON.stringify(result));
  }
};
await main();
