// @ts-check

// A content-store sweep and a write of identical content must not race.
// Two readable-blob formulas that hold the same bytes share one
// content-addressed blob.  When the older formula is collected, the sweep
// computes the surviving hashes and then removes the rest.  A write of the
// same bytes that lands between those two steps finds the blob already in
// the store, so the sweep must not remove it from under the new formula.
// See `designs/daemon-content-store-gc.md`.

import test from '@endo/ses-ava/prepare-endo.js';
import * as url from 'node:url';
import * as path from 'node:path';
import * as fs from 'node:fs';
import {
  setImmediate as nextTurn,
  setTimeout as delay,
} from 'node:timers/promises';
import * as crypto from 'node:crypto';
import * as popen from 'node:child_process';
import { tmpdir } from 'node:os';
import { E } from '@endo/eventual-send';
import { Far } from '@endo/pass-style';
import { makePromiseKit } from '@endo/promise-kit';
import { encodeHex } from '@endo/hex';
import { decodeBase64 } from '@endo/base64';
import { bytesReaderFromIterator } from '@endo/exo-stream/bytes-reader-from-iterator.js';
import { makeDaemon } from '../src/manager.js';
import {
  gunzip,
  makeCryptoPowers,
  makeDaemonicPowers,
  makeFilePowers,
} from '../src/manager-node-powers.js';

const storeKeyOf = hashBase64 => encodeHex(decodeBase64(hashBase64));

const makePause = () => ({
  armed: false,
  reached: makePromiseKit(),
  release: makePromiseKit(),
});

/**
 * Wait at an armed pause, once.
 *
 * @param {ReturnType<typeof makePause>} pause
 */
const waitAt = async pause => {
  if (!pause.armed) return;
  pause.armed = false;
  pause.reached.resolve(undefined);
  await pause.release.promise;
};

/**
 * Start an in-process daemon with three pauses the test can arm:
 * `removal` holds the content store's removal of `removal.hash`, after the
 * sweep has computed its surviving hashes and before the blob is
 * unlinked; `formulaDeletion` holds the collected formula's deletion,
 * before the sweep starts; `blobFormulaWrite` holds the write of the next
 * readable-blob formula, after its content is stored.
 *
 * @param {import('ava').ExecutionContext} t
 */
const startDaemonWithPauses = async t => {
  const temporary = await fs.promises.mkdtemp(
    path.join(tmpdir(), 'endo-sweep-race-'),
  );
  t.teardown(() => fs.promises.rm(temporary, { recursive: true, force: true }));
  /** @type {import('@endo/promise-kit').PromiseKit<never>} */
  const cancelled = makePromiseKit();
  void cancelled.promise.catch(() => {});
  t.teardown(() => cancelled.reject(Error('Test finished')));
  const statePath = path.join(temporary, 'state');
  const powers = await makeDaemonicPowers({
    config: {
      statePath,
      ephemeralStatePath: path.join(temporary, 'ephemeral'),
      cachePath: path.join(temporary, 'cache'),
      sockPath: path.join(temporary, 'socket'),
    },
    cancelled: cancelled.promise,
    fs,
    popen,
    url,
    filePowers: makeFilePowers({ fs, path }),
    cryptoPowers: makeCryptoPowers(crypto),
    registryPowers: {
      fetch: async () => {
        throw Error('Unexpected network');
      },
      gunzip,
      createHash: crypto.createHash,
    },
  });
  await powers.persistence.initializePersistence();
  const content = powers.persistence.makeContentStore();

  const removal = { ...makePause(), hash: '' };
  const formulaDeletion = makePause();
  const blobFormulaWrite = makePause();

  const unused = async () => {
    throw Error('Unexpected worker call');
  };
  const daemon = await makeDaemon(
    {
      ...powers,
      control: {
        makeWorker: async (_id, _facet, workerCancelled, forceCancelled) => {
          void forceCancelled.catch(() => {});
          return {
            workerDaemonFacet: Far('UnusedWorker', {
              terminate: async () => {},
              evaluate: unused,
              makeArchive: unused,
              makeUnconfined: unused,
            }),
            workerTerminated: workerCancelled.catch(() => {}),
          };
        },
      },
      persistence: harden({
        ...powers.persistence,
        writeFormula: async (formulaNumber, nodeNumber, formula) => {
          await null;
          if (formula.type === 'readable-blob') await waitAt(blobFormulaWrite);
          return powers.persistence.writeFormula(
            formulaNumber,
            nodeNumber,
            formula,
          );
        },
        deleteFormula: async formulaNumber => {
          await waitAt(formulaDeletion);
          return powers.persistence.deleteFormula(formulaNumber);
        },
        makeContentStore: () =>
          harden({
            ...content,
            remove: async hash => {
              await null;
              if (hash === removal.hash) await waitAt(removal);
              return content.remove(hash);
            },
          }),
      }),
    },
    'content-store-sweep-race-test',
    cancelled.reject,
    cancelled.promise,
    {},
    { gcEnabled: true },
  );
  t.teardown(() => {
    for (const pause of [removal, formulaDeletion, blobFormulaWrite]) {
      pause.release.resolve(undefined);
    }
    daemon.cancelGracePeriod(Error('Test finished'));
  });
  const host = await E(daemon.endoBootstrap).host();
  return {
    host,
    content,
    pauses: { removal, formulaDeletion, blobFormulaWrite },
  };
};

const writeDuringRemoval = test.macro(async (t, queueOther) => {
  t.timeout(30_000);
  const { host, content, pauses } = await startDaemonWithPauses(t);
  const pause = pauses.removal;
  const bytes = new TextEncoder().encode('1');

  const original = await E(host).storeBlob(
    bytesReaderFromIterator([bytes]),
    'original',
  );
  const hash = storeKeyOf(await E(original).sha256());
  pause.hash = hash;
  pause.armed = true;

  // Collect the only formula for the blob.  Its sweep walks the
  // surviving formulas (none name the hash) and pauses in `remove`.
  const removed = E(host).remove('original');
  void removed.catch(() => {});
  await pause.reached.promise;

  // When only the graph queue protects the sweep, the first store waits
  // behind it but has already raised the lock depth. Give it a turn before
  // the identical store sees that depth and skips the queue.
  let other;
  if (queueOther) {
    other = E(host).storeBlob(
      bytesReaderFromIterator([new TextEncoder().encode('unrelated')]),
      'other',
    );
    void other.catch(() => {});
    await nextTurn();
  }

  const rewritten = E(host).storeBlob(
    bytesReaderFromIterator([bytes]),
    'rewritten',
  );
  // A racing write can finish before removal. An excluded write needs
  // us to release the sweep first, so bound the wait for completion.
  try {
    await Promise.race([rewritten, delay(1000)]);
  } finally {
    pause.release.resolve(undefined);
  }
  await Promise.all([removed, other]);
  const blob = await rewritten;

  t.is(storeKeyOf(await E(blob).sha256()), hash, 'same content hash');
  t.is(await E(blob).text(), '1', 'surviving formula reads its content');

  await E(host).remove('rewritten');
  t.false(await content.has(hash), 'collection resumes after the last owner');
});

test.serial(
  'sweep keeps a blob that a same-content write references after the surviving-hash walk',
  writeDuringRemoval,
  false,
);

test.serial(
  'retains identical content written during a sweep while another graph operation waits',
  writeDuringRemoval,
  true,
);

test.serial(
  'sweep keeps a blob whose same-content write is stored but not yet formulated',
  async t => {
    t.timeout(30_000);
    const { host, content, pauses } = await startDaemonWithPauses(t);
    const bytes = new TextEncoder().encode('1');

    const original = await E(host).storeBlob(
      bytesReaderFromIterator([bytes]),
      'original',
    );
    const hash = storeKeyOf(await E(original).sha256());

    // Collect the only formula for the blob, and hold its cleanup before
    // the sweep starts.
    pauses.formulaDeletion.armed = true;
    const removed = E(host).remove('original');
    void removed.catch(() => {});
    await pauses.formulaDeletion.reached.promise;

    // Write identical content and hold it after the content is stored and
    // before its formula is written, so the formula that names the hash
    // is not yet a survivor.
    pauses.blobFormulaWrite.armed = true;
    const rewritten = E(host).storeBlob(
      bytesReaderFromIterator([bytes]),
      'rewritten',
    );
    void rewritten.catch(() => {});
    await pauses.blobFormulaWrite.reached.promise;

    // Let the sweep run to completion while the write is held.
    pauses.formulaDeletion.release.resolve(undefined);
    await removed;
    const stillStored = await content.has(hash);
    pauses.blobFormulaWrite.release.resolve(undefined);
    t.true(stillStored, 'blob of a stored but unformulated write is kept');
    const blob = await rewritten;
    t.is(storeKeyOf(await E(blob).sha256()), hash, 'same content hash');
    t.is(await E(blob).text(), '1', 'surviving formula reads its content');
  },
);

test.serial(
  'a blob reader can store another blob before finishing',
  async t => {
    t.timeout(15_000);
    const { host } = await startDaemonWithPauses(t);
    const encoder = new TextEncoder();
    // The source needs the other write to complete to reach end of input.
    // Holding the sweep token while reading would deadlock both writes.
    async function* source() {
      yield encoder.encode('before');
      await E(host).storeBlob(
        bytesReaderFromIterator([encoder.encode('other')]),
        'other',
      );
      yield encoder.encode('after');
    }
    const blob = await E(host).storeBlob(
      bytesReaderFromIterator(source()),
      'outer',
    );
    t.is(await E(blob).text(), 'beforeafter');
  },
);
