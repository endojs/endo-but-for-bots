// @ts-check
import { decodeBase64, encodeBase64 } from '@endo/base64';
import harden from '@endo/harden';
import test from '@endo/ses-ava/test.js';
import { appendFileSync } from 'node:fs';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { makeDurableWorkerTransport } from '../src/core/durable-worker-transport.js';
import { makeNodePowers } from '../src/platform/node/powers.js';
import { makeFsStore } from '../src/store/store-fs.js';

/** @import { ExecutionContext } from 'ava' */
/** @import { WorkerEngine } from '../src/core/worker-engine.js' */
/** @import { SyncFilePowers } from '../src/platform/sync-files.js' */
/** @import { WorkerStore } from '../src/store/store.js' */

const powers = makeNodePowers();
const { syncFiles } = powers;
const workerId = 'd'.repeat(32);
const snapshotRef = 'saved guest heap';

/**
 * @param {number} byte
 * @param {string} hubSequence
 */
const makeEntry = (byte, hubSequence) =>
  harden({ b64: encodeBase64(Uint8Array.of(byte)), hubSequence });

const checkpoint = makeEntry(11, '101');
const retained = makeEntry(22, '102');
const original = makeEntry(33, '103');
const following = makeEntry(44, '104');
const cut = 1;

/** @typedef {ReturnType<typeof makeEntry>} Entry */
/** @typedef {(text: string) => string} SurvivingTail */

/** @param {SurvivingTail} survivingTail */
const makeFailedAppend =
  survivingTail =>
  /** @type {SyncFilePowers['appendTextDurable']} */
  (path, text) => {
    const tail = survivingTail(text);
    if (tail !== '') appendFileSync(path, tail);
    throw Error('interrupted journal append');
  };

/** @param {ExecutionContext} t */
const setup = async t => {
  const statePath = await mkdtemp(join(tmpdir(), 'thixotrope-append-'));
  t.teardown(() => rm(statePath, { recursive: true, force: true }));
  const journalPath = join(statePath, 'workers', workerId, 'journal.jsonl');
  const openStore = (files = syncFiles) =>
    makeFsStore({ ...powers, syncFiles: files }, statePath).provideWorkerStore(
      workerId,
    );
  const initial = openStore();
  initial.appendJournal(checkpoint);
  initial.appendJournal(retained);
  initial.setMeta({
    snapshot: { ref: snapshotRef, cut },
    hubDelivery: checkpoint.hubSequence,
  });
  initial.truncateJournal(cut);

  /** @param {WorkerStore} store */
  const startTransport = (store = openStore()) => {
    /** @type {unknown[]} */
    const deliveries = [];
    /** @type {WorkerEngine} */
    const engine = {
      canSnapshot: true,
      start: async ({ snapshot }) => {
        t.is(snapshot, snapshotRef);
        return {
          deliver: async message => {
            deliveries.push(message.b64);
          },
          snapshot: async () => snapshotRef,
          terminate: async () => {},
        };
      },
    };
    const worker = makeDurableWorkerTransport(powers, {
      workerId,
      store,
      engine,
      onFrame: () => {},
    });
    const stop = async () => {
      worker.end();
      await worker.crash();
    };
    t.teardown(stop);
    /** @param {Entry} entry */
    const write = ({ b64, hubSequence }) =>
      worker.write(decodeBase64(b64), hubSequence);
    return { deliveries, stop, wake: worker.wake, write };
  };

  /**
   * @param {WorkerStore} store
   * @param {Entry[]} entries
   */
  const assertJournal = (store, entries) => {
    t.is(store.journalLength(), cut + entries.length);
    const lines = syncFiles.readText(journalPath).split('\n');
    t.is(lines.pop(), '', 'the final entry has its newline');
    t.deepEqual(
      lines.map(line => JSON.parse(line)),
      [{ base: cut }, ...entries],
    );
    t.deepEqual(store.readJournal(cut), entries);
  };

  return { assertJournal, journalPath, openStore, startTransport };
};

/** @type {ReadonlyArray<{ name: string, tail: SurvivingTail, complete: boolean }>} */
const appendFailures = harden([
  { name: 'no write', tail: () => '', complete: false },
  {
    name: 'partial object',
    tail: text => text.slice(0, -2),
    complete: false,
  },
  {
    name: 'closing brace',
    tail: text => text.slice(0, -1),
    complete: true,
  },
  { name: 'complete line', tail: text => text, complete: true },
]);

for (const { name, tail, complete } of appendFailures) {
  test(`numbered journal append retries under the same lease (${name})`, async t => {
    const { assertJournal, openStore, startTransport } = await setup(t);
    const failAppend = makeFailedAppend(tail);
    let append = syncFiles.appendTextDurable;
    const store = openStore({
      ...syncFiles,
      appendTextDurable: (path, text) => append(path, text),
    });
    const worker = startTransport(store);
    await worker.wake();
    t.deepEqual(worker.deliveries, [retained.b64]);

    append = failAppend;
    t.throws(() => worker.write(original), {
      message: /interrupted journal append/,
    });
    append = syncFiles.appendTextDurable;
    await worker.wake();
    t.deepEqual(
      worker.deliveries,
      [retained.b64],
      'failure queues no delivery',
    );

    t.true(worker.write(original), 'retry is accepted');
    t.true(
      worker.write(original),
      'an accepted retry can be acknowledged again',
    );
    t.true(worker.write(following), 'the next input is accepted');
    await worker.wake();
    t.deepEqual(worker.deliveries, [retained.b64, original.b64, following.b64]);
    assertJournal(store, [retained, original, following]);
  });

  test(`numbered journal append recovers after restart (${name})`, async t => {
    const { assertJournal, journalPath, openStore, startTransport } =
      await setup(t);
    const failAppend = makeFailedAppend(tail);
    // Model the writer disappearing inside append, before its store can
    // repair the uncertain suffix.
    t.throws(() => failAppend(journalPath, `${JSON.stringify(original)}\n`), {
      message: /interrupted journal append/,
    });

    const store = openStore();
    const worker = startTransport(store);
    await worker.wake();
    t.deepEqual(
      worker.deliveries,
      complete ? [retained.b64, original.b64] : [retained.b64],
    );
    t.true(worker.write(original), 'retry is accepted');
    t.true(worker.write(following), 'the next input is accepted');
    await worker.wake();
    t.deepEqual(worker.deliveries, [retained.b64, original.b64, following.b64]);
    assertJournal(store, [retained, original, following]);

    await worker.stop();
    const reopened = openStore();
    const successor = startTransport(reopened);
    await successor.wake();
    t.deepEqual(successor.deliveries, [
      retained.b64,
      original.b64,
      following.b64,
    ]);
    assertJournal(reopened, [retained, original, following]);
  });
}
