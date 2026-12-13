// @ts-check
import '@endo/init';
import { encodeBase64 } from '@endo/base64';
import { Fail, q } from '@endo/errors';
import harden from '@endo/harden';
import { access, mkdtemp, rm, stat, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';

import { makeDurableWorkerTransport } from '../src/core/durable-worker-transport.js';
import { makeIronhorseEngine } from '../src/ironhorse/ironhorse-engine.js';
import { makeNodePowers } from '../src/platform/node/powers.js';
import { makeFsStore } from '../src/store/store-fs.js';

/** @import { PlatformPowers } from '../src/platform/powers.js' */

// From the repository root:
//   cargo build --locked --release -p thixotrope-ironhorse-worker
//   node packages/thixotrope/scripts/measure-ironhorse-checkpoints.mjs
// Both modes use the same worker. Each reports five scalar-mutation samples
// after an untimed bootstrap, first checkpoint, and wake in a fresh directory.
// A separate incremental case measures five wake/sleep cycles without delivery
// on a published heap.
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

/** @param {number[]} samples */
const timings = samples => ({
  median: samples.toSorted((a, b) => a - b)[Math.floor(samples.length / 2)],
  samples,
});

/**
 * @param {number} payloadMiB
 * @param {'legacy' | 'incremental'} mode
 * @param {'scalar' | 'idle'} [workload]
 */
const measure = async (payloadMiB, mode, workload = 'scalar') => {
  const statePath = await mkdtemp(join(tmpdir(), 'thix-checkpoints-'));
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
      `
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
        workerBinary,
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
    if (workload === 'idle') {
      // Publish a nonzero guest count and journal cut before any idle cycle.
      transport.write(Uint8Array.of(1), '1') ||
        Fail`Worker refused the initial idle-case mutation`;
      await transport.wake();
      checkCounter(1);
    }
    await transport.sleep();
    if (workload === 'scalar') await transport.wake();
    const { snapshot, pendingSnapshot } = store.getMeta();
    const ref = snapshot?.ref;
    if (typeof ref !== 'string') throw Error('Missing warmup snapshot');
    const { size: imageBytes } = await stat(
      join(statePath, 'heaps', 'snapshots', `${ref}.sqlite`),
    );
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
