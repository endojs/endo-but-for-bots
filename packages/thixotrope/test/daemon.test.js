// @ts-check

/**
 * The unified thixotrope daemon (protocol unification phase 5): worker
 * lifecycle, built-in worker-controller and worker-facade resources,
 * host resources as endowments, durable publications, and vat-level
 * mark-and-sweep — all over one OCapN client.
 */
import test from '@endo/ses-ava/test.js';

import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { E } from '@endo/eventual-send';
import harden from '@endo/harden';
import { Far } from '@endo/far';
import { makeTcpNetLayer } from '@endo/ocapn/netlayer/tcp-testing';
import { syrupCodec } from '@endo/ocapn/syrup';

import { makeThixotropeDaemon } from '../src/core/daemon.js';
import {
  makePeerJournalReplayEngine,
  makePeerSnapshottingReplayEngine,
} from '../src/core/peer-replay-engine.js';
import { MAX_TIMER_DELAY_MS } from '../src/platform/timers.js';
import { makeFsStore } from '../src/store/store-fs.js';
import { makeMemoryStore } from '../src/store/store-memory.js';
import { makeTestOcapn } from './_util.js';
import { sleepWorkers } from './_sleep-workers.js';

import { makeNodePowers } from '../src/platform/node/powers.js';

const nodePowers = makeNodePowers();

const COUNTER_SOURCE = `
(() => {
  let count = 0;
  return Far('Counter', {
    incr: () => {
      count += 1;
      return count;
    },
    getCount: () => count,
  });
})()
`;

/**
 * A minimal host resource for these tests: a non-durable timer whose
 * `delay` is an ordinary host answer (it aborts on restart, which is what
 * the tests about answers rely on).
 * @param {import('../src/platform/timers.js').TimerPowers} timers
 */
const makeTimerResource = timers =>
  Far('TestTimer', {
    now: () => timers.now(),
    /** @param {number} ms */
    delay: async ms => {
      const delayMs = Number(ms);
      if (!(
        Number.isFinite(delayMs) &&
        delayMs >= 0 &&
        delayMs <= MAX_TIMER_DELAY_MS
      ))
        throw Error(
          `delay must be between 0 and ${MAX_TIMER_DELAY_MS} milliseconds`,
        );
      return new Promise(resolve =>
        timers.setTimer(() => resolve(timers.now()), delayMs),
      );
    },
  });

/** @import { ExecutionContext } from 'ava' */
/**
 * @param {ExecutionContext} t @param {{ onDeleteWorker?: (id: string) => void }} [options]
 */
const makeDaemon = async (t, { onDeleteWorker = () => {} } = {}) => {
  const statePath = await mkdtemp(join(tmpdir(), 'thixotrope-daemon-test-'));
  t.teardown(() => rm(statePath, { recursive: true, force: true }));
  const store = makeFsStore(nodePowers, statePath);
  const daemon = await makeThixotropeDaemon(nodePowers, {
    store: harden({
      ...store,
      deleteWorker: id => {
        store.deleteWorker(id);
        onDeleteWorker(id);
      },
    }),
    engine: makePeerJournalReplayEngine(nodePowers),
    codec: syrupCodec,
    resources: {
      timer: () => makeTimerResource(nodePowers.timers),
    },
    makeNetlayer: ({ handlers, logger }) =>
      makeTcpNetLayer({ handlers, logger }),
  });
  t.teardown(() => daemon.shutdown());
  return daemon;
};

for (const ephemeral of [false, true]) {
  const retirement = ephemeral ? 'ephemeral startup' : 'explicit retirement';
  test.serial(
    `${retirement} releases the image only after deleting worker state`,
    async t => {
      const store = makeMemoryStore();
      let refuseDeletion = true;
      let deleted = false;
      /** @type {unknown[]} */
      const released = [];
      const start = async () => {
        const daemon = await makeThixotropeDaemon(nodePowers, {
          store: {
            ...store,
            deleteWorker: id => {
              if (refuseDeletion) throw Error('worker deletion failed');
              store.deleteWorker(id);
              deleted = true;
            },
          },
          engine: {
            ...makePeerSnapshottingReplayEngine(nodePowers),
            releaseSnapshot: async ref => {
              t.true(deleted);
              released.push(ref);
            },
          },
          codec: syrupCodec,
          makeNetlayer: ({ handlers, logger }) =>
            makeTcpNetLayer({ handlers, logger }),
        });
        t.teardown(() => daemon.shutdown());
        return daemon;
      };
      const daemon = await start();
      const worker = await daemon.createWorker({ ephemeral });
      await worker.wake();
      await worker.sleep();
      const { workerId } = worker;
      const { snapshot } = store.provideWorkerStore(workerId).getMeta();
      t.truthy(snapshot);
      if (ephemeral) await daemon.crash();

      const retire = async () => {
        if (ephemeral) await start();
        else await worker.retire();
      };
      await t.throwsAsync(retire, { message: /worker deletion failed/ });
      t.deepEqual(released, []);
      t.true(store.listWorkerIds().includes(workerId));
      t.is(store.provideWorkerStore(workerId).getMeta().snapshot, snapshot);
      if (!ephemeral) t.true(daemon.listWorkerIds().includes(workerId));

      refuseDeletion = false;
      await retire();
      t.false(store.listWorkerIds().includes(workerId));
      t.deepEqual(released, [snapshot?.ref]);
    },
  );
}

test.serial(
  'workers create workers; vat GC sweeps the unreachable',
  async t => {
    const daemon = await makeDaemon(t);

    const parent = await daemon.createWorker({ debugLabel: 'parent' });
    const controller = daemon.makeResource('worker-controller');
    const parentRoot = await parent.evaluate(
      `
    (() => {
      let childRoot;
      return Far('Parent', {
        setup: async () => {
          const child = await E(controller).createWorker('child');
          childRoot = await E(child).evaluate(${JSON.stringify(
            COUNTER_SOURCE,
          )});
          return childRoot;
        },
        pull: () => E(childRoot).incr(),
      });
    })()
    `,
      { controller },
    );
    const childCounter = await E(parentRoot).setup();
    t.is(await E(parentRoot).pull(), 1, 'the parent drives its child');
    t.is(await E(childCounter).incr(), 2, 'the child capability relayed out');

    const childId = daemon
      .listWorkerIds()
      .find(workerId => workerId !== parent.workerId);
    t.truthy(childId, 'the controller created a second worker');

    // Publish only the child's counter, then sleep everyone: the parent
    // becomes unreachable garbage; the child is rooted by the
    // publication. Sleep until all stay asleep: an OCapN GC notice the
    // engine sends after one vat sleeps (Node.js 26 often collects the
    // settled answers then) wakes it again, and an awake parent is rooted.
    daemon.publish(childCounter, 'child-cap');
    await sleepWorkers(daemon);
    t.deepEqual(await daemon.collectVats(), [parent.workerId]);
    t.deepEqual(daemon.listWorkerIds(), [childId]);

    t.is(
      await E(await daemon.lookup('child-cap')).incr(),
      3,
      'the surviving vat still serves its publication',
    );

    // Retirement is a capability-shaped end: the worker, its state, and
    // its publications go together.
    await daemon.getWorker(/** @type {string} */ (childId)).retire();
    t.deepEqual(daemon.listWorkerIds(), []);
    await t.throwsAsync(() => daemon.lookup('child-cap'), {
      message: /not found/,
    });
    await t.throwsAsync(() => E(childCounter).incr(), {
      message: /retired/,
    });
  },
);

test.serial('daemon.eval implies a worker', async t => {
  const daemon = await makeDaemon(t);
  const before = daemon.listWorkerIds().length;

  // Evaluation implies a fresh worker; the result is the only handle.
  const counter = await daemon.eval(COUNTER_SOURCE);
  t.is(await E(counter).incr(), 1);
  t.is(daemon.listWorkerIds().length, before + 1, 'a worker came to be');

  // Endowment records are hardened implicitly, and each eval gets its
  // own worker: the second worker reaches the first only through the
  // endowed reference.
  const puller = await daemon.eval(
    `Far('Puller', { pull: () => E(c).incr() })`,
    { c: counter },
  );
  t.is(await E(puller).pull(), 2, 'cross-eval reference works');
  t.is(daemon.listWorkerIds().length, before + 2, 'two workers came to be');
});

test.serial('a host resource reaches a guest as an endowment', async t => {
  const daemon = await makeDaemon(t);
  const worker = await daemon.createWorker({ debugLabel: 'clock' });
  const timer = daemon.makeResource('timer');
  const clock = await worker.evaluate(
    `Far('Clock', { read: () => E(timer).now() })`,
    { timer },
  );
  t.is(typeof (await E(clock).read()), 'number');

  // The worker sleeps and wakes; the resource endowment still works.
  // `sleepWorkers` rather than a bare `sleep`: trailing protocol traffic can
  // re-wake a worker just after it sleeps, so one sleep is not always enough —
  // which is why the helper retries. Under a loaded suite that race is
  // reachable often enough to matter.
  await sleepWorkers(daemon);
  t.false(worker.isAwake());
  t.is(typeof (await E(clock).read()), 'number');
  t.true(worker.isAwake());
});

test.serial(
  'an idle worker sleeps itself and wakes on the next call',
  async t => {
    t.timeout(10_000);
    const statePath = await mkdtemp(join(tmpdir(), 'thixotrope-daemon-test-'));
    t.teardown(() => rm(statePath, { recursive: true, force: true }));
    const daemon = await makeThixotropeDaemon(nodePowers, {
      store: makeFsStore(nodePowers, statePath),
      engine: makePeerJournalReplayEngine(nodePowers),
      codec: syrupCodec,
      idleSleepMs: 100,
      makeNetlayer: ({ handlers, logger }) =>
        makeTcpNetLayer({ handlers, logger }),
    });
    t.teardown(() => daemon.shutdown());

    const worker = await daemon.createWorker({ debugLabel: 'napper' });
    const counter = await worker.evaluate(COUNTER_SOURCE);
    t.is(await E(counter).incr(), 1);
    t.true(worker.isAwake());

    // Workers run to quiescence after every delivery and have no timer
    // queue, so "no inbound frames for a while" is exact dormancy: the
    // idle policy sleeps the worker without being asked.
    const deadline = Date.now() + 5000;
    while (worker.isAwake() && Date.now() < deadline) {
      // eslint-disable-next-line no-await-in-loop
      await new Promise(resolve => setTimeout(resolve, 25));
    }
    t.false(worker.isAwake(), 'the worker sleeping itself');
    t.is(await E(counter).incr(), 2, 'the next delivery wakes it');
  },
);

test.serial('a third-party gift routes through the hub bootstrap', async t => {
  t.timeout(15_000);
  const statePath = await mkdtemp(join(tmpdir(), 'thixotrope-daemon-gift-'));
  t.teardown(() => rm(statePath, { recursive: true, force: true }));
  const daemon = await makeThixotropeDaemon(nodePowers, {
    store: makeFsStore(nodePowers, statePath),
    engine: makePeerJournalReplayEngine(nodePowers),
    codec: syrupCodec,
    // The tcp-testing netlayer distinguishes peers by designator; each
    // node in a three-party exchange needs its own.
    makeNetlayer: ({ handlers, logger }) =>
      makeTcpNetLayer({ handlers, logger, specifiedDesignator: 'daemon' }),
  });
  t.teardown(() => daemon.shutdown());
  const worker = await daemon.createWorker({ debugLabel: 'giftee' });
  const counter = await worker.evaluate(COUNTER_SOURCE);
  const secret = daemon.publish(counter);

  // The receiver: an ordinary TCP peer that exports a taker; when
  // handed a reference, it calls through it.
  /** @type {Map<string, any>} */
  const receiverLocator = new Map();
  /** @type {any} */
  let receiverNetlayer;
  const receiver = await makeTestOcapn({
    codec: syrupCodec,
    debugLabel: 'gift-receiver',
    locator: receiverLocator,
    network: async (/** @type {any} */ handlers, /** @type {any} */ logger) => {
      receiverNetlayer = await makeTcpNetLayer({
        handlers,
        logger,
        specifiedDesignator: 'receiver',
      });
      return receiverNetlayer;
    },
  });
  t.teardown(() => receiver.shutdown());
  receiverLocator.set(
    'taker',
    Far('Taker', {
      /** @param {any} thing */
      take: thing => E(thing).incr(),
    }),
  );

  // The gifter: another TCP peer, holding the daemon-fronted counter.
  const gifter = await makeTestOcapn({
    codec: syrupCodec,
    debugLabel: 'gifter',
    network: (/** @type {any} */ handlers, /** @type {any} */ logger) =>
      makeTcpNetLayer({ handlers, logger, specifiedDesignator: 'gifter' }),
  });
  t.teardown(() => gifter.shutdown());
  const counterAtGifter = await gifter.enlivenSturdyRef(
    gifter.makeSturdyRef(daemon.location, secret),
  );
  t.is(await E(counterAtGifter).incr(), 1);

  // Passing the daemon-fronted counter to the receiver is a
  // third-party handoff with the daemon as exporter: the gifter
  // deposits the gift on the hub bootstrap, the receiver withdraws it
  // there (signature chain verified against the sessions' handshake
  // identities), and the withdrawn reference routes receiver -> hub ->
  // worker.
  const taker = await gifter.enlivenSturdyRef(
    gifter.makeSturdyRef(receiverNetlayer.location, 'taker'),
  );
  t.is(
    await E(taker).take(counterAtGifter),
    2,
    'the withdrawn gift reaches the worker through the hub',
  );
  t.is(await E(counterAtGifter).incr(), 3, 'same counter, same state');
});

test.serial(
  'the hub redeems an inbound gift on behalf of a worker',
  async t => {
    t.timeout(15_000);
    const statePath = await mkdtemp(
      join(tmpdir(), 'thixotrope-daemon-redeem-'),
    );
    t.teardown(() => rm(statePath, { recursive: true, force: true }));
    const daemon = await makeThixotropeDaemon(nodePowers, {
      store: makeFsStore(nodePowers, statePath),
      engine: makePeerJournalReplayEngine(nodePowers),
      codec: syrupCodec,
      makeNetlayer: ({ handlers, logger }) =>
        makeTcpNetLayer({ handlers, logger, specifiedDesignator: 'daemon' }),
    });
    t.teardown(() => daemon.shutdown());
    const worker = await daemon.createWorker({ debugLabel: 'holder' });
    const holder = await worker.evaluate(
      `Far('Holder', { hold: gadget => E(gadget).poke() })`,
    );
    const secret = daemon.publish(holder);

    // The exporter: a third node holding the gadget.
    /** @type {Map<string, any>} */
    const exporterLocator = new Map();
    /** @type {any} */
    let exporterNetlayer;
    const exporter = await makeTestOcapn({
      codec: syrupCodec,
      debugLabel: 'exporter',
      locator: exporterLocator,
      network: async (
        /** @type {any} */ handlers,
        /** @type {any} */ logger,
      ) => {
        exporterNetlayer = await makeTcpNetLayer({
          handlers,
          logger,
          specifiedDesignator: 'exporter',
        });
        return exporterNetlayer;
      },
    });
    t.teardown(() => exporter.shutdown());
    exporterLocator.set(
      'gadget',
      Far('Gadget', {
        poke: () => 'poked',
      }),
    );

    // The gifter: a peer with sessions to both the exporter and the
    // daemon. Passing the exporter's gadget into the worker's holder is
    // a third-party handoff with the DAEMON as receiver: the hub cannot
    // hand the give to the worker (workers cannot dial), so it redeems
    // the gift itself — dialing the exporter, withdrawing, and giving
    // the worker an ordinary promise for the gadget.
    const gifter = await makeTestOcapn({
      codec: syrupCodec,
      debugLabel: 'redeeming-gifter',
      network: (/** @type {any} */ handlers, /** @type {any} */ logger) =>
        makeTcpNetLayer({ handlers, logger, specifiedDesignator: 'gifter2' }),
    });
    t.teardown(() => gifter.shutdown());

    const gadgetAtGifter = await gifter.enlivenSturdyRef(
      gifter.makeSturdyRef(exporterNetlayer.location, 'gadget'),
    );
    t.is(await E(gadgetAtGifter).poke(), 'poked');

    const holderAtGifter = await gifter.enlivenSturdyRef(
      gifter.makeSturdyRef(daemon.location, secret),
    );
    t.is(
      await E(holderAtGifter).hold(gadgetAtGifter),
      'poked',
      'the worker called through the hub-redeemed gift',
    );
  },
);

test.serial(
  'collection rechecks roots acquired while retiring an earlier candidate',
  async t => {
    t.timeout(10_000);
    let deleting;
    const daemon = await makeDaemon(t, {
      onDeleteWorker: id => deleting?.(id),
    });
    const first = await daemon.createWorker();
    const second = await daemon.createWorker();
    const roots = new Map([
      [first.workerId, await first.evaluate(COUNTER_SOURCE)],
      [second.workerId, await second.evaluate(COUNTER_SOURCE)],
    ]);
    await sleepWorkers(daemon);
    const [victim, rescued] = daemon.inspectReachability().collectible;
    t.is(daemon.inspectReachability().collectible.length, 2);
    deleting = id => {
      if (id === victim)
        daemon.publish(roots.get(rescued), 'rescued-during-collection');
    };
    t.deepEqual(await daemon.collectVats(), [victim]);
    t.true(daemon.listWorkerIds().includes(rescued));
    t.is(await E(await daemon.lookup('rescued-during-collection')).incr(), 1);
  },
);

test.serial(
  'a peer without a resume token has a transient session, which the next start forgets',
  async t => {
    t.timeout(15_000);
    const statePath = await mkdtemp(
      join(tmpdir(), 'thixotrope-daemon-transient-peer-'),
    );
    t.teardown(() => rm(statePath, { recursive: true, force: true }));
    const start = () =>
      makeThixotropeDaemon(nodePowers, {
        store: makeFsStore(nodePowers, statePath),
        engine: makePeerJournalReplayEngine(nodePowers),
        codec: syrupCodec,
        makeNetlayer: ({ handlers, logger }) =>
          makeTcpNetLayer({ handlers, logger }),
      });
    const transientKeys = () =>
      Object.keys(
        makeFsStore(nodePowers, statePath).getHubState()?.sessions ?? {},
      ).filter(key => key.startsWith('transient:'));
    const first = await start();
    t.teardown(() => first.shutdown());
    const worker = await first.createWorker();
    const secret = first.publish(await worker.evaluate(COUNTER_SOURCE));
    const peer = await makeTestOcapn({
      codec: syrupCodec,
      debugLabel: 'token-less-peer',
      network: (/** @type {any} */ handlers, /** @type {any} */ logger) =>
        makeTcpNetLayer({ handlers, logger }),
    });
    t.teardown(() => peer.shutdown());
    const counter = await peer.enlivenSturdyRef(
      peer.makeSturdyRef(first.location, secret),
    );
    t.is(await E(counter).incr(), 1);
    const held = transientKeys();
    t.is(held.length, 1, 'the connection is a transient session');
    // A crash leaves the session's rows, as a shutdown does: the close
    // handler forgets nothing once the daemon is stopping.
    await first.crash();
    t.deepEqual(transientKeys(), held);
    const second = await start();
    t.teardown(() => second.shutdown());
    t.deepEqual(transientKeys(), [], 'the next start forgot it');
  },
);
