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
 */
const measure = async (payloadMiB, mode) => {
  const statePath = await mkdtemp(join(tmpdir(), 'thix-checkpoints-'));
  let heapCopies = 0;
  let heapHashes = 0;
  let workerStarts = 0;
  /** @type {(() => Promise<void>) | undefined} */
  let release;

  try {
    /** @type {PlatformPowers['processes']} */
    const processes = harden({
      ...basePowers.processes,
      spawn: (executable, args, options) => {
        const child = basePowers.processes.spawn(executable, args, options);
        if (!args.includes('--lock-state')) {
          workerStarts += 1;
          return child;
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
    const store = makeFsStore(basePowers, statePath).provideWorkerStore(
      workerId,
    );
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
    await transport.sleep();
    await transport.wake();
    const ref = store.getMeta().snapshot?.ref;
    if (typeof ref !== 'string') throw Error('Missing warmup snapshot');
    const { size: imageBytes } = await stat(
      join(statePath, 'heaps', 'snapshots', `${ref}.sqlite`),
    );
    heapCopies = 0;
    heapHashes = 0;
    workerStarts = 0;

    const sleepMs = [];
    const wakeMs = [];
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
    // The input byte 0 requests a final read without incrementing. Check
    // both retained endpoints and the final count after the last timed wake.
    transport.write(Uint8Array.of(0), String(sampleCount + 1)) ||
      Fail`Worker refused the final counter read`;
    await transport.wake();
    checkCounter(sampleCount);

    const expectedHeapOperations = mode === 'legacy' ? sampleCount * 2 : 0;
    const expectedStarts = mode === 'legacy' ? sampleCount * 2 : sampleCount;
    (heapCopies === expectedHeapOperations &&
      heapHashes === expectedHeapOperations &&
      workerStarts === expectedStarts) ||
      Fail`${q(mode)} recorded ${q(heapCopies)} heap copies, ${q(heapHashes)} heap hashes, and ${q(workerStarts)} worker starts; expected ${q(expectedHeapOperations)} copies and hashes and ${q(expectedStarts)} starts`;
    await transport.retire();
    return {
      payloadMiB,
      mode,
      imageBytes,
      heapCopies,
      heapHashes,
      workerStarts,
      sleepMs: timings(sleepMs),
      wakeMs: timings(wakeMs),
    };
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
};
await main();
