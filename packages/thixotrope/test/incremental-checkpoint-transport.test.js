// @ts-check
import test from '@endo/ses-ava/test.js';

import { encodeBase64 } from '@endo/base64';
import harden from '@endo/harden';
import { makePromiseKit } from '@endo/promise-kit';

import { makeMeasuredEngine } from '../src/control/measured-engine.js';
import { makeDurableWorkerTransport } from '../src/core/durable-worker-transport.js';
import { makeNodePowers } from '../src/platform/node/powers.js';
import { makeMemoryStore } from '../src/store/store-memory.js';

/** @import { ExecutionContext } from 'ava' */
/** @import { PromiseKit } from '@endo/promise-kit' */
/** @import { WorkerEngine } from '../src/core/worker-engine.js' */
/** @import { WorkerMeta, WorkerStore } from '../src/store/store.js' */

const nodePowers = makeNodePowers();
const workerId = 'd'.repeat(32);
const ref = 'stable heap reference';

/** @param {ExecutionContext} t */
const setup = t => {
  let clock = 0;
  /** @param {number} milliseconds */
  const advanceTime = milliseconds => {
    clock += milliseconds;
  };
  const powers = {
    ...nodePowers,
    timers: { ...nodePowers.timers, monotonicNow: () => clock },
  };
  const backing = makeMemoryStore().provideWorkerStore(workerId);
  backing.setMeta({ startNotify: 'preserve me' });
  const events = {
    starts: 0,
    inits: 0,
    commits: 0,
    releases: 0,
    metaWrites: 0,
    trims: 0,
    /** @type {boolean[]} */
    sleeping: [],
    /** @type {Array<[number, number]>} */
    frames: [],
  };
  const faults = {
    /** @type {(restoring: boolean) => void} */
    beforeStart: () => {},
    beforeInit: () => {},
    /** @type {(count: number) => Promise<void>} */
    beforeDeliver: async () => {},
    emitFrames: true,
    beforeCommit: () => {},
    afterCommit: () => {},
    /** @type {(meta: WorkerMeta) => void} */
    beforeSetMeta: () => {},
    /** @type {(meta: WorkerMeta) => void} */
    afterSetMeta: () => {},
    beforeExit: async () => {},
  };
  let open = false;
  let nextToken = 1n;
  const reserve = () => {
    const token = nextToken.toString(16).padStart(32, '0');
    nextToken += 1n;
    return token;
  };
  /** @type {{ token: string, count: number } | undefined} */
  let heap;
  /** @type {WorkerStore} */
  const store = {
    ...backing,
    setMeta: meta => {
      faults.beforeSetMeta(meta);
      backing.setMeta(meta);
      events.metaWrites += 1;
      faults.afterSetMeta(meta);
    },
    truncateJournal: cut => {
      backing.truncateJournal(cut);
      events.trims += 1;
    },
  };
  /** @type {WorkerEngine} */
  const engine = {
    canSnapshot: true,
    start: async ({ onOutbound, snapshot }) => {
      t.false(open, 'the previous writer has exited');
      faults.beforeStart(snapshot !== null);
      let count = 0;
      let checkpointToken;
      if (snapshot === null) {
        checkpointToken = reserve();
      } else {
        t.is(snapshot, ref);
        if (heap === undefined) throw Error('missing fake heap');
        ({ count, token: checkpointToken } = heap);
      }
      events.starts += 1;
      open = true;
      return {
        checkpointToken,
        deliver: async message => {
          if (message.t === 'init') {
            events.inits += 1;
            faults.beforeInit();
          } else {
            count += 1;
            await faults.beforeDeliver(count);
            if (faults.emitFrames) {
              onOutbound({ t: 'f', b64: encodeBase64(Uint8Array.of(count)) });
            }
          }
        },
        snapshot: async (prepare, sleeping = false) => {
          if (prepare === undefined) throw Error('missing prepare callback');
          events.sleeping.push(sleeping);
          const token = reserve();
          prepare(ref, token);
          faults.beforeCommit();
          heap = { token, count };
          events.commits += 1;
          faults.afterCommit();
          return ref;
        },
        terminate: async () => {
          await faults.beforeExit();
          open = false;
        },
      };
    },
    releaseSnapshot: async snapshot => {
      t.is(snapshot, ref);
      t.false(open, 'the last writer has exited');
      events.releases += 1;
    },
  };
  const measured = makeMeasuredEngine(engine, powers.timers);
  /** @param {number} [snapshotEveryDeliveries] */
  const startTransport = snapshotEveryDeliveries => {
    const transport = makeDurableWorkerTransport(powers, {
      workerId,
      store,
      engine: measured.engine,
      snapshotEveryDeliveries,
      onFrame: (bytes, seq) => events.frames.push([seq, bytes[0]]),
    });
    t.teardown(() => transport.crash());
    return transport;
  };
  return {
    advanceTime,
    events,
    faults,
    store,
    startTransport,
    timings: measured.timings,
  };
};

const zeroTiming = harden({ count: 0, milliseconds: 0 });
const zeroTimings = harden({
  coldStart: zeroTiming,
  restore: zeroTiming,
  init: zeroTiming,
  replay: zeroTiming,
  live: zeroTiming,
  checkpoint: zeroTiming,
  sleepSnapshot: zeroTiming,
  sleep: zeroTiming,
});

test('per-worker timings measure settled operations without queue wait', async t => {
  t.timeout(5000);
  const { advanceTime, faults, store, startTransport, timings } = setup(t);
  const worker = startTransport(1);
  faults.beforeStart = restoring => advanceTime(restoring ? 3.5 : 2.5);
  faults.beforeInit = () => advanceTime(5);
  faults.beforeCommit = () => advanceTime(11);
  faults.beforeExit = async () => advanceTime(13);

  t.false(worker.isPending());
  t.deepEqual(worker.timings(), zeroTimings);
  await worker.sleep();
  t.deepEqual(worker.timings(), zeroTimings);
  await worker.wake();
  const started = {
    ...zeroTimings,
    coldStart: { count: 1, milliseconds: 2.5 },
    init: { count: 1, milliseconds: 5 },
  };
  t.deepEqual(worker.timings(), started);
  await worker.wake();
  t.deepEqual(worker.timings(), started);

  /** @type {PromiseKit<void>} */
  const delivering = makePromiseKit();
  /** @type {PromiseKit<void>} */
  const finish = makePromiseKit();
  /** @type {PromiseKit<void>} */
  const deliveringSecond = makePromiseKit();
  /** @type {PromiseKit<void>} */
  const finishSecond = makePromiseKit();
  /** @type {PromiseKit<void>} */
  const published = makePromiseKit();
  t.teardown(() => {
    finish.resolve();
    finishSecond.resolve();
  });
  faults.beforeDeliver = async count => {
    advanceTime(7);
    if (count === 1) {
      delivering.resolve();
      return finish.promise;
    }
    deliveringSecond.resolve();
    return finishSecond.promise;
  };
  faults.afterSetMeta = meta => {
    if (meta.pendingSnapshot === undefined) {
      advanceTime(17);
      published.resolve();
    }
  };

  t.true(worker.write(Uint8Array.of(0), '1'));
  t.true(worker.isPending(), 'delivery submission marks work pending');
  await delivering.promise;
  t.true(worker.write(Uint8Array.of(0), '2'));
  advanceTime(23);
  const inFlight = worker.timings();
  t.deepEqual(inFlight, started);
  finish.resolve();
  await deliveringSecond.promise;
  t.true(worker.isPending(), 'settling one delivery leaves the next pending');
  finishSecond.resolve();
  await published.promise;
  await worker.wake();
  t.false(worker.isPending(), 'all work has settled');
  const checkpointed = {
    ...started,
    live: { count: 2, milliseconds: 37 },
    checkpoint: { count: 1, milliseconds: 11 },
  };
  t.deepEqual(worker.timings(), checkpointed);
  t.deepEqual(inFlight, started, 'a previous observation stays unchanged');

  await worker.sleep();
  const clean = {
    ...checkpointed,
    sleep: { count: 1, milliseconds: 13 },
  };
  t.deepEqual(worker.timings(), clean);
  await worker.sleep();
  t.deepEqual(worker.timings(), clean);

  // The wake delivers both the old journal entry and its triggering write.
  store.appendJournal({ b64: 'AA==', hubSequence: '3' });
  t.true(worker.write(Uint8Array.of(0), '4'));
  await worker.sleep();
  const dirty = {
    ...checkpointed,
    restore: { count: 1, milliseconds: 3.5 },
    replay: { count: 2, milliseconds: 14 },
    sleepSnapshot: { count: 1, milliseconds: 11 },
    sleep: { count: 2, milliseconds: 54 },
  };
  t.deepEqual(worker.timings(), dirty);
  t.true(worker.write(Uint8Array.of(0), '4'));
  await worker.sleep();
  t.deepEqual(
    worker.timings(),
    dirty,
    'the duplicate does not wake the worker',
  );

  const successor = startTransport();
  t.deepEqual(successor.timings(), zeroTimings);
  await successor.wake();
  t.deepEqual(successor.timings(), {
    ...zeroTimings,
    restore: { count: 1, milliseconds: 3.5 },
  });
  t.deepEqual(worker.timings(), dirty);
  t.deepEqual(timings(), {
    wake: { count: 3, milliseconds: 9.5 },
    delivery: { count: 5, milliseconds: 56 },
    snapshot: { count: 2, milliseconds: 22 },
  });
});

test('a detached worker remains pending until termination succeeds', async t => {
  t.timeout(5000);
  const { faults, startTransport } = setup(t);
  const worker = startTransport();
  await worker.wake();

  /** @type {PromiseKit<void>} */
  const terminating = makePromiseKit();
  /** @type {PromiseKit<void>} */
  const finish = makePromiseKit();
  t.teardown(() => finish.resolve());
  faults.beforeExit = async () => {
    faults.beforeExit = async () => {};
    terminating.resolve();
    await finish.promise;
    throw Error('worker exit failed');
  };
  const failed = t.throwsAsync(() => worker.crash(), {
    message: /worker exit failed/,
  });
  await terminating.promise;
  t.false(worker.isAwake());
  t.true(worker.isPending());
  finish.resolve();
  await failed;
  t.true(worker.isPending(), 'the detached worker still needs to terminate');
  await worker.crash();
  t.false(worker.isPending());
});

test('per-worker timings count each failed attempt and retry', async t => {
  const { advanceTime, faults, store, startTransport } = setup(t);
  const worker = startTransport();
  faults.beforeStart = () => {
    advanceTime(3);
    throw Error('worker start failed');
  };
  await t.throwsAsync(() => worker.wake(), { message: /worker start failed/ });
  t.false(worker.isPending(), 'a rejected operation clears pending status');
  t.deepEqual(worker.timings(), {
    ...zeroTimings,
    coldStart: { count: 1, milliseconds: 3 },
  });

  faults.beforeStart = () => advanceTime(3);
  faults.beforeInit = () => {
    advanceTime(5);
    throw Error('worker init failed');
  };
  faults.beforeExit = async () => advanceTime(11);
  await t.throwsAsync(() => worker.wake(), { message: /worker init failed/ });
  t.deepEqual(worker.timings(), {
    ...zeroTimings,
    coldStart: { count: 2, milliseconds: 6 },
    init: { count: 1, milliseconds: 5 },
  });

  faults.beforeInit = () => advanceTime(5);
  faults.beforeCommit = () => {
    advanceTime(7);
    throw Error('worker snapshot failed');
  };
  await worker.wake();
  await t.throwsAsync(() => worker.sleep(), {
    message: /worker snapshot failed/,
  });
  const failedSleep = {
    ...zeroTimings,
    coldStart: { count: 3, milliseconds: 9 },
    init: { count: 2, milliseconds: 10 },
    sleepSnapshot: { count: 1, milliseconds: 7 },
    sleep: { count: 1, milliseconds: 18 },
  };
  t.deepEqual(worker.timings(), failedSleep);

  faults.beforeCommit = () => advanceTime(7);
  await worker.wake();
  await worker.sleep();
  const checkpointed = {
    ...failedSleep,
    coldStart: { count: 4, milliseconds: 12 },
    init: { count: 3, milliseconds: 15 },
    sleepSnapshot: { count: 2, milliseconds: 14 },
    sleep: { count: 2, milliseconds: 36 },
  };
  t.deepEqual(worker.timings(), checkpointed);

  faults.beforeStart = () => {
    advanceTime(13);
    throw Error('worker restore failed');
  };
  store.appendJournal({ b64: 'AA==', hubSequence: '1' });
  await t.throwsAsync(() => worker.wake(), {
    message: /worker restore failed/,
  });
  t.deepEqual(worker.timings(), {
    ...checkpointed,
    restore: { count: 1, milliseconds: 13 },
  });

  faults.beforeStart = () => advanceTime(13);
  faults.beforeDeliver = async () => {
    advanceTime(17);
    throw Error('worker replay failed');
  };
  await t.throwsAsync(() => worker.wake(), { message: /worker replay failed/ });
  t.deepEqual(worker.timings(), {
    ...checkpointed,
    restore: { count: 2, milliseconds: 26 },
    replay: { count: 1, milliseconds: 17 },
  });

  faults.beforeDeliver = async () => advanceTime(17);
  await worker.wake();
  t.deepEqual(worker.timings(), {
    ...checkpointed,
    restore: { count: 3, milliseconds: 39 },
    replay: { count: 2, milliseconds: 34 },
  });

  faults.beforeDeliver = async () => {
    advanceTime(19);
    throw Error('worker live delivery failed');
  };
  t.true(worker.write(Uint8Array.of(0), '2'));
  // The queue reaches sleep after the failure has closed the incarnation.
  await worker.sleep();
  t.false(worker.isAwake());
  t.deepEqual(worker.timings(), {
    ...checkpointed,
    restore: { count: 3, milliseconds: 39 },
    replay: { count: 2, milliseconds: 34 },
    live: { count: 1, milliseconds: 19 },
  });
  faults.beforeDeliver = async () => advanceTime(17);
  await worker.wake();
  t.deepEqual(worker.timings(), {
    ...checkpointed,
    restore: { count: 4, milliseconds: 52 },
    replay: { count: 4, milliseconds: 68 },
    live: { count: 1, milliseconds: 19 },
  });
});

test('incremental cadence advances the cut with the same incarnation', async t => {
  t.timeout(5000);
  const { events, faults, store, startTransport } = setup(t);
  const worker = startTransport(1);
  await worker.wake();
  for (const sequence of [1, 2]) {
    /** @type {PromiseKit<void>} */
    const published = makePromiseKit();
    faults.afterSetMeta = meta => {
      if (
        meta.snapshot?.cut === sequence &&
        meta.pendingSnapshot === undefined
      ) {
        published.resolve();
      }
    };
    t.true(worker.write(Uint8Array.of(0), String(sequence)));
    // eslint-disable-next-line no-await-in-loop
    await published.promise;
  }
  await worker.wake();
  t.true(worker.isAwake());
  t.is(events.starts, 1);
  t.is(events.commits, 2);
  t.is(events.releases, 0);
  t.is(store.readJournal().length, 0);
  t.like(store.getMeta().snapshot, { ref, cut: 2 });
  t.deepEqual(events.frames, [
    [1, 1],
    [2, 2],
  ]);
  t.deepEqual(events.sleeping, [false, false]);
  const checkpoint = store.getMeta();
  const { metaWrites, trims } = events;
  await worker.sleep();
  t.false(worker.isAwake());
  t.deepEqual(store.getMeta(), checkpoint);
  t.is(events.commits, 2);
  t.is(events.metaWrites, metaWrites);
  t.is(events.trims, trims);
});

test('incremental sleep preserves a clean cut-zero snapshot and checkpoints deliveries', async t => {
  const { events, faults, store, startTransport, timings } = setup(t);
  const worker = startTransport();
  await worker.wake();
  await worker.sleep();
  const initial = store.getMeta();
  t.like(initial.snapshot, { ref, cut: 0 });
  t.deepEqual(events.sleeping, [true]);
  t.is(timings().snapshot.count, 1);
  const { metaWrites, trims } = events;

  await worker.wake();
  await worker.sleep();
  t.false(worker.isAwake());
  t.deepEqual(store.getMeta(), initial);
  t.is(events.metaWrites, metaWrites);
  t.is(events.trims, trims);
  t.is(events.commits, 1);
  t.is(events.inits, 1);
  t.is(timings().snapshot.count, 1);

  // An input can change the heap even when it produces no outbound frame.
  faults.emitFrames = false;
  t.true(worker.write(Uint8Array.of(0), '1'));
  await worker.sleep();
  t.like(store.getMeta().snapshot, { ref, cut: 1 });
  t.not(store.getMeta().snapshot?.token, initial.snapshot?.token);
  t.is(events.metaWrites, metaWrites + 2);
  t.is(events.trims, trims + 1);
  t.is(events.commits, 2);
  t.deepEqual(events.sleeping, [true, true]);
  t.is(store.readJournal().length, 0);
});

test('incremental sleep preserves the checkpoint promoted on wake', async t => {
  const { events, faults, store, startTransport } = setup(t);
  const worker = startTransport();
  await worker.wake();
  await worker.sleep();
  t.true(worker.write(Uint8Array.of(0), '1'));
  faults.afterCommit = () => {
    throw Error('lost checkpoint reply');
  };
  await t.throwsAsync(worker.sleep(), { message: /lost checkpoint reply/ });
  const intent = store.getMeta().pendingSnapshot;
  t.truthy(intent);
  t.is(store.readJournal().length, 1);
  faults.afterCommit = () => {};

  const recovered = startTransport();
  await recovered.wake();
  const meta = store.getMeta();
  t.like(meta.snapshot, { ref, cut: 1, token: intent?.token });
  t.is(meta.pendingSnapshot, undefined);
  t.is(store.readJournal().length, 0);
  const { metaWrites, trims } = events;
  await recovered.sleep();
  t.false(recovered.isAwake());
  t.deepEqual(store.getMeta(), meta);
  t.is(events.metaWrites, metaWrites);
  t.is(events.trims, trims);
  t.is(events.commits, 2);
  t.deepEqual(events.frames, [[1, 1]]);
});

test('closing the transport leaves the journal for in-flight output it dropped', async t => {
  t.timeout(5000);
  const { events, faults, store, startTransport } = setup(t);
  const worker = startTransport(1);
  await worker.wake();
  /** @type {PromiseKit<void>} */
  const delivering = makePromiseKit();
  /** @type {PromiseKit<void>} */
  const finish = makePromiseKit();
  t.teardown(() => finish.resolve());
  faults.beforeDeliver = async count => {
    if (count === 2) {
      delivering.resolve();
      await finish.promise;
    }
  };
  t.true(worker.write(Uint8Array.of(0), '1'));
  t.true(worker.write(Uint8Array.of(0), '2'));
  await delivering.promise;
  // The first delivery queued a checkpoint behind the second delivery.
  worker.end();
  finish.resolve();
  await worker.crash();
  t.deepEqual(events.frames, [[1, 1]]);
  t.is(events.commits, 0);
  t.is(store.readJournal().length, 2);

  await startTransport().wake();
  t.deepEqual(events.frames, [
    [1, 1],
    [1, 1],
    [2, 2],
  ]);
});

test('the first snapshot publishes only after success', async t => {
  const { events, faults, store, startTransport, timings } = setup(t);
  const worker = startTransport();
  t.true(worker.write(Uint8Array.of(0), '1'));
  faults.afterCommit = () => {
    t.is(store.getMeta().pendingSnapshot, undefined);
    t.is(store.getMeta().snapshot, undefined);
    throw Error('lost first checkpoint reply');
  };
  await t.throwsAsync(worker.sleep(), {
    message: /lost first checkpoint reply/,
  });
  t.is(store.readJournal().length, 1);
  t.is(store.getMeta().snapshot, undefined);

  faults.afterCommit = () => {};
  const successor = startTransport();
  await successor.wake();
  await successor.sleep();
  t.deepEqual(events.frames, [
    [1, 1],
    [1, 1],
  ]);
  t.is(events.inits, 2);
  t.is(store.getMeta().snapshot?.ref, ref);
  t.regex(store.getMeta().snapshot?.token ?? '', /^[a-f0-9]{32}$/);
  t.is(store.getMeta().hubDelivery, '1');
  t.is(store.getMeta().startNotify, 'preserve me');
  t.is(store.readJournal().length, 0);
  t.is(timings().snapshot.count, 2);
});

for (const committed of [false, true]) {
  const boundary = committed ? 'after commit' : 'before commit';
  test(`restart ${boundary} selects the matching cut before replay`, async t => {
    const { events, faults, store, startTransport } = setup(t);
    const worker = startTransport();
    t.true(worker.write(Uint8Array.of(0), '1'));
    await worker.sleep();
    const previous = store.getMeta().snapshot;
    t.true(worker.write(Uint8Array.of(0), '2'));
    const interruptCheckpoint = () => {
      t.is(store.getMeta().snapshot, previous);
      t.like(store.getMeta().pendingSnapshot, {
        ref,
        cut: 2,
        outboundBase: 2,
        hubDelivery: '2',
      });
      throw Error('interrupted checkpoint');
    };
    if (committed) faults.afterCommit = interruptCheckpoint;
    else faults.beforeCommit = interruptCheckpoint;
    await t.throwsAsync(worker.sleep(), { message: /interrupted checkpoint/ });
    t.false(worker.isAwake());
    t.is(store.readJournal().length, 1);
    const pending = store.getMeta().pendingSnapshot;

    store.appendJournal({ b64: 'AA==', hubSequence: '3' });
    const successor = startTransport();
    await successor.wake();
    t.is(store.getMeta().pendingSnapshot, undefined);
    t.is(
      store.getMeta().snapshot?.token,
      committed ? pending?.token : previous?.token,
    );
    t.is(store.getMeta().hubDelivery, committed ? '2' : '1');
    t.deepEqual(
      events.frames,
      committed
        ? [
            [1, 1],
            [2, 2],
            [3, 3],
          ]
        : [
            [1, 1],
            [2, 2],
            [2, 2],
            [3, 3],
          ],
    );
    t.is(events.inits, 1);

    const recovered = events.frames.length;
    await successor.crash();
    await startTransport().wake();
    t.deepEqual(
      events.frames.slice(recovered),
      committed
        ? [[3, 3]]
        : [
            [2, 2],
            [3, 3],
          ],
    );
    t.is(events.releases, 0, 'an update to the same ref never releases it');
  });
}

test('uncertain metadata publication waits for exit before reopening', async t => {
  t.timeout(5000);
  const { events, faults, store, startTransport } = setup(t);
  const worker = startTransport();
  t.true(worker.write(Uint8Array.of(0), '1'));
  await worker.sleep();
  t.true(worker.write(Uint8Array.of(0), '2'));
  /** @type {PromiseKit<void>} */
  const terminating = makePromiseKit();
  /** @type {PromiseKit<void>} */
  const exited = makePromiseKit();
  t.teardown(() => exited.resolve());
  faults.beforeExit = async () => {
    terminating.resolve();
    await exited.promise;
  };
  faults.afterSetMeta = meta => {
    if (meta.snapshot?.cut === 2) throw Error('uncertain metadata publication');
  };
  const interrupted = t.throwsAsync(worker.sleep(), {
    message: /uncertain metadata publication/,
  });
  await terminating.promise;
  const woke = worker.wake();
  t.is(events.starts, 2);
  exited.resolve();
  await interrupted;
  await woke;

  t.is(events.starts, 3);
  t.is(store.readJournal().length, 1, 'publication landed before truncation');
  t.is(store.getMeta().pendingSnapshot, undefined);
  t.deepEqual(
    events.frames,
    [
      [1, 1],
      [2, 2],
    ],
    'the published cut prevents replay',
  );
  const meta = store.getMeta();
  const { metaWrites, trims } = events;
  await worker.sleep();
  t.deepEqual(store.getMeta(), meta);
  t.is(events.metaWrites, metaWrites);
  t.is(events.trims, trims);
  t.is(store.readJournal().length, 1, 'clean sleep preserves the journal');
  await worker.retire();
  t.is(events.releases, 1);
});

test('a failed intent write never asks the worker to commit', async t => {
  const { events, faults, store, startTransport } = setup(t);
  const worker = startTransport();
  t.true(worker.write(Uint8Array.of(0), '1'));
  await worker.sleep();
  t.true(worker.write(Uint8Array.of(0), '2'));
  faults.beforeSetMeta = meta => {
    if (meta.pendingSnapshot !== undefined) throw Error('intent write failed');
  };
  await t.throwsAsync(worker.sleep(), { message: /intent write failed/ });
  t.is(events.commits, 1);
  t.is(store.getMeta().snapshot?.cut, 1);
  t.is(store.readJournal().length, 1);
  await worker.wake();
  t.deepEqual(events.frames, [
    [1, 1],
    [2, 2],
    [2, 2],
  ]);
});

test('an unknown checkpoint token fails closed before replay', async t => {
  const { events, store, startTransport } = setup(t);
  const worker = startTransport();
  t.true(worker.write(Uint8Array.of(0), '1'));
  await worker.sleep();
  store.setMeta({
    ...store.getMeta(),
    snapshot: { ref, cut: 1, token: 'f'.repeat(32) },
  });
  store.appendJournal({ b64: 'AA==', hubSequence: '2' });
  await t.throwsAsync(worker.wake(), { message: /unknown checkpoint token/ });
  t.false(worker.isAwake());
  t.deepEqual(events.frames, [[1, 1]]);
  t.is(store.readJournal().length, 1);
});

for (const invalid of [
  'repeated predecessor token',
  'different heap reference',
  'malformed successor token',
  'missing published predecessor',
]) {
  test(`restart rejects a checkpoint intent with a ${invalid}`, async t => {
    const { events, faults, store, startTransport } = setup(t);
    const worker = startTransport();
    t.true(worker.write(Uint8Array.of(0), '1'));
    await worker.sleep();
    t.true(worker.write(Uint8Array.of(0), '2'));
    faults.beforeCommit = () => {
      throw Error('interrupted checkpoint');
    };
    await t.throwsAsync(worker.sleep(), { message: /interrupted checkpoint/ });
    store.appendJournal({ b64: 'AA==', hubSequence: '3' });

    const validMeta = store.getMeta();
    const { snapshot, pendingSnapshot } = validMeta;
    if (snapshot?.token === undefined || pendingSnapshot === undefined) {
      t.fail('fixture needs both checkpoint candidates');
      return;
    }
    const intent = { ...pendingSnapshot };
    if (invalid === 'repeated predecessor token') intent.token = snapshot.token;
    if (invalid === 'different heap reference') intent.ref = 'different heap';
    if (invalid === 'malformed successor token') intent.token = 'invalid';
    store.setMeta({
      ...validMeta,
      snapshot:
        invalid === 'missing published predecessor' ? undefined : snapshot,
      pendingSnapshot: intent,
    });
    const invalidMeta = store.getMeta();
    const journal = store.readJournal();
    t.is(journal.length, 2);
    const { commits, inits, metaWrites, releases, trims } = events;
    faults.beforeDeliver = async () => {
      t.fail('recovery dispatched input');
    };

    const rejected = startTransport();
    await t.throwsAsync(rejected.wake(), {
      message:
        invalid === 'missing published predecessor'
          ? /checkpoint intent has no prior snapshot/
          : /invalid checkpoint intent/,
    });
    t.false(rejected.isAwake());
    t.deepEqual(store.getMeta(), invalidMeta);
    t.deepEqual(store.readJournal(), journal);
    t.is(events.commits, commits);
    t.is(events.inits, inits);
    t.is(events.metaWrites, metaWrites);
    t.is(events.releases, releases);
    t.is(events.trims, trims);

    // The committed heap still matches the published predecessor.
    store.setMeta(validMeta);
    faults.beforeDeliver = async () => {};
    faults.beforeCommit = () => {};
    const recovered = startTransport();
    await recovered.wake();
    t.is(store.getMeta().snapshot, snapshot);
    t.is(store.getMeta().pendingSnapshot, undefined);
    t.deepEqual(store.readJournal(), journal);
    t.deepEqual(events.frames, [
      [1, 1],
      [2, 2],
      [2, 2],
      [3, 3],
    ]);
    await recovered.crash();
  });
}
