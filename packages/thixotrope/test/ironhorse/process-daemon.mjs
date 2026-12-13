// @ts-check
import '@endo/init';
import { decodeBase64, encodeBase64 } from '@endo/base64';
import { E } from '@endo/eventual-send';
import { decodeHex } from '@endo/hex';
import { makeTcpNetLayer } from '@endo/ocapn/netlayer/tcp-testing';
import { syrupCodec } from '@endo/ocapn/syrup';
import { randomUUID } from 'node:crypto';
import * as fs from 'node:fs';
import { readFile } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

import {
  callerSource,
  counterSource,
} from '../../src/ironhorse/demo-counter-vats.js';
import { makeIronhorseEngine } from '../../src/ironhorse/ironhorse-engine.js';
import { readIronhorseLimits } from '../../src/ironhorse/ironhorse-limits.js';
import { makeNodePowers } from '../../src/platform/node/powers.js';
import { makeSyncFilePowers } from '../../src/platform/node/sync-files.js';
import { makeFsStore } from '../../src/store/store-fs.js';

import { readDelivery, readMarker } from './effect-replay.js';
import { makeThixotropeDaemon } from './observed-daemon.mjs';

const nodePowers = makeNodePowers();

const [statePath, startupPhase] = process.argv.slice(2);
const packagePath = fileURLToPath(new URL('../../', import.meta.url));
const workerBinary =
  process.env.THIXOTROPE_IRONHORSE_WORKER ??
  join(packagePath, '../../target/release/thixotrope-ironhorse-worker');
/** @import { ThixotropeStore } from '../../src/store/store.js' */
/** @import { WorkerEngine } from '../../src/core/worker-engine.js' */

const observationPath = process.env.THIXOTROPE_EFFECT_OBSERVATIONS;
const powerAction = process.env.THIXOTROPE_POWER_ACTION;
const sqliteTracePath = process.env.THIXOTROPE_POWER_SQLITE_TRACE;
const firstSeed = powerAction === 'first-seed';
/** @param {string | undefined} phase */
const journalModeCut = phase =>
  phase === 'first-delete-before-sync' ||
  phase === 'first-delete-after-sync' ||
  phase === 'first-wal-before-sync' ||
  phase === 'first-wal-after-sync';
const firstCheckpoint =
  powerAction === 'first-rename' ||
  powerAction === 'first-fold' ||
  journalModeCut(powerAction);
/** @typedef {{ heap: string, token: string, close: boolean }} CheckpointRequest */
/** @typedef {{ ref: unknown, token: string | undefined }} OwnerStart */
/**
 * @typedef {object} SqliteEvent
 * @property {string} role
 * @property {string} op
 * @property {number} offset
 * @property {number} length
 * @property {boolean} commit
 * @property {boolean} armed
 * @property {number} rc
 * @property {string} [boundary]
 * @property {number} [pid]
 * @property {number} [frameOffset]
 */
/** @type {CheckpointRequest | undefined} */
let checkpointRequest;
/** @type {OwnerStart | undefined} */
let ownerStart;
/** @type {string[] | undefined} */
let replayInputs = powerAction === 'read' ? [] : undefined;
/** @type {string} */
let ownerId;
/** @type {string | undefined} */
let recorderId;
/** @type {string | undefined} */
let armed = startupPhase;
let liveEffect = false;
let dispatchingEffect = false;
/** @type {number | undefined} */
let batchLastSequence;
/** @param {Record<string, unknown>} event */
const observe = event => {
  if (observationPath !== undefined) {
    fs.appendFileSync(observationPath, `${JSON.stringify(event)}\n`);
  }
};
/** @param {string} b64 */
const increment = b64 => {
  const method = readDelivery(decodeBase64(b64))?.method;
  return method === (recorderId === undefined ? 'incr' : 'incrAndFanOut');
};
/**
 * @param {string} phase
 * @param {object} [details]
 */
const boundary = (phase, details) => {
  if (armed !== phase) return;
  armed = undefined;
  process.send?.({ event: 'boundary', phase, ...details });
  // Stop synchronously at the boundary, without draining another task. The
  // parent then sends SIGKILL; there is no shutdown/crash helper on this path.
  process.kill(process.pid, 'SIGSTOP');
};
/** @param {unknown} error */
const reportError = error => {
  process.send?.({
    event: 'error',
    message: /** @type {Error} */ (error).message,
  });
};
const appendFailure = Error('injected destination journal append failure');
/** @type {string | undefined} */
let promotionPath;
/** @type {number | undefined} */
let recorderJournalFd;
/** @type {{ scratch: string, fd: number | undefined, synced: boolean } | undefined} */
let recorderRepair;
const syncFiles = makeSyncFilePowers({
  fs: {
    ...fs,
    renameSync: (source, destination) => {
      fs.renameSync(source, destination);
      if (destination === promotionPath) boundary('promotion-rename');
      if (
        armed === 'effect-repair-rename' &&
        recorderId !== undefined &&
        destination === join(statePath, 'workers', recorderId, 'journal.jsonl')
      ) {
        if (
          recorderRepair === undefined ||
          source !== recorderRepair.scratch ||
          !recorderRepair.synced ||
          recorderRepair.fd !== undefined
        ) {
          throw Error('Recorder journal repair did not sync its replacement');
        }
        boundary('effect-repair-rename', {
          repair: { recorderId, scratch: source, destination, synced: true },
        });
      }
    },
    openSync: (path, flags, mode) => {
      const fd = fs.openSync(path, flags, mode);
      if (
        armed === 'effect-recovery-sync' &&
        recorderId !== undefined &&
        flags === 'r' &&
        path === join(statePath, 'workers', recorderId, 'journal.jsonl')
      ) {
        recorderJournalFd = fd;
      }
      if (
        armed === 'effect-repair-rename' &&
        recorderId !== undefined &&
        flags === 'wx' &&
        typeof path === 'string'
      ) {
        const journal = join(statePath, 'workers', recorderId, 'journal.jsonl');
        if (
          path.startsWith(`${journal}.`) &&
          /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}\.tmp$/.test(
            path.slice(journal.length + 1),
          )
        ) {
          recorderRepair = { scratch: path, fd, synced: false };
        }
      }
      return fd;
    },
    closeSync: fd => {
      if (fd === recorderJournalFd) recorderJournalFd = undefined;
      fs.closeSync(fd);
      if (recorderRepair?.fd === fd) recorderRepair.fd = undefined;
    },
    fsyncSync: fd => {
      fs.fsyncSync(fd);
      if (fd === recorderJournalFd) boundary('effect-recovery-sync');
      if (recorderRepair?.fd === fd) recorderRepair.synced = true;
    },
  },
  dirname,
  randomUUID,
  getUserId: () => process.getuid?.(),
});
const rawStore = makeFsStore(
  {
    ...nodePowers,
    syncFiles: {
      ...syncFiles,
      appendTextDurable: (path, text) => {
        if (
          (armed === 'failed-destination-append' ||
            armed === 'effect-no-newline' ||
            armed === 'effect-partial') &&
          recorderId !== undefined &&
          path === join(statePath, 'workers', recorderId, 'journal.jsonl') &&
          readMarker(decodeBase64(JSON.parse(text).b64))?.name === 'sync'
        ) {
          if (daemon.getWorker(recorderId).isAwake())
            throw Error('recorder was awake at first live append');
          if (!text.endsWith('}\n'))
            throw Error('Unexpected journal line suffix');
          const omitted =
            armed === 'effect-partial'
              ? 2
              : armed === 'effect-no-newline'
                ? 1
                : 0;
          // Leave the injected bytes visible before the journal can sync them.
          fs.appendFileSync(path, text.slice(0, text.length - omitted));
          throw appendFailure;
        }
        syncFiles.appendTextDurable(path, text);
      },
    },
  },
  statePath,
);
/** @type {ThixotropeStore} */
const store = harden({
  ...rawStore,
  setHubState: state => {
    if (
      recorderId !== undefined &&
      (armed === 'before-hub-commit' || armed === 'after-hub-commit') &&
      batchLastSequence !== undefined &&
      state.sessions[ownerId]?.processedUpTo === String(batchLastSequence)
    ) {
      const markers = state.sessions[recorderId].queue
        .map(hex => readMarker(decodeHex(hex)))
        .filter(Boolean);
      if (
        markers.length === 3 &&
        markers.every(
          (marker, index) =>
            marker.name === ['sync', 'job', 'nested'][index] &&
            marker.count === 1n,
        )
      ) {
        boundary('before-hub-commit');
        rawStore.setHubState(state);
        boundary('after-hub-commit');
        return;
      }
    }
    rawStore.setHubState(state);
  },
  provideWorkerStore: id => {
    const s = rawStore.provideWorkerStore(id);
    return harden({
      ...s,
      appendJournal: entry => {
        try {
          s.appendJournal(entry);
        } catch (error) {
          if (error === appendFailure) {
            if (armed === 'effect-no-newline' || armed === 'effect-partial') {
              boundary(armed);
            } else {
              boundary('failed-destination-append');
            }
          }
          throw error;
        }
        const { b64 } = /** @type {{ b64: string }} */ (entry);
        if (id === ownerId && armed === 'journal' && increment(b64))
          boundary('journal');
        if (id === recorderId) {
          const marker = readMarker(decodeBase64(b64));
          if (marker !== undefined) {
            const awake = daemon?.getWorker(id).isAwake();
            observe({ event: 'marker-append', name: marker.name, awake });
            if (liveEffect && marker.name === 'sync' && awake !== false) {
              throw Error('recorder was awake at first live append');
            }
            boundary('after-first-destination-append');
          }
        }
      },
      setMeta: meta => {
        if (id !== ownerId || armed === undefined) {
          s.setMeta(meta);
          return;
        }
        const previous = s.getMeta();
        if (meta.pendingSnapshot && armed === 'fail-intent-write') {
          armed = undefined;
          throw Error('injected checkpoint intent write failure');
        }
        const { pendingSnapshot: intent } = previous;
        const { snapshot } = meta;
        if (
          armed === 'promotion-rename' &&
          intent !== undefined &&
          meta.pendingSnapshot === undefined &&
          snapshot?.ref === intent.ref &&
          snapshot.token === intent.token &&
          snapshot.cut === intent.cut &&
          meta.outboundBase === intent.outboundBase &&
          meta.hubDelivery === intent.hubDelivery
        ) {
          promotionPath = join(statePath, 'workers', ownerId, 'meta.json');
          try {
            s.setMeta(meta);
          } finally {
            promotionPath = undefined;
          }
          return;
        }
        s.setMeta(meta);
        if (meta.pendingSnapshot && !previous.pendingSnapshot) {
          boundary('checkpoint-intent');
        }
        if (previous.pendingSnapshot && !meta.pendingSnapshot) {
          boundary(
            'checkpoint-recovery',
            powerAction === undefined ? undefined : { ownerStart },
          );
        }
        if (
          meta.snapshot &&
          !meta.pendingSnapshot &&
          (meta.snapshot.token !== previous.snapshot?.token ||
            meta.snapshot.cut !== previous.snapshot?.cut)
        ) {
          boundary('snapshot');
        }
      },
    });
  },
});
const snapshotDir = resolve(statePath, 'heaps', 'snapshots');
const incarnationDir = resolve(statePath, 'heaps', 'incarnations');

/** @param {string} heap */
const isOwnerHeap = heap => {
  if (ownerId === undefined) return false;
  if (firstCheckpoint) {
    return (
      basename(heap) === 'heap.sqlite' &&
      dirname(dirname(heap)) === incarnationDir &&
      basename(dirname(heap)).startsWith(`vat-owner-${ownerId.slice(0, 8)}-`)
    );
  }
  const ref = rawStore.provideWorkerStore(ownerId).getMeta().snapshot?.ref;
  return typeof ref === 'string' && heap === join(snapshotDir, `${ref}.sqlite`);
};

const files = harden({
  ...nodePowers.files,
  rename: async (source, destination) => {
    await nodePowers.files.rename(source, destination);
    const request = checkpointRequest;
    if (
      armed !== 'first-rename' ||
      request === undefined ||
      request.heap !== source
    ) {
      return;
    }
    const ref = nodePowers.hashes.sha256Hex(
      new TextEncoder().encode(request.token),
    );
    if (destination !== join(snapshotDir, `${ref}.sqlite`)) {
      throw Error('unexpected first checkpoint destination');
    }
    boundary('first-rename', {
      checkpointRequest: request,
      rename: { source, destination },
    });
  },
});

/**
 * @param {string} path
 * @param {number} pid
 * @param {string} phase
 * @param {CheckpointRequest} request
 * @param {OwnerStart} [started]
 * @param {Uint8Array} [journalBeforeTrim]
 */
const waitForSqliteCut = async (
  path,
  pid,
  phase,
  request,
  started,
  journalBeforeTrim,
) => {
  await null;
  while (armed === phase) {
    // eslint-disable-next-line no-await-in-loop
    const text = await readFile(path, 'utf8');
    // The last record may be in flight. Wait for a complete cut record and
    // for the exact worker to stop before freezing the daemon.
    const events = /** @type {SqliteEvent[]} */ (
      text
        .slice(0, text.lastIndexOf('\n') + 1)
        .split('\n')
        .filter(Boolean)
        .map(line => JSON.parse(line))
        .filter(event => event.armed)
    );
    const end = events.at(-1);
    if (end?.op === 'cut') {
      if (end.boundary !== phase || end.pid !== pid) {
        throw Error('unexpected SQLite cut witness');
      }
      // eslint-disable-next-line no-await-in-loop
      const status = await readFile(`/proc/${pid}/status`, 'utf8');
      if (/^State:\s+T\b/m.test(status)) {
        // Journal mode switches write the main database header without
        // appending a WAL frame. Keep the full armed trace in those cases.
        const start = journalModeCut(phase)
          ? 0
          : events.findLastIndex(
              event =>
                event.role === 'wal' &&
                event.op === 'write' &&
                event.commit &&
                event.offset === end.frameOffset &&
                event.rc === 0,
            );
        if (start < 0) {
          throw Error('invalid SQLite boundary trace');
        }
        boundary(phase, {
          checkpointRequest: request,
          sqliteTrace: events.slice(start),
          ownerStart: started,
          journalBeforeTrim,
        });
        return;
      }
    }
    // eslint-disable-next-line no-await-in-loop
    await delay(10, undefined, { ref: false });
  }
};

/** @import { ProcessPowers } from '../../src/platform/processes.js' */
/** @type {ProcessPowers} */
const processes = harden({
  ...nodePowers.processes,
  spawn: (executable, args, options) => {
    const heap = args[0];
    if (!heap?.endsWith('.sqlite')) {
      return nodePowers.processes.spawn(executable, args, options);
    }
    const owner =
      powerAction !== undefined &&
      (sqliteTracePath !== undefined || firstCheckpoint) &&
      isOwnerHeap(heap);
    const trace = owner ? sqliteTracePath : undefined;
    const env = { ...options.env };
    if (trace !== undefined && powerAction !== undefined) {
      for (const [key, value] of Object.entries(options.env ?? process.env)) {
        if (value !== undefined) env[key] = value;
      }
      env.IH_SQLITE_HEAP = heap;
      env.IH_SQLITE_TRACE = trace;
      env.IH_SQLITE_FAULT = powerAction;
    }
    const child = nodePowers.processes.spawn(
      executable,
      args,
      trace === undefined ? options : { ...options, env },
    );
    let checkpointRequested = false;
    return harden({
      ...child,
      input: fd => {
        const stream = child.input(fd);
        if (!stream || fd !== 0) return stream;
        return harden({
          ...stream,
          write: text => {
            if (armed === 'checkpoint-commit') {
              const request = JSON.parse(text);
              checkpointRequested =
                request.op === 'checkpoint' && request.close === false;
            }
            if (owner && powerAction !== undefined && armed === powerAction) {
              const { op, token, close } = JSON.parse(text);
              if (op === 'checkpoint') {
                if (close !== firstCheckpoint || typeof token !== 'string') {
                  throw Error(
                    'unexpected checkpoint request at power boundary',
                  );
                }
                const request = { heap, token, close };
                checkpointRequest = request;
                if (trace !== undefined) {
                  // Keep the journal bytes from before the worker can reply
                  // and the host can publish the cut and trim the journal.
                  const publishedFold =
                    powerAction === 'published-fold' ||
                    powerAction === 'published-partial-fold';
                  const journalBeforeTrim = publishedFold
                    ? fs.readFileSync(
                        join(statePath, 'workers', ownerId, 'journal.jsonl'),
                      )
                    : undefined;
                  fs.writeFileSync(`${trace}.armed`, '', {
                    flag: 'wx',
                    mode: 0o600,
                  });
                  void waitForSqliteCut(
                    trace,
                    child.pid,
                    powerAction,
                    request,
                    publishedFold ? ownerStart : undefined,
                    journalBeforeTrim,
                  ).catch(reportError);
                }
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
                  if (checkpointRequested && JSON.parse(line).op === 'result') {
                    checkpointRequested = false;
                    // The checkpoint committed. Stop before passing the reply
                    // to the engine that would let the host promote the intent.
                    boundary('checkpoint-commit');
                  }
                  yield line;
                }
              },
            },
    });
  },
});
const rawEngine = makeIronhorseEngine(
  { ...nodePowers, files, processes },
  {
    workerBinary,
    bootPaths: ['boot.js', 'worker-peer.js'].map(name =>
      join(
        process.env.THIXOTROPE_BOOT_DIR ?? join(packagePath, 'dist-ironhorse'),
        name,
      ),
    ),
    storePath: join(statePath, 'heaps'),
    ...readIronhorseLimits(nodePowers.environment),
  },
);
/** @type {WorkerEngine} */
const engine = harden({
  ...rawEngine,
  start: async options => {
    let active = false;
    const worker = await rawEngine.start({
      ...options,
      onOutboundBatch:
        options.onOutboundBatch === undefined
          ? undefined
          : frames => {
              if (active && frames.length > 0) boundary('heap');
              options.onOutboundBatch?.(frames);
              if (active && frames.length > 0) boundary('output');
            },
      onOutbound: frame => {
        if (active) boundary('heap');
        options.onOutbound(frame);
        if (active) boundary('output');
      },
    });
    const owner = options.debugName === `owner(${ownerId?.slice(0, 8)})`;
    if (powerAction !== undefined && owner) {
      ownerStart = {
        ref: options.snapshot ?? null,
        token: worker.checkpointToken,
      };
    }
    return harden({
      ...worker,
      deliver: async message => {
        const b64 =
          message.t === 'f' && typeof message.b64 === 'string'
            ? message.b64
            : undefined;
        active =
          options.debugName.startsWith('owner(') &&
          b64 !== undefined &&
          increment(b64);
        if (active && recorderId !== undefined) {
          dispatchingEffect = true;
          observe({ event: 'dispatch', workerId: ownerId, b64 });
        }
        try {
          await worker.deliver(message);
          if (owner && b64 !== undefined) replayInputs?.push(b64);
          if (
            dispatchingEffect &&
            active &&
            liveEffect &&
            armed !== undefined
          ) {
            process.send?.({
              event: 'error',
              message: `boundary not reached: ${armed}`,
            });
          }
          if (
            liveEffect &&
            options.debugName.startsWith('recorder(') &&
            b64 !== undefined &&
            readMarker(decodeBase64(b64))?.name === 'nested'
          ) {
            liveEffect = false;
            process.send?.({ event: 'effect-delivered' });
          }
        } finally {
          if (active) {
            dispatchingEffect = false;
            batchLastSequence = undefined;
          }
          active = false;
        }
      },
    });
  },
});
const start = () =>
  makeThixotropeDaemon(nodePowers, {
    store,
    engine,
    codec: syrupCodec,
    observeWorkerBatch: (workerId, frames) => {
      if (!dispatchingEffect || workerId !== ownerId) return;
      batchLastSequence = frames.at(-1)?.sequenceNumber;
      observe({
        event: 'batch',
        workerId,
        frames: frames.map(({ bytes, sequenceNumber }) => ({
          b64: encodeBase64(bytes),
          sequenceNumber,
        })),
      });
      boundary('before-replay-sink');
    },
    makeNetlayer: ({ handlers, logger }) =>
      makeTcpNetLayer({ handlers, logger }),
  });
/**
 * @typedef {object} FixtureConfig
 * @property {string} ownerId
 * @property {string} publication
 * @property {string} [recorderId]
 * @property {string} [recorderPublication]
 */
let daemon;
/** @type {FixtureConfig | undefined} */
let config;
try {
  try {
    config = JSON.parse(
      await readFile(join(statePath, 'process.json'), 'utf8'),
    );
  } catch (error) {
    if (/** @type {NodeJS.ErrnoException} */ (error).code !== 'ENOENT')
      throw error;
  }
  if (config !== undefined) ownerId = config.ownerId;
  recorderId = config?.recorderId;
  daemon = await start();
  /** @type {string | undefined} */
  let seedCount;
  if (!config) {
    const owner = await daemon.createWorker({ debugLabel: 'owner' });
    ownerId = owner.workerId;
    if (observationPath !== undefined) {
      const recorderVat = await daemon.createWorker({ debugLabel: 'recorder' });
      recorderId = recorderVat.workerId;
      const recorder = await recorderVat.evaluate(`
        (() => {
          const markers = [];
          return Far('Recorder', {
            appendMarker: (name, count) => {
              markers.push(harden([name, count]));
            },
            read: () => harden([...markers]),
          });
        })()
      `);
      const counter = await owner.evaluate(
        `
          (() => {
            let count = 0n;
            return Far('Counter', {
              incrAndFanOut: () => {
                count += 1n;
                E.sendOnly(recorder).appendMarker('sync', count);
                Promise.resolve()
                  .then(() => E.sendOnly(recorder).appendMarker('job', count))
                  .then(() => E.sendOnly(recorder).appendMarker('nested', count));
              },
              read: () => count,
            });
          })()
        `,
        { recorder },
      );
      config = {
        ownerId,
        publication: daemon.publish(counter),
        recorderId,
        recorderPublication: daemon.publish(recorder),
      };
    } else {
      const guest = await daemon.createWorker({ debugLabel: 'guest' });
      const counter = await owner.evaluate(counterSource);
      const caller = await guest.evaluate(callerSource, { counter });
      config = { ownerId, publication: daemon.publish(caller) };
      if (powerAction === 'fold-seed')
        seedCount = String(await E(caller).read());
    }
    syncFiles.writeTextAtomic(
      join(statePath, 'process.json'),
      JSON.stringify(config),
    );
    if (recorderId === undefined && !firstSeed) {
      await daemon.shutdown();
      daemon = await start();
    }
  }
  if (
    (startupPhase === 'before-replay-sink' ||
      startupPhase === 'effect-recovery-sync' ||
      startupPhase === 'effect-repair-rename') &&
    armed !== undefined
  ) {
    throw Error(`boundary not reached: ${startupPhase}`);
  }
  const startupInputs = replayInputs;
  replayInputs = undefined;
  process.send?.(
    powerAction === undefined
      ? { event: 'ready' }
      : {
          event: 'ready',
          ownerStart,
          ...(seedCount === undefined ? {} : { seedCount }),
          ...(startupInputs === undefined ? {} : { startupInputs }),
        },
  );
} catch (error) {
  reportError(error);
  process.exit(1);
}
process.on('message', async message => {
  const { command, phase } = /** @type {{command: string, phase?: string}} */ (
    message
  );
  try {
    if (config === undefined) throw Error('missing fixture configuration');
    if (command === 'kill-at') {
      const caller = await daemon.lookup(config.publication);
      if (
        phase === 'snapshot' ||
        phase === 'promotion-rename' ||
        phase === 'checkpoint-intent' ||
        phase === 'checkpoint-commit' ||
        phase === 'fail-intent-write' ||
        (phase === powerAction &&
          (firstCheckpoint || sqliteTracePath !== undefined))
      ) {
        const count = await E(caller).incr();
        if (
          (firstCheckpoint || sqliteTracePath !== undefined) &&
          count !== 1n
        ) {
          throw Error(`unexpected increment result: ${count}`);
        }
        armed = phase;
        await daemon.getWorker(ownerId).sleep();
      } else {
        armed = phase;
        await E(caller).incr();
      }
      throw Error(`boundary not reached: ${phase}`);
    }
    if (command === 'effect-trigger') {
      if (recorderId === undefined) throw Error('missing recorder');
      const counter = await daemon.lookup(config.publication);
      if (daemon.getWorker(recorderId).isAwake()) {
        throw Error('recorder was awake before trigger');
      }
      armed = phase;
      liveEffect = true;
      E.sendOnly(counter).incrAndFanOut();
    }
    if (command === 'effect-read') {
      const { recorderPublication } = config;
      if (recorderPublication === undefined) throw Error('missing recorder');
      const counter = await daemon.lookup(config.publication);
      const recorder = await daemon.lookup(recorderPublication);
      const count = await E(counter).read();
      const markers = await E(recorder).read();
      process.send?.({
        event: 'result',
        count,
        markers,
      });
    }
    if (command === 'effect-sleep') {
      if (recorderId === undefined) throw Error('missing recorder');
      await daemon.getWorker(ownerId).sleep();
      await daemon.getWorker(recorderId).sleep();
      process.send?.({
        event: 'slept',
        awake: daemon.inspectWorkers().map(row => row.awake),
      });
    }
    if (command === 'probe') {
      const worker = await daemon.createWorker();
      process.send?.({
        event: 'result',
        value: await worker.evaluate('6 * 7'),
      });
    }
    if (command === 'read') {
      const caller = await daemon.lookup(config.publication);
      process.send?.({
        event: 'result',
        count: String(await E(caller).read()),
        ...(powerAction === undefined ? {} : { ownerStart }),
      });
    }
    if (command === 'stop') {
      if (firstSeed) {
        await daemon.crash();
      } else {
        await daemon.shutdown();
      }
      process.disconnect?.();
    }
  } catch (error) {
    reportError(error);
  }
});
