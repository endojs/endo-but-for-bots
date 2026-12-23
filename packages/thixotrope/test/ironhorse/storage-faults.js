// @ts-check
import { encodeBase64 } from '@endo/base64';
import harden from '@endo/harden';
import test from '@endo/ses-ava/test.js';
import { randomUUID } from 'node:crypto';
import * as fs from 'node:fs';
import * as fsp from 'node:fs/promises';
import { isBuiltin } from 'node:module';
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
const legacySnapshot = 'legacy snapshot';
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
/**
 * @param {number} sequence
 * @param {Uint8Array} [bytes]
 */
const journalEntry = (sequence, bytes = mutation()) => ({
  b64: encodeBase64(bytes),
  hubSequence: String(sequence),
});
const boot = `
let counter = 0;
let frames = [];
const values = ['AQA=', 'AgE=', 'AwI='];
globalThis.thixotropeDispatch = text => {
  if (JSON.parse(text).t === 'f') {
    counter += 1;
    frames.push({t: 'f', b64: values[counter - 1]});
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
  const files = makeFilePowers({
    ...fsHost,
    fsp: asyncFs,
    createReadStream: path => fs.createReadStream(path),
  });
  const { hashes } = powers;
  return {
    events,
    failure,
    arm: () => {
      events.length = 0;
      armed = true;
    },
    files:
      phase === legacySnapshot
        ? harden({
            ...files,
            stat: (path, options) => {
              if (path.endsWith('heap.sqlite-wal')) {
                events.push('legacy snapshot:wal-stat');
                inject(legacySnapshot, 'wal-stat');
              }
              return files.stat(path, options);
            },
            copyFile: (from, to) => {
              if (from.endsWith('.sqlite')) events.push('legacy snapshot:copy');
              return files.copyFile(from, to);
            },
          })
        : files,
    hashes:
      phase === legacySnapshot
        ? harden({
            ...hashes,
            sha256File: path => {
              if (path.endsWith('.sqlite')) events.push('legacy snapshot:hash');
              return hashes.sha256File(path);
            },
          })
        : hashes,
    syncFiles: makeSyncFilePowers({ ...fsHost, fs: syncFs }),
  };
};

/**
 * @param {ExecutionContext} t
 * @param {string} phase
 * @param {string} step
 * @param {{ binary: string, mode: 'wal-sync' | 'fold-sync' | 'wal-stop' | 'fold-write' | 'control' | (typeof publicationFaults)[number][1], target: number }} [sqliteFault]
 * @param {string} [bootstrap]
 */
const setup = async (t, phase, step, sqliteFault, bootstrap = boot) => {
  t.timeout(30_000);
  const legacy = phase === legacySnapshot;
  const statePath = await fsp.mkdtemp(join(tmpdir(), 'thix-host-storage-'));
  /** @type {(() => Promise<void>) | undefined} */
  let release;
  t.teardown(() =>
    Promise.resolve()
      .then(() => release?.())
      .finally(() => fsp.rm(statePath, { recursive: true, force: true })),
  );
  const bootPath = join(statePath, 'boot.js');
  await fsp.writeFile(bootPath, bootstrap);
  const storage = observeStorage(statePath, phase, step);
  const tracePath = join(statePath, 'sqlite-trace.jsonl');
  const getBacking = () =>
    makeFsStore(powers, statePath).provideWorkerStore(workerId);
  const journalBytes = () =>
    fs.readFileSync(
      join(statePath, 'workers', workerId, 'journal.jsonl'),
      'utf8',
    );
  /** @typedef {{ meta: WorkerMeta, journal: string }} RecoveryState */
  const captureRecovery = () => ({
    meta: getBacking().getMeta(),
    journal: journalBytes(),
  });
  /** @type {{ token: string, close: boolean }[]} */
  const checkpoints = [];
  /**
     @type {Array<{
    heap: string,
    token?: string,
    exited: boolean,
    exitCode?: number | null,
    walBytesOnExit?: number,
    readyState?: RecoveryState,
    deliveries: string[],
    beforeReplay?: RecoveryState,
  }>} */
  const workers = [];
  /** @type {ProcessPowers} */
  const processes = harden({
    ...powers.processes,
    spawn: (executable, args, options) => {
      if (!args[0]?.endsWith('.sqlite')) {
        const child = powers.processes.spawn(executable, args, options);
        if (!legacy || !args.includes('--lock-state')) return child;
        return harden({
          ...child,
          lines: fd =>
            fd !== 2
              ? child.lines(fd)
              : {
                  async *[Symbol.asyncIterator]() {
                    for await (const line of child.lines(fd)) {
                      const message = JSON.parse(line);
                      if (message.op === 'locked') delete message.incremental;
                      yield JSON.stringify(message);
                    }
                  },
                },
        });
      }
      const inject = sqliteFault && workers.length === sqliteFault.target;
      const child = powers.processes.spawn(
        executable,
        args,
        inject
          ? {
              ...options,
              env: {
                ...options.env,
                IH_SQLITE_FAULT: sqliteFault.mode,
                IH_SQLITE_TRACE: tracePath,
                IH_SQLITE_HEAP: args[0],
              },
            }
          : options,
      );
      /** @type {(typeof workers)[number]} */
      const worker = { heap: args[0], exited: false, deliveries: [] };
      workers.push(worker);
      const exited = child.exited.then(status => {
        worker.exited = true;
        worker.exitCode = status;
        if (inject && sqliteFault.mode === 'fold-write') {
          worker.walBytesOnExit = fs.statSync(`${worker.heap}-wal`, {
            throwIfNoEntry: false,
          })?.size;
        }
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
            end: text => {
              if (
                legacy &&
                text !== undefined &&
                JSON.parse(text).op === 'close'
              ) {
                storage.events.push('worker:close');
                if (inject) fs.writeFileSync(`${tracePath}.armed`, '');
              }
              stream.end(text);
            },
            write: text => {
              const request = JSON.parse(text);
              if (request.op === 'checkpoint') {
                checkpoints.push({
                  token: request.token,
                  close: request.close,
                });
                checkpointToken = request.token;
                storage.events.push('worker:checkpoint');
                if (inject) fs.writeFileSync(`${tracePath}.armed`, '');
              }
              const dispatch = 'thixotropeDispatch(';
              if (sqliteFault && request.source?.startsWith(dispatch)) {
                const envelope = JSON.parse(
                  JSON.parse(request.source.slice(dispatch.length, -2)),
                );
                if (envelope.t === 'f') {
                  worker.beforeReplay ??= captureRecovery();
                  worker.deliveries.push(envelope.b64);
                }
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
                    if (reply.op === 'ready') {
                      worker.token = reply.token;
                      if (sqliteFault) worker.readyState = captureRecovery();
                    }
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
      { ...powers, files: storage.files, hashes: storage.hashes, processes },
      {
        workerBinary: sqliteFault?.binary ?? binary,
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
    /** @type {number[]} */
    const priorCounts = [];
    /** @type {string[]} */
    const outputBytes = [];
    const worker = makeDurableWorkerTransport(powers, {
      engine,
      store,
      workerId,
      onFrame: (bytes, sequence) => {
        frames.push([sequence, bytes[0]]);
        if (phase === 'SQLite first publication')
          outputBytes.push(encodeBase64(bytes));
        if (sqliteFault || legacy) priorCounts.push(bytes[1]);
      },
    });
    return { worker, store, frames, priorCounts, outputBytes };
  };

  /** @param {string} ref */
  const heapPath = ref =>
    join(statePath, 'heaps', 'snapshots', `${ref}.sqlite`);
  const journalBase = async () =>
    JSON.parse(journalBytes().split('\n')[0]).base;
  /** @returns {SqliteEvent[]} */
  const readTrace = () =>
    fs
      .readFileSync(tracePath, 'utf8')
      .trim()
      .split('\n')
      .map(line => JSON.parse(line));
  return {
    start,
    get backing() {
      return getBacking();
    },
    journalBytes,
    readTrace,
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

// Use a disposable closed heap. Remove a row containing a known marker so
// replay can fail after the guest has changed its counter and queued output.
const sqliteTest = isBuiltin('node:sqlite') ? test.serial : test.serial.skip;
sqliteTest(
  'native deferred heap read failure preserves the input for replay',
  async t => {
    const { DatabaseSync } = await import('node:sqlite');
    const bootstrap = `${boot}
const retained = new Uint8Array(2 * 1024 * 1024);
retained.set([11, 29, 47, 83, 107, 113, 131, 197], 1024 * 1024);
const dispatch = globalThis.thixotropeDispatch;
globalThis.thixotropeDispatch = text => {
  dispatch(text);
  if (counter === 2 && retained[1024 * 1024] !== 11) throw Error('bad marker');
};
`;
    const fixture = await setup(t, 'read', 'extent', undefined, bootstrap);
    const first = await fixture.start();
    t.true(first.worker.write(mutation(), '1'));
    await first.worker.wake();
    await first.worker.sleep();
    const published = fixture.backing.getMeta();
    const snapshot = published.snapshot;
    if (typeof snapshot?.ref !== 'string') throw Error('Expected a heap');
    const path = fixture.heapPath(snapshot.ref);
    const db = new DatabaseSync(path);
    const removed = (() => {
      try {
        return db
          .prepare(
            "DELETE FROM chunk_exts WHERE instr(bytes, X'0B1D2F536B7183C5') > 0 RETURNING ext, bytes",
          )
          .all();
      } finally {
        db.close();
      }
    })();
    t.is(removed.length, 1);
    const [{ ext, bytes }] = removed;
    first.store.appendJournal(journalEntry(2));
    const journal = fixture.journalBytes();
    const failed = await fixture.start();
    await t.throwsAsync(() => failed.worker.wake(), {
      instanceOf: Error,
      message: /Ironhorse worker exited \(1\)/,
    });
    t.is(fixture.workers[1].token, snapshot.token);
    t.true(fixture.workers[1].exited);
    t.deepEqual(failed.frames, []);
    t.deepEqual(fixture.backing.getMeta(), published);
    t.is(fixture.journalBytes(), journal);
    t.is(fixture.checkpoints.length, 1);

    const restored = new DatabaseSync(path);
    try {
      restored
        .prepare('INSERT INTO chunk_exts (ext, bytes) VALUES (?, ?)')
        .run(ext, bytes);
    } finally {
      restored.close();
    }
    const retry = await fixture.start();
    await retry.worker.wake();
    t.is(fixture.workers[2].token, snapshot.token);
    t.deepEqual(retry.frames, [[2, 2]]);
    await retry.worker.sleep();
    t.is(fixture.backing.getMeta().snapshot?.cut, 2);
    t.deepEqual(fixture.backing.readJournal(), []);
  },
);

/**
 * @typedef {{ op: string, role: string, offset: number, length: number,
 *   commit: boolean, armed: boolean, rc: number }} SqliteEvent
 */

/**
 * Find the complete commit frame's page write, immediately after its header.
 *
 * @param {SqliteEvent[]} events
 */
const findCommitPage = events => {
  const headerIndex = events.findLastIndex(
    event =>
      event.armed &&
      event.role === 'wal' &&
      event.op === 'write' &&
      event.rc === 0 &&
      event.commit &&
      event.offset > 0 &&
      event.length === 24,
  );
  if (headerIndex < 0) return -1;
  const pageIndex = headerIndex + 1;
  const page = events[pageIndex];
  if (
    page?.armed &&
    page.role === 'wal' &&
    page.op === 'write' &&
    page.rc === 0 &&
    page.offset === events[headerIndex].offset + 24 &&
    page.length >= 512 &&
    page.length <= 65_536 &&
    Number.isInteger(Math.log2(page.length))
  ) {
    return pageIndex;
  }
  return -1;
};

/**
 * @param {ExecutionContext} t
 * @param {string} [probe] native SQLite fault worker
 */
const assertLegacySnapshotRecovery = async (t, probe) => {
  const fixture = await setup(
    t,
    legacySnapshot,
    probe ? 'fold-write' : 'wal-stat',
    probe ? { binary: probe, mode: 'fold-write', target: 2 } : undefined,
  );
  const first = await fixture.start();
  t.true(first.worker.write(mutation(), '1'));
  await first.worker.wake();
  await first.worker.sleep();
  const baseline = fixture.backing.getMeta();
  const { snapshot: predecessor } = baseline;
  if (typeof predecessor?.ref !== 'string') throw Error('Expected predecessor');
  t.deepEqual(baseline, {
    snapshot: { cut: 1, ref: predecessor.ref },
    outboundBase: 1,
    hubDelivery: '1',
  });
  const previousHeap = fixture.heapPath(predecessor.ref);
  const snapshots = dirname(previousHeap);
  t.true(first.worker.write(mutation(), '2'));
  await first.worker.wake();
  t.deepEqual(first.frames, [
    [1, 1],
    [2, 2],
  ]);
  const journal = fixture.journalBytes();
  fixture.storage.arm();
  const failure = await t.throwsAsync(() => first.worker.sleep(), {
    instanceOf: Error,
    message: probe
      ? /Ironhorse legacy snapshot has a WAL sidecar after close/
      : /injected legacy snapshot wal-stat/,
  });
  if (!probe) t.is(failure, fixture.storage.failure);
  const { events } = fixture.storage;
  t.deepEqual(events, [
    'worker:close',
    'worker:exit',
    'legacy snapshot:wal-stat',
    ...(probe ? [] : ['failed:legacy snapshot:wal-stat']),
  ]);
  t.is(fixture.workers[2].exitCode, 0);
  if (probe) {
    t.true((fixture.workers[2].walBytesOnExit ?? 0) > 0);
    const trace = fixture.readTrace();
    const failed = trace.filter(event => event.rc !== 0);
    t.is(failed.length, 1);
    t.like(failed[0], { role: 'main', op: 'write', rc: 778, armed: true });
    const beforeFailure = trace.slice(0, trace.indexOf(failed[0]));
    const commit = findCommitPage(beforeFailure);
    const syncedWal = beforeFailure.findIndex(
      (event, index) =>
        index > commit &&
        event.armed &&
        event.role === 'wal' &&
        event.op === 'sync' &&
        event.rc === 0,
    );
    t.true(commit >= 0 && syncedWal > commit);
  }
  t.deepEqual(fixture.backing.getMeta(), baseline);
  t.is(fixture.journalBytes(), journal);
  t.is(await fixture.journalBase(), 1);
  t.deepEqual(fixture.backing.readJournal(), [journalEntry(2)]);
  t.deepEqual(await fsp.readdir(snapshots), [basename(previousHeap)]);

  const resumed = await fixture.start();
  await resumed.worker.wake();
  t.deepEqual(resumed.frames, [[2, 2]]);
  t.deepEqual(resumed.priorCounts, [1]);
  await resumed.worker.sleep();
  const published = fixture.backing.getMeta();
  t.like(published, {
    snapshot: { cut: 2 },
    outboundBase: 2,
    hubDelivery: '2',
  });
  t.not(published.snapshot?.ref, predecessor.ref);
  t.is(published.snapshot?.token, undefined);
  t.is(await fixture.journalBase(), 2);
  t.deepEqual(fixture.backing.readJournal(), []);

  const restarted = await fixture.start();
  await restarted.worker.wake();
  t.deepEqual(restarted.frames, []);
  t.deepEqual(fixture.backing.getMeta(), published);
  t.true(restarted.worker.write(mutation(), '3'));
  await restarted.worker.wake();
  t.deepEqual(restarted.frames, [[3, 3]]);
  t.deepEqual(restarted.priorCounts, [2]);
};

test.serial(
  'native legacy snapshot preserves recovery state when WAL stat fails',
  t => assertLegacySnapshotRecovery(t),
);

const sqliteWorker = process.env.IH_SQLITE_TEST_WORKER;
if (sqliteWorker) {
  test.serial(
    'native legacy snapshot rejects a WAL left by a failed SQLite fold',
    t => assertLegacySnapshotRecovery(t, sqliteWorker),
  );
  for (const mode of /** @type {const} */ (['wal-sync', 'wal-stop'])) {
    const interruptedSync = mode === 'wal-stop';
    test.serial(
      interruptedSync
        ? 'native SQLite WAL stop before sync recovers the surviving commit'
        : 'native SQLite WAL sync error recovers the token SQLite actually exposes',
      async t => {
        const fixture = await setup(t, 'SQLite', mode, {
          binary: sqliteWorker,
          mode,
          target: 1,
        });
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
        const third = journalEntry(3, Uint8Array.of(3));
        first.store.appendJournal(third);
        const journal = fixture.journalBytes();
        fixture.storage.arm();
        await t.throwsAsync(() => first.worker.sleep(), {
          message: interruptedSync
            ? /Ironhorse worker exited \(73\)/
            : /Ironhorse worker exited \(\d+\)/,
          instanceOf: Error,
        });
        t.true(fixture.workers[1].exited);
        t.is(fixture.checkpoints.length, 2);
        t.false(fixture.checkpoints[1].close);
        t.deepEqual(fixture.storage.events.slice(-2), [
          'worker:checkpoint',
          'worker:exit',
        ]);
        t.false(
          fixture.storage.events.some(event =>
            /^(promotion|journal replacement):/.test(event),
          ),
        );
        const trace = fixture.readTrace();
        const failed = trace.filter(
          event => event.op === 'stop' || event.rc !== 0,
        );
        t.like(failed[0], {
          role: 'wal',
          op: interruptedSync ? 'stop' : 'sync',
          rc: interruptedSync ? 0 : 1034,
          armed: true,
        });
        t.is(failed.length, 1);
        const beforeFailure = trace.slice(0, trace.indexOf(failed[0]));
        const commit = findCommitPage(beforeFailure);
        t.true(commit >= 0, 'N must write a WAL commit frame before the sync');
        t.false(
          beforeFailure
            .slice(commit + 1)
            .some(event => event.role === 'wal' && event.op === 'sync'),
        );
        if (interruptedSync) {
          t.is(trace.at(-1), failed[0]);
          t.true(
            fs.statSync(`${fixture.heapPath(predecessor.ref)}-wal`).size > 0,
          );
        }

        const interrupted = fixture.backing.getMeta();
        const { pendingSnapshot: proposed } = interrupted;
        if (!proposed) throw Error('Expected durable N intent');
        t.deepEqual(interrupted, {
          ...baseline,
          pendingSnapshot: {
            ref: predecessor.ref,
            cut: 2,
            token: fixture.checkpoints[1].token,
            outboundBase: 2,
            hubDelivery: '2',
          },
        });
        t.is(fixture.journalBytes(), journal);
        t.is(await fixture.journalBase(), 1);
        t.deepEqual(fixture.backing.readJournal(), [journalEntry(2), third]);

        const resumed = await fixture.start();
        await resumed.worker.wake();
        const reopened = fixture.workers[2];
        t.is(reopened.heap, fixture.heapPath(predecessor.ref));
        t.deepEqual(reopened.readyState, { meta: interrupted, journal });
        const committed = reopened.token === proposed.token;
        if (interruptedSync) t.true(committed);
        const selected = committed
          ? { ref: proposed.ref, cut: proposed.cut, token: proposed.token }
          : predecessor;
        t.is(reopened.token, selected.token);
        const recovered = {
          snapshot: selected,
          outboundBase: selected.cut,
          hubDelivery: String(selected.cut),
        };
        t.deepEqual(reopened.beforeReplay, {
          meta: recovered,
          journal: fixture.journalBytes(),
        });
        t.deepEqual(fixture.backing.getMeta(), recovered);
        t.is(await fixture.journalBase(), selected.cut);
        const suffix = committed ? [third] : [journalEntry(2), third];
        t.deepEqual(
          reopened.deliveries,
          suffix.map(({ b64 }) => b64),
        );
        t.deepEqual(fixture.backing.readJournal(), suffix);
        t.deepEqual(resumed.priorCounts, committed ? [2] : [1, 2]);
        t.deepEqual(
          resumed.frames,
          committed
            ? [[3, 3]]
            : [
                [2, 2],
                [3, 3],
              ],
        );

        // Model the hub's sequence check across the failed attempt and both replays.
        const effects = new Map(first.frames);
        /** @param {Array<[number, number]>} frames */
        const apply = frames => {
          for (const [sequence, value] of frames) {
            if (effects.has(sequence)) {
              t.is(effects.get(sequence), value);
            } else {
              t.is(sequence, effects.size + 1);
              effects.set(sequence, value);
            }
          }
        };
        apply(resumed.frames);
        await resumed.worker.crash();

        const repeated = await fixture.start();
        await repeated.worker.wake();
        const reopenedAgain = fixture.workers[3];
        t.is(reopenedAgain.token, selected.token);
        t.deepEqual(reopenedAgain.beforeReplay, reopened.beforeReplay);
        t.deepEqual(reopenedAgain.deliveries, reopened.deliveries);
        t.deepEqual(fixture.backing.getMeta(), recovered);
        t.deepEqual(repeated.priorCounts, resumed.priorCounts);
        t.deepEqual(repeated.frames, resumed.frames);
        t.deepEqual(fixture.backing.readJournal(), suffix);
        apply(repeated.frames);
        t.deepEqual(
          [...effects],
          [
            [1, 1],
            [2, 2],
            [3, 3],
          ],
        );
        t.true(fs.existsSync(fixture.heapPath(predecessor.ref)));
      },
    );
  }

  test.serial(
    'native SQLite first close fold sync error retains the unpublished journal',
    async t => {
      const fixture = await setup(t, 'SQLite', 'fold-sync', {
        binary: sqliteWorker,
        mode: 'fold-sync',
        target: 0,
      });
      const first = await fixture.start();
      t.true(first.worker.write(mutation(), '1'));
      await first.worker.wake();
      t.deepEqual(first.frames, [[1, 1]]);
      const journal = fixture.journalBytes();
      fixture.storage.arm();
      await t.throwsAsync(() => first.worker.sleep(), {
        message: /Ironhorse worker exited \(\d+\)/,
        instanceOf: Error,
      });
      t.true(fixture.workers[0].exited);
      t.is(fixture.checkpoints.length, 1);
      t.true(fixture.checkpoints[0].close);
      t.deepEqual(fixture.storage.events, ['worker:checkpoint', 'worker:exit']);
      const trace = fixture.readTrace();
      const failed = trace.filter(event => event.rc !== 0);
      t.like(failed[0], { role: 'main', op: 'sync', rc: 1034, armed: true });
      t.is(failed.length, 1);
      const beforeFailure = trace.slice(0, trace.indexOf(failed[0]));
      const commit = findCommitPage(beforeFailure);
      const syncedWal = beforeFailure.findIndex(
        (event, index) =>
          index > commit &&
          event.armed &&
          event.role === 'wal' &&
          event.op === 'sync' &&
          event.rc === 0,
      );
      t.true(commit >= 0 && syncedWal > commit);
      t.true(
        beforeFailure.some(
          (event, index) =>
            index > syncedWal &&
            event.role === 'main' &&
            event.op === 'write' &&
            event.offset >= 0 &&
            event.length > 0 &&
            event.rc === 0,
        ),
      );

      const ref = powers.hashes.sha256Hex(
        new TextEncoder().encode(fixture.checkpoints[0].token),
      );
      t.false(fs.existsSync(fixture.heapPath(ref)));
      t.deepEqual(fixture.backing.getMeta(), {});
      t.is(fixture.journalBytes(), journal);
      t.is(await fixture.journalBase(), 0);

      const resumed = await fixture.start();
      await resumed.worker.wake();
      t.deepEqual(fixture.workers[1].readyState, { meta: {}, journal });
      t.deepEqual(fixture.workers[1].beforeReplay, { meta: {}, journal });
      t.deepEqual(fixture.workers[1].deliveries, [journalEntry(1).b64]);
      t.not(fixture.workers[0].heap, fixture.workers[1].heap);
      t.deepEqual(resumed.priorCounts, [0]);
      t.deepEqual(resumed.frames, first.frames);
      await resumed.worker.sleep();

      const published = fixture.backing.getMeta();
      const { snapshot } = published;
      if (typeof snapshot?.ref !== 'string')
        throw Error('Expected published heap reference');
      t.like(published, {
        snapshot: { cut: 1, token: fixture.checkpoints[1].token },
        outboundBase: 1,
        hubDelivery: '1',
      });
      t.is(await fixture.journalBase(), 1);
      t.deepEqual(fixture.backing.readJournal(), []);

      const repeated = await fixture.start();
      await repeated.worker.wake();
      t.is(fixture.workers[2].heap, fixture.heapPath(snapshot.ref));
      t.is(fixture.workers[2].token, snapshot.token);
      t.deepEqual(repeated.frames, []);
      t.deepEqual(fixture.backing.getMeta(), published);
      t.true(repeated.worker.write(mutation(), '2'));
      await repeated.worker.wake();
      t.deepEqual(repeated.priorCounts, [1]);
      t.deepEqual(repeated.frames, [[2, 2]]);
    },
  );
}

const publicationFaults = harden(
  /** @type {const} */ ([
    ['worker', 'before-delete', 1],
    ['worker', 'after-delete', 1],
    ['worker', 'before-wal', 1],
    ['worker', 'after-wal', 1],
    ['worker', 'before-close', 1],
    ['worker', 'after-close', 1],
    ['worker', 'close-busy', 1],
    ['worker', 'wal-stat', 1],
    ['worker', 'journal-stat', 1],
    ['main', 'seed-write', 778],
    ['main', 'seed-sync', 1034],
    ['main', 'checkpoint-write', 778],
    ['main', 'checkpoint-sync', 1034],
    ['journal', 'delete-write', 778],
    ['journal', 'delete-sync', 1034],
    ['journal', 'wal-write', 778],
    ['journal', 'wal-sync', 1034],
  ]),
);
const publicationCandidate = process.env.IH_PUBLICATION_TEST_WORKER;
const publicationControl = process.env.IH_PUBLICATION_CONTROL_WORKER;
if (publicationCandidate && publicationControl) {
  const phase = 'SQLite first publication';
  const token = 'a5'.repeat(16);
  const entries = harden([journalEntry(1), journalEntry(2, Uint8Array.of(2))]);
  /** @param {Awaited<ReturnType<Awaited<ReturnType<typeof setup>>['start']>>} session */
  const deliver = async session => {
    for (const [index, entry] of entries.entries()) {
      if (!session.worker.write(Uint8Array.of(index + 1), entry.hubSequence))
        throw Error('First publication input was refused');
    }
    await session.worker.wake();
  };

  /** @param {ExecutionContext} t */
  const runControl = async t => {
    const fixture = await setup(t, phase, 'control', {
      binary: publicationControl,
      mode: 'control',
      target: -1,
    });
    const first = await fixture.start();
    await deliver(first);
    await first.worker.sleep();
    const meta = fixture.backing.getMeta();
    t.like(meta, {
      snapshot: { token, cut: 2 },
      outboundBase: 2,
      hubDelivery: '2',
    });
    t.deepEqual(first.outputBytes, ['AQA=', 'AgE=']);
    const reopened = await fixture.start();
    await reopened.worker.wake();
    t.deepEqual(reopened.outputBytes, []);
    t.true(reopened.worker.write(Uint8Array.of(3), '3'));
    await reopened.worker.wake();
    t.deepEqual(reopened.outputBytes, ['AwI=']);
    return {
      meta,
      frames: first.frames,
      bytes: first.outputBytes,
      nextFrames: reopened.frames,
      nextBytes: reopened.outputBytes,
    };
  };
  /** @type {Awaited<ReturnType<typeof runControl>> | undefined} */
  let control;

  for (const [role, mode, rc] of publicationFaults) {
    test.serial(
      `native SQLite first publication recovers after ${mode}`,
      async t => {
        const fixture = await setup(t, phase, mode, {
          binary: publicationCandidate,
          mode,
          target: 0,
        });
        control ??= await runControl(t);
        const first = await fixture.start();
        await deliver(first);
        const meta = fixture.backing.getMeta();
        const journal = fixture.journalBytes();
        t.deepEqual(fixture.backing.readJournal(), entries);
        t.deepEqual(first.outputBytes, control.bytes);
        await t.throwsAsync(() => first.worker.sleep(), {
          instanceOf: Error,
          message: /Ironhorse worker exited/,
        });
        t.deepEqual(fixture.readTrace(), [{ role, op: mode, armed: true, rc }]);
        t.true(fixture.workers[0].exited);
        const interrupted = /^(before|after)-/.test(mode);
        t.is(fixture.workers[0].exitCode, interrupted ? 86 : 1);
        t.deepEqual(fixture.checkpoints, [{ token, close: true }]);
        t.false(fixture.storage.events.includes('worker:reply'));
        t.deepEqual(fixture.backing.getMeta(), meta);
        t.is(meta.snapshot, undefined);
        t.is(meta.pendingSnapshot, undefined);
        const ref = powers.hashes.sha256Hex(new TextEncoder().encode(token));
        t.false(fs.existsSync(fixture.heapPath(ref)));
        t.is(fixture.journalBytes(), journal);
        t.is(await fixture.journalBase(), 0);

        const retry = await fixture.start();
        await retry.worker.wake();
        t.not(fixture.workers[1].heap, fixture.workers[0].heap);
        t.deepEqual(fixture.workers[1].beforeReplay, { meta, journal });
        t.deepEqual(
          fixture.workers[1].deliveries,
          entries.map(entry => entry.b64),
        );
        t.deepEqual(retry.frames, control.frames);
        t.deepEqual(retry.outputBytes, control.bytes);
        await retry.worker.sleep();
        t.deepEqual(fixture.backing.getMeta(), control.meta);
        t.is(await fixture.journalBase(), 2);
        t.deepEqual(fixture.backing.readJournal(), []);

        const reopened = await fixture.start();
        await reopened.worker.wake();
        t.is(fixture.workers[2].heap, fixture.heapPath(ref));
        t.is(fixture.workers[2].token, token);
        t.deepEqual(fixture.workers[2].deliveries, []);
        t.deepEqual(reopened.outputBytes, []);
        t.true(reopened.worker.write(Uint8Array.of(3), '3'));
        await reopened.worker.wake();
        t.deepEqual(reopened.frames, control.nextFrames);
        t.deepEqual(reopened.outputBytes, control.nextBytes);
      },
    );
  }
}
