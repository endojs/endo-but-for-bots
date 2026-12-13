// @ts-check
import { encodeBase64 } from '@endo/base64';
import harden from '@endo/harden';
import test from '@endo/ses-ava/test.js';
import { randomUUID } from 'node:crypto';
import * as fs from 'node:fs';
import * as fsp from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { makeDurableWorkerTransport } from '../../src/core/durable-worker-transport.js';
import { makeIronhorseEngine } from '../../src/ironhorse/ironhorse-engine.js';
import { makeFilePowers } from '../../src/platform/node/files.js';
import { makeNodePowers } from '../../src/platform/node/powers.js';
import { makeSyncFilePowers } from '../../src/platform/node/sync-files.js';
import { makeFsStore } from '../../src/store/store-fs.js';

/** @import { ExecutionContext } from 'ava' */
/** @import { ProcessPowers } from '../../src/platform/processes.js' */
/** @import { WorkerMeta } from '../../src/store/store.js' */

const powers = makeNodePowers();
const workerId = 'd'.repeat(32);
const binary =
  process.env.THIXOTROPE_IRONHORSE_WORKER ??
  fileURLToPath(
    new URL(
      '../../../../target/release/thixotrope-ironhorse-worker',
      import.meta.url,
    ),
  );
const mutation = () => Uint8Array.of(1);
/** @param {number} sequence */
const journalEntry = sequence => ({
  b64: encodeBase64(mutation()),
  hubSequence: String(sequence),
});
const boot = `
let counter = 0;
let frames = [];
const values = ['AA==', 'AQ==', 'Ag==', 'Aw=='];
globalThis.thixotropeDispatch = text => {
  if (JSON.parse(text).t === 'f') {
    counter += 1;
    frames.push({t: 'f', b64: values[counter]});
  }
};
globalThis.thixotropeTakeOutbound = () => {
  const outbound = frames;
  frames = [];
  return outbound;
};
`;

/**
 * Interpose on the real filesystem calls underneath the production powers.
 * Match scratch files by their destination and metadata by its intended record.
 *
 * @param {string} statePath
 * @param {string} phase
 * @param {string} step
 */
const observeStorage = (statePath, phase, step) => {
  const workerPath = join(statePath, 'workers', workerId);
  const metaPath = join(workerPath, 'meta.json');
  const journalPath = join(workerPath, 'journal.jsonl');
  const heaps = join(statePath, 'heaps');
  const scratchHeaps = join(heaps, 'incarnations');
  const images = join(heaps, 'snapshots');
  /** @type {Map<number, string>} */
  const pathsByFd = new Map();
  /** @type {Map<string, string>} */
  const phasesByScratch = new Map();
  /** @type {string[]} */
  const events = [];
  let syncingDirectory;
  let armed = false;
  const failure = Object.assign(Error(`injected ${phase} ${step}`), {
    code: step === 'scratch-write' ? 'ENOSPC' : 'EIO',
  });

  /**
   * @param {string} currentPhase
   * @param {string} currentStep
   */
  const inject = (currentPhase, currentStep) => {
    if (armed && currentPhase === phase && currentStep === step) {
      armed = false;
      events.push(`failed:${phase}:${step}`);
      throw failure;
    }
  };

  /** @type {typeof fs} */
  const syncFs = {
    ...fs,
    openSync: (path, flags, mode) => {
      const fd = fs.openSync(path, flags, mode);
      if (typeof path === 'string') pathsByFd.set(fd, path);
      return fd;
    },
    closeSync: fd => {
      pathsByFd.delete(fd);
      fs.closeSync(fd);
    },
    writeFileSync: (file, data, options) => {
      const path = typeof file === 'number' ? pathsByFd.get(file) : undefined;
      let currentPhase;
      if (path?.startsWith(`${metaPath}.`) && typeof data === 'string') {
        const meta = /** @type {WorkerMeta} */ (JSON.parse(data));
        currentPhase = meta.pendingSnapshot ? 'intent' : 'promotion';
      } else if (path?.startsWith(`${journalPath}.`)) {
        currentPhase = 'journal replacement';
      }
      if (path && currentPhase) {
        phasesByScratch.set(path, currentPhase);
        if (armed && currentPhase === phase && step === 'scratch-write') {
          fs.writeFileSync(file, String(data).slice(0, 19), options);
          events.push(`${currentPhase}:partial-write`);
          inject(currentPhase, 'scratch-write');
        }
      }
      fs.writeFileSync(file, data, options);
      if (currentPhase) events.push(`${currentPhase}:scratch-write`);
    },
    fsyncSync: fd => {
      const path = pathsByFd.get(fd);
      const scratchPhase = path && phasesByScratch.get(path);
      const currentPhase =
        path === workerPath ? syncingDirectory : scratchPhase;
      const currentStep =
        path === workerPath ? 'directory-sync' : 'scratch-sync';
      if (path === workerPath) syncingDirectory = undefined;
      if (currentPhase) inject(currentPhase, currentStep);
      fs.fsyncSync(fd);
      if (currentPhase) events.push(`${currentPhase}:${currentStep}`);
    },
    renameSync: (source, destination) => {
      const currentPhase =
        typeof source === 'string' ? phasesByScratch.get(source) : undefined;
      fs.renameSync(source, destination);
      if (currentPhase) {
        events.push(`${currentPhase}:rename`);
        syncingDirectory = currentPhase;
        phasesByScratch.delete(String(source));
      }
    },
  };
  /** @type {typeof fsp} */
  const asyncFs = {
    ...fsp,
    open: async (path, flags, mode) => {
      const file = await fsp.open(path, flags, mode);
      if (typeof path !== 'string') return file;
      const currentStep =
        path === images
          ? 'directory-sync'
          : dirname(dirname(path)) === scratchHeaps &&
              basename(path) === 'heap.sqlite'
            ? 'heap-sync'
            : undefined;
      if (currentStep) {
        const { sync } = file;
        file.sync = async () => {
          inject('first publication', currentStep);
          await sync.call(file);
          events.push(`first publication:${currentStep}`);
        };
      }
      return file;
    },
    rename: async (source, destination) => {
      const isHeap =
        typeof destination === 'string' &&
        dirname(destination) === images &&
        destination.endsWith('.sqlite');
      if (isHeap) inject('first publication', 'rename');
      await fsp.rename(source, destination);
      if (isHeap) events.push('first publication:rename');
    },
  };
  const fsHost = {
    dirname,
    randomUUID,
    getUserId: () => process.getuid?.(),
  };
  return {
    events,
    failure,
    arm: () => {
      events.length = 0;
      armed = true;
    },
    files: makeFilePowers({
      ...fsHost,
      fsp: asyncFs,
      createReadStream: path => fs.createReadStream(path),
    }),
    syncFiles: makeSyncFilePowers({ ...fsHost, fs: syncFs }),
  };
};

/**
 * @param {ExecutionContext} t
 * @param {string} phase
 * @param {string} step
 */
const setup = async (t, phase, step) => {
  t.timeout(30_000);
  const statePath = await fsp.mkdtemp(join(tmpdir(), 'thix-host-storage-'));
  /** @type {(() => Promise<void>) | undefined} */
  let release;
  t.teardown(() =>
    Promise.resolve()
      .then(() => release?.())
      .finally(() => fsp.rm(statePath, { recursive: true, force: true })),
  );
  const bootPath = join(statePath, 'boot.js');
  await fsp.writeFile(bootPath, boot);
  const storage = observeStorage(statePath, phase, step);
  /** @type {{ token: string, close: boolean }[]} */
  const checkpoints = [];
  /** @type {{ heap: string, token?: string, exited: boolean }[]} */
  const workers = [];
  /** @type {ProcessPowers} */
  const processes = harden({
    ...powers.processes,
    spawn: (executable, args, options) => {
      const child = powers.processes.spawn(executable, args, options);
      if (!args[0]?.endsWith('.sqlite')) return child;
      /** @type {(typeof workers)[number]} */
      const worker = { heap: args[0], exited: false };
      workers.push(worker);
      const exited = child.exited.then(status => {
        worker.exited = true;
        storage.events.push('worker:exit');
        return status;
      });
      /** @type {string | undefined} */
      let checkpointToken;
      return harden({
        ...child,
        exited,
        input: fd => {
          const stream = child.input(fd);
          if (fd !== 0 || !stream) return stream;
          return harden({
            ...stream,
            write: text => {
              const request = JSON.parse(text);
              if (request.op === 'checkpoint') {
                checkpoints.push({
                  token: request.token,
                  close: request.close,
                });
                checkpointToken = request.token;
                storage.events.push('worker:checkpoint');
              }
              stream.write(text);
            },
          });
        },
        lines: fd =>
          fd !== 1
            ? child.lines(fd)
            : {
                async *[Symbol.asyncIterator]() {
                  for await (const line of child.lines(fd)) {
                    const reply = JSON.parse(line);
                    if (reply.op === 'ready') worker.token = reply.token;
                    if (
                      reply.op === 'result' &&
                      checkpointToken === reply.token &&
                      checkpointToken !== undefined
                    ) {
                      storage.events.push('worker:reply');
                      checkpointToken = undefined;
                    }
                    yield line;
                  }
                },
              },
      });
    },
  });

  const start = async () => {
    await release?.();
    const engine = makeIronhorseEngine(
      { ...powers, files: storage.files, processes },
      {
        workerBinary: binary,
        bootPaths: [bootPath],
        storePath: join(statePath, 'heaps'),
      },
    );
    if (!engine.acquireStore) throw Error('Ironhorse requires store ownership');
    release = await engine.acquireStore(statePath);
    const store = makeFsStore(
      { ...powers, syncFiles: storage.syncFiles },
      statePath,
    ).provideWorkerStore(workerId);
    /** @type {Array<[number, number]>} */
    const frames = [];
    const worker = makeDurableWorkerTransport(powers, {
      engine,
      store,
      workerId,
      onFrame: (bytes, sequence) => frames.push([sequence, bytes[0]]),
    });
    return { worker, store, frames };
  };

  /** @param {string} ref */
  const heapPath = ref =>
    join(statePath, 'heaps', 'snapshots', `${ref}.sqlite`);
  const journalBase = async () => {
    const journal = await fsp.readFile(
      join(statePath, 'workers', workerId, 'journal.jsonl'),
      'utf8',
    );
    return JSON.parse(journal.split('\n')[0]).base;
  };
  return {
    start,
    get backing() {
      return makeFsStore(powers, statePath).provideWorkerStore(workerId);
    },
    heapPath,
    journalBase,
    storage,
    checkpoints,
    workers,
  };
};

/**
 * @param {ExecutionContext} t
 * @param {string[]} events
 * @param {string} before
 * @param {string} after
 */
const assertOrder = (t, events, before, after) => {
  const position = events.indexOf(before);
  t.true(
    position >= 0 && position < events.indexOf(after),
    `expected ${before} before ${after}, observed ${events.join(', ')}`,
  );
};

const firstPublicationSteps = harden(['heap-sync', 'rename', 'directory-sync']);

for (const step of firstPublicationSteps) {
  const phase = 'first publication';
  test.serial(`native host ${phase} recovers after ${step} fails`, async t => {
    const fixture = await setup(t, phase, step);
    const first = await fixture.start();
    t.true(first.worker.write(mutation(), '1'));
    await first.worker.wake();
    t.deepEqual(first.frames, [[1, 1]]);
    fixture.storage.arm();
    const failure = `failed:${phase}:${step}`;
    t.is(
      await t.throwsAsync(() => first.worker.sleep()),
      fixture.storage.failure,
    );
    const { events } = fixture.storage;
    const fileEvents = events.filter(event => !event.startsWith('worker:'));
    t.deepEqual(fileEvents, [
      ...firstPublicationSteps
        .slice(0, firstPublicationSteps.indexOf(step))
        .map(operation => `${phase}:${operation}`),
      failure,
    ]);
    assertOrder(t, events, 'worker:checkpoint', 'worker:reply');
    assertOrder(t, events, 'worker:reply', fileEvents[0]);
    assertOrder(t, events, 'worker:exit', fileEvents[0]);
    t.is(fixture.checkpoints.length, 1);
    t.true(fixture.checkpoints[0].close);
    const ref = powers.hashes.sha256Hex(
      new TextEncoder().encode(fixture.checkpoints[0].token),
    );
    t.is(fs.existsSync(fixture.heapPath(ref)), step === 'directory-sync');
    t.is(fixture.backing.getMeta().snapshot, undefined);
    t.is(fixture.backing.getMeta().pendingSnapshot, undefined);
    t.deepEqual(fixture.backing.readJournal(), [journalEntry(1)]);
    t.is(await fixture.journalBase(), 0);

    const second = await fixture.start();
    await second.worker.wake();
    t.deepEqual(second.frames, [[1, 1]]);
    t.not(fixture.workers[1].heap, fixture.workers[0].heap);
    await second.worker.sleep();
    const { snapshot } = fixture.backing.getMeta();
    if (typeof snapshot?.ref !== 'string')
      throw Error('Expected published heap reference');
    t.like(snapshot, { cut: 1, token: fixture.checkpoints[1].token });
    t.is(await fixture.journalBase(), 1);

    const third = await fixture.start();
    await third.worker.wake();
    t.deepEqual(third.frames, []);
    t.is(fixture.workers[2].heap, fixture.heapPath(snapshot.ref));
    t.is(fixture.workers[2].token, snapshot.token);
    t.true(third.worker.write(mutation(), '2'));
    await third.worker.wake();
    t.deepEqual(third.frames, [[2, 2]]);
  });
}

const inPlaceFaults = harden(
  /** @type {const} */ ([
    ['intent', ['scratch-write', 'scratch-sync', 'directory-sync']],
    ['promotion', ['scratch-sync', 'directory-sync']],
    ['journal replacement', ['scratch-sync', 'directory-sync']],
  ]),
);
for (const [phase, steps] of inPlaceFaults) {
  for (const step of steps) {
    test.serial(
      `native host ${phase} recovers after ${step} fails`,
      async t => {
        const fixture = await setup(t, phase, step);
        const first = await fixture.start();
        t.true(first.worker.write(mutation(), '1'));
        await first.worker.wake();
        await first.worker.sleep();
        const baseline = fixture.backing.getMeta();
        const { snapshot: predecessor } = baseline;
        if (typeof predecessor?.ref !== 'string')
          throw Error('Expected predecessor snapshot');
        t.like(baseline, {
          snapshot: { cut: 1, token: fixture.checkpoints[0].token },
          outboundBase: 1,
          hubDelivery: '1',
        });
        t.true(first.worker.write(mutation(), '2'));
        await first.worker.wake();
        t.deepEqual(first.frames, [
          [1, 1],
          [2, 2],
        ]);

        // Leave an accepted input behind the cut by appending it without
        // scheduling worker delivery.
        first.store.appendJournal(journalEntry(3));
        t.is(first.store.journalLength(), 3);
        t.deepEqual(fixture.backing.readJournal(), [
          journalEntry(2),
          journalEntry(3),
        ]);
        fixture.storage.arm();
        t.is(
          await t.throwsAsync(() => first.worker.sleep()),
          fixture.storage.failure,
        );
        const { events } = fixture.storage;
        const fault = `failed:${phase}:${step}`;
        t.is(events.filter(event => event === fault).length, 1);
        t.true(fixture.workers[1].exited);
        const committed = phase !== 'intent';
        const published =
          phase === 'journal replacement' ||
          (phase === 'promotion' && step === 'directory-sync');
        const pruned =
          phase === 'journal replacement' && step === 'directory-sync';
        t.is(fixture.checkpoints.length, committed ? 2 : 1);
        if (committed) {
          t.false(fixture.checkpoints[1].close);
          assertOrder(t, events, 'intent:directory-sync', 'worker:checkpoint');
          assertOrder(t, events, 'worker:checkpoint', 'worker:reply');
          assertOrder(t, events, 'worker:reply', fault);
        }
        if (phase !== 'journal replacement') {
          t.false(
            events.some(event => event.startsWith('journal replacement:')),
          );
        } else {
          assertOrder(t, events, 'promotion:directory-sync', fault);
        }
        if (step === 'directory-sync') {
          assertOrder(t, events, `${phase}:rename`, fault);
        }
        if (step === 'scratch-write')
          t.true(events.includes('intent:partial-write'));
        const token = committed
          ? fixture.checkpoints[1].token
          : predecessor.token;
        const selected = {
          ...predecessor,
          ...(committed ? { cut: 2, token } : {}),
        };
        const interrupted = fixture.backing.getMeta();
        t.deepEqual(interrupted.snapshot, published ? selected : predecessor);
        if (
          (phase === 'intent' && step === 'directory-sync') ||
          (phase === 'promotion' && step === 'scratch-sync')
        ) {
          t.like(interrupted.pendingSnapshot, {
            ref: predecessor.ref,
            cut: 2,
            outboundBase: 2,
            hubDelivery: '2',
          });
          t.not(interrupted.pendingSnapshot?.token, predecessor.token);
          if (committed) t.is(interrupted.pendingSnapshot?.token, token);
        } else {
          t.is(interrupted.pendingSnapshot, undefined);
        }
        t.is(await fixture.journalBase(), pruned ? 2 : 1);
        t.deepEqual(
          fixture.backing.readJournal(),
          pruned ? [journalEntry(3)] : [journalEntry(2), journalEntry(3)],
        );

        const resumed = await fixture.start();
        await resumed.worker.wake();
        const recovered = fixture.backing.getMeta();
        t.deepEqual(recovered.snapshot, selected);
        t.is(recovered.pendingSnapshot, undefined);
        t.is(recovered.outboundBase, selected.cut);
        t.is(recovered.hubDelivery, String(selected.cut));
        t.is(fixture.workers[2].token, token);
        t.is(fixture.workers[2].heap, fixture.heapPath(predecessor.ref));
        t.deepEqual(
          resumed.frames,
          committed
            ? [[3, 3]]
            : [
                [2, 2],
                [3, 3],
              ],
        );
        const suffix = committed
          ? [journalEntry(3)]
          : [journalEntry(2), journalEntry(3)];
        t.deepEqual(fixture.backing.readJournal(selected.cut), suffix);
        await resumed.worker.crash();

        const repeated = await fixture.start();
        await repeated.worker.wake();
        t.deepEqual(fixture.backing.getMeta(), recovered);
        t.is(fixture.workers[3].token, token);
        t.deepEqual(repeated.frames, resumed.frames);
        t.deepEqual(fixture.backing.readJournal(selected.cut), suffix);
        t.true(fs.existsSync(fixture.heapPath(predecessor.ref)));
      },
    );
  }
}
