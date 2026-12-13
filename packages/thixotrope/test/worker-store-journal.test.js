// @ts-check

/**
 * The worker store's journal count.
 *
 * `journalLength()` is asked for every frame written to a worker, for every
 * worker at start, and for every worker on every `status`. It must not read
 * and split the whole journal each time: a busy worker's journal is long
 * exactly when it is asked most often.
 */
import test from '@endo/ses-ava/test.js';
import { randomUUID } from 'node:crypto';
import * as fs from 'node:fs';
import { appendFile, mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import process from 'node:process';

import { makeNodePowers } from '../src/platform/node/powers.js';
import { makeSyncFilePowers } from '../src/platform/node/sync-files.js';
import { makeFsStore } from '../src/store/store-fs.js';

/** @import { ExecutionContext } from 'ava' */
/** @import { SyncFilePowers } from '../src/platform/sync-files.js' */

const nodePowers = makeNodePowers();
const workerId = 'a'.repeat(32);

/** @param {SyncFilePowers} [syncFiles] */
const makeCountingSyncFiles = (syncFiles = nodePowers.syncFiles) => {
  const counts = { readText: 0, writeTextAtomic: 0, syncFileAndDirectory: 0 };
  /** @type {SyncFilePowers} */
  const counting = {
    ...syncFiles,
    readText: path => {
      counts.readText += 1;
      return syncFiles.readText(path);
    },
    writeTextAtomic: (path, text, options) => {
      counts.writeTextAtomic += 1;
      syncFiles.writeTextAtomic(path, text, options);
    },
    syncFileAndDirectory: path => {
      counts.syncFileAndDirectory += 1;
      syncFiles.syncFileAndDirectory(path);
    },
  };
  return { counting, counts };
};

/**
 * Observe or fail fsync calls made by the production Node powers.
 * @param {(path: string, flags: string | number | undefined) => void} onSync
 */
const makeSyncFilesWithSyncHook = onSync => {
  /** @type {Map<number, { path: string, flags: string | number | undefined }>} */
  const pathsByFd = new Map();
  /** @type {typeof fs} */
  const observedFs = {
    ...fs,
    openSync: (path, flags, mode) => {
      const fd = fs.openSync(path, flags, mode);
      if (typeof path === 'string') pathsByFd.set(fd, { path, flags });
      return fd;
    },
    fsyncSync: fd => {
      const opened = pathsByFd.get(fd);
      if (opened !== undefined) onSync(opened.path, opened.flags);
      fs.fsyncSync(fd);
    },
    closeSync: fd => {
      pathsByFd.delete(fd);
      fs.closeSync(fd);
    },
  };
  return makeSyncFilePowers({
    fs: observedFs,
    dirname,
    randomUUID,
    getUserId: () => process.getuid?.(),
  });
};

/** @param {ExecutionContext} t */
const makeStatePath = async t => {
  const path = await mkdtemp(join(tmpdir(), 'thixotrope-journal-'));
  t.teardown(() => rm(path, { recursive: true, force: true }));
  return path;
};

test('journalLength counts in memory rather than rereading the journal', async t => {
  const path = await makeStatePath(t);
  const { counting, counts } = makeCountingSyncFiles();
  const store = makeFsStore(
    { syncFiles: counting, paths: nodePowers.paths },
    path,
  );
  const worker = store.provideWorkerStore(workerId);
  t.is(worker.journalLength(), 0);
  const reads = counts.readText;

  for (let i = 0; i < 50; i += 1) {
    worker.appendJournal({ i });
    t.is(worker.journalLength(), i + 1);
  }
  t.is(counts.readText, reads, 'appends and lengths read nothing');
  t.is(counts.syncFileAndDirectory, 0, 'fresh journals need no recovery sync');

  t.deepEqual(worker.readJournal(48), [{ i: 48 }, { i: 49 }]);
  worker.truncateJournal(40);
  t.is(worker.journalLength(), 50, 'indices stay absolute across truncation');
  worker.appendJournal({ i: 50 });
  t.is(worker.journalLength(), 51);
  t.deepEqual(worker.readJournal(49), [{ i: 49 }, { i: 50 }]);

  // One store per worker, so every holder sees the same count.
  t.is(store.provideWorkerStore(workerId), worker);
  // A successor process reads the file once and agrees.
  const successor = makeFsStore(nodePowers, path).provideWorkerStore(workerId);
  t.is(successor.journalLength(), 51);
});

test('reopening an intact journal syncs the file and directory once', async t => {
  const path = await makeStatePath(t);
  const workerPath = join(path, 'workers', workerId);
  const journalPath = join(workerPath, 'journal.jsonl');
  const first = makeFsStore(nodePowers, path).provideWorkerStore(workerId);
  first.appendJournal({ i: 0 });
  first.appendJournal({ i: 1 });
  first.truncateJournal(1);

  /** @type {string[]} */
  const syncedPaths = [];
  const syncFiles = makeSyncFilesWithSyncHook(target => {
    syncedPaths.push(target);
  });
  const { counting, counts } = makeCountingSyncFiles(syncFiles);
  const worker = makeFsStore(
    { syncFiles: counting, paths: nodePowers.paths },
    path,
  ).provideWorkerStore(workerId);

  t.throws(() => worker.inspectJournal?.(), {
    message: /not been initialized/,
  });
  t.deepEqual(syncedPaths, []);
  t.is(counts.readText, 0);
  t.is(worker.journalLength(), 2);
  t.deepEqual(syncedPaths, [journalPath, workerPath]);
  const acknowledged = worker.inspectJournal?.();
  t.deepEqual(acknowledged, { length: 2, pending: false });
  t.true(Object.isFrozen(acknowledged));
  const recoveryReads = counts.readText;
  t.is(worker.journalLength(), 2);
  t.is(counts.readText, recoveryReads, 'the recovered length stays cached');

  t.deepEqual(worker.readJournal(), [{ i: 1 }]);
  t.deepEqual(worker.readJournal(), [{ i: 1 }]);
  const reads = counts.readText;
  worker.appendJournal({ i: 2 });
  t.is(worker.journalLength(), 3);
  worker.appendJournal({ i: 3 });
  t.is(worker.journalLength(), 4);
  t.is(counts.readText, reads, 'appends and lengths use the cached count');
  t.deepEqual(worker.readJournal(), [{ i: 1 }, { i: 2 }, { i: 3 }]);
  t.deepEqual(syncedPaths, [journalPath, workerPath, journalPath, journalPath]);
  t.is(counts.writeTextAtomic, 0);
  t.is(counts.syncFileAndDirectory, 1);
});

for (const kind of ['file', 'directory']) {
  test(`a failed journal ${kind} sync blocks a reopened journal until retry`, async t => {
    const path = await makeStatePath(t);
    const workerPath = join(path, 'workers', workerId);
    const journalPath = join(workerPath, 'journal.jsonl');
    const first = makeFsStore(nodePowers, path).provideWorkerStore(workerId);
    first.appendJournal({ i: 0 });
    first.appendJournal({ i: 1 });
    const original = await readFile(journalPath, 'utf8');

    /** @type {string[]} */
    const syncAttempts = [];
    const failure = Object.assign(Error('injected recovery sync failure'), {
      code: 'EIO',
    });
    const failedPath = kind === 'file' ? journalPath : workerPath;
    let failing = true;
    const syncFiles = makeSyncFilesWithSyncHook(target => {
      syncAttempts.push(target);
      if (failing && target === failedPath) throw failure;
    });
    const worker = makeFsStore(
      { syncFiles, paths: nodePowers.paths },
      path,
    ).provideWorkerStore(workerId);

    t.throws(() => worker.journalLength(), { is: failure });
    t.deepEqual(
      syncAttempts,
      kind === 'file' ? [journalPath] : [journalPath, workerPath],
    );
    t.throws(() => worker.readJournal(), { is: failure });
    t.throws(() => worker.appendJournal({ i: 2 }), { is: failure });
    t.throws(() => worker.truncateJournal(1), { is: failure });
    t.is(await readFile(journalPath, 'utf8'), original);

    const retryStart = syncAttempts.length;
    failing = false;
    t.deepEqual(worker.readJournal(), [{ i: 0 }, { i: 1 }]);
    t.deepEqual(syncAttempts.slice(retryStart), [journalPath, workerPath]);
    worker.appendJournal({ i: 2 });
    t.is(worker.journalLength(), 3);
    t.deepEqual(worker.readJournal(), [{ i: 0 }, { i: 1 }, { i: 2 }]);
  });
}

for (const tail of ['partial object', 'closing brace']) {
  for (const phase of ['scratch', 'directory']) {
    test(`reopening ${tail} retries after failed ${phase} sync`, async t => {
      const path = await makeStatePath(t);
      const workerPath = join(path, 'workers', workerId);
      const journalPath = join(workerPath, 'journal.jsonl');
      const first = makeFsStore(nodePowers, path).provideWorkerStore(workerId);
      const prefix = [{ i: 1 }, { i: 2 }];
      first.appendJournal({ i: 0 });
      for (const entry of prefix) first.appendJournal(entry);
      first.truncateJournal(1);
      const prefixBytes = '{"base":1}\n{"i":1}\n{"i":2}\n';
      t.is(await readFile(journalPath, 'utf8'), prefixBytes);

      const completeObject = tail === 'closing brace';
      const shortLine = completeObject ? '{"i":3}' : '{"i":3';
      await appendFile(journalPath, shortLine);
      const shortBytes = `${prefixBytes}${shortLine}`;
      const repairedBytes = completeObject ? `${shortBytes}\n` : prefixBytes;
      const entries = completeObject ? [...prefix, { i: 3 }] : prefix;
      const end = 1 + entries.length;
      const following = { i: end };

      const scratch = ['scratch', 'wx'];
      const directory = [workerPath, 'r'];
      const journal = [journalPath, 'r'];
      const failure = Object.assign(Error('injected repair sync failure'), {
        code: 'EIO',
      });
      const failScratch = phase === 'scratch';
      const failingPath = failScratch ? 'scratch' : workerPath;
      let failing = true;
      /** @type {Array<[string, string | number | undefined]>} */
      const syncAttempts = [];
      const syncFiles = makeSyncFilesWithSyncHook((target, flags) => {
        const scratchPrefix = `${journalPath}.`;
        const isScratch =
          flags === 'wx' &&
          target.startsWith(scratchPrefix) &&
          /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}\.tmp$/.test(
            target.slice(scratchPrefix.length),
          );
        const syncPath = isScratch ? 'scratch' : target;
        syncAttempts.push([syncPath, flags]);
        if (failing && syncPath === failingPath) throw failure;
      });
      const powers = { syncFiles, paths: nodePowers.paths };
      const worker = makeFsStore(powers, path).provideWorkerStore(workerId);
      const visibleBytes = failScratch ? shortBytes : repairedBytes;
      t.throws(() => worker.readJournal(1), { is: failure });
      t.deepEqual(syncAttempts, failScratch ? [scratch] : [scratch, directory]);
      t.is(await readFile(journalPath, 'utf8'), visibleBytes);

      // A visible rename after failed directory sync still needs recovery.
      const refusedRetry = failScratch ? [scratch] : [journal, directory];
      for (const operation of [
        () => worker.appendJournal(following),
        () => worker.truncateJournal(2),
        () => worker.journalLength(),
      ]) {
        const start = syncAttempts.length;
        t.throws(operation, { is: failure });
        t.deepEqual(syncAttempts.slice(start), refusedRetry);
        t.is(fs.readFileSync(journalPath, 'utf8'), visibleBytes);
      }

      const retryStart = syncAttempts.length;
      failing = false;
      t.deepEqual(worker.readJournal(1), entries);
      t.is(worker.journalLength(), end);
      t.deepEqual(worker.readJournal(2), entries.slice(1));
      const retry = [failScratch ? scratch : journal, directory];
      t.deepEqual(syncAttempts.slice(retryStart), retry);
      t.is(await readFile(journalPath, 'utf8'), repairedBytes);

      worker.appendJournal(following);
      t.is(worker.journalLength(), end + 1);
      t.deepEqual(worker.readJournal(end), [following]);
      const appendedBytes = `${repairedBytes}${JSON.stringify(following)}\n`;
      t.is(await readFile(journalPath, 'utf8'), appendedBytes);
      const reopened = makeFsStore(powers, path).provideWorkerStore(workerId);
      t.is(reopened.journalLength(), end + 1);
      t.deepEqual(reopened.readJournal(1), [...entries, following]);
      t.deepEqual(reopened.readJournal(end), [following]);
      t.deepEqual(syncAttempts.slice(retryStart), [
        ...retry,
        [journalPath, 'a'],
        journal,
        directory,
      ]);
      t.is(await readFile(journalPath, 'utf8'), appendedBytes);
    });
  }
}

test('a failed append blocks journal use until the acknowledged prefix is durable', async t => {
  const path = await makeStatePath(t);
  const workerPath = join(path, 'workers', workerId);
  const journalPath = join(workerPath, 'journal.jsonl');
  const appendFailure = Object.assign(Error('injected append sync failure'), {
    code: 'EIO',
  });
  const repairFailure = Object.assign(Error('injected repair sync failure'), {
    code: 'EIO',
  });
  let failAppend = false;
  let failRepair = false;
  let successfulDirectorySyncs = 0;
  const syncFiles = makeSyncFilesWithSyncHook(target => {
    if (target === journalPath && failAppend) throw appendFailure;
    if (target === workerPath) {
      if (failRepair) throw repairFailure;
      successfulDirectorySyncs += 1;
    }
  });
  const { counting, counts } = makeCountingSyncFiles(syncFiles);
  const worker = makeFsStore(
    { syncFiles: counting, paths: nodePowers.paths },
    path,
  ).provideWorkerStore(workerId);
  worker.appendJournal({ i: 0 });
  worker.appendJournal({ i: 1 });
  worker.appendJournal({ i: 2 });
  worker.truncateJournal(1);
  const prefix = await readFile(journalPath, 'utf8');

  failAppend = true;
  t.throws(() => worker.appendJournal({ i: 3 }), { is: appendFailure });
  failAppend = false;
  const uncertainBytes = `${prefix}{"i":3}\n`;
  t.is(await readFile(journalPath, 'utf8'), uncertainBytes);
  const previousCounts = { ...counts };
  const uncertainAppend = worker.inspectJournal?.();
  t.deepEqual(uncertainAppend, { length: 3, pending: true });
  t.deepEqual(counts, previousCounts, 'inspection does no journal I/O');
  t.is(await readFile(journalPath, 'utf8'), uncertainBytes);
  failRepair = true;

  t.throws(() => worker.readJournal(), { is: repairFailure });
  t.is(await readFile(journalPath, 'utf8'), prefix, 'the rename is visible');
  t.throws(() => worker.journalLength(), { is: repairFailure });
  t.throws(() => worker.appendJournal({ i: 3 }), { is: repairFailure });
  t.throws(() => worker.truncateJournal(2), { is: repairFailure });

  const directorySyncsBeforeRepair = successfulDirectorySyncs;
  failRepair = false;
  t.is(worker.journalLength(), 3);
  t.true(successfulDirectorySyncs > directorySyncsBeforeRepair);
  t.deepEqual(worker.inspectJournal?.(), { length: 3, pending: false });
  t.deepEqual(uncertainAppend, { length: 3, pending: true });
  t.deepEqual(worker.readJournal(), [{ i: 1 }, { i: 2 }]);
  worker.appendJournal({ i: 3 });
  t.is(worker.journalLength(), 4);
  const reopened = makeFsStore(nodePowers, path).provideWorkerStore(workerId);
  t.deepEqual(reopened.readJournal(), [{ i: 1 }, { i: 2 }, { i: 3 }]);
  t.is(reopened.journalLength(), 4);
});

for (const phase of ['scratch', 'directory']) {
  test(`reconciles the journal base after failed truncate ${phase} sync`, async t => {
    const path = await makeStatePath(t);
    const workerPath = join(path, 'workers', workerId);
    const journalPath = join(workerPath, 'journal.jsonl');
    const entries = [
      { i: 0 },
      { i: 1 },
      { i: 2 },
      { i: 3 },
      { i: 4 },
      { i: 5 },
    ];
    const base = phase === 'scratch' ? 1 : 2;
    const truncateFailure = Object.assign(
      Error('injected truncate sync failure'),
      {
        code: 'EIO',
      },
    );
    const appendFailure = Object.assign(Error('injected append sync failure'), {
      code: 'EIO',
    });
    let failTruncate = false;
    let failAppend = false;
    /** @type {string[]} */
    const syncAttempts = [];
    const syncFiles = makeSyncFilesWithSyncHook((target, flags) => {
      syncAttempts.push(target);
      if (failTruncate) {
        const isTruncateSync =
          phase === 'scratch'
            ? target.startsWith(`${journalPath}.`)
            : target === workerPath;
        if (isTruncateSync) throw truncateFailure;
      }
      if (failAppend && target === journalPath && flags === 'a') {
        throw appendFailure;
      }
    });
    const worker = makeFsStore(
      { syncFiles, paths: nodePowers.paths },
      path,
    ).provideWorkerStore(workerId);
    for (const entry of entries.slice(0, 4)) worker.appendJournal(entry);
    worker.truncateJournal(1);

    failTruncate = true;
    t.throws(() => worker.truncateJournal(2), { is: truncateFailure });
    failTruncate = false;
    const visibleJournal = await readFile(journalPath, 'utf8');
    t.is(visibleJournal.split('\n')[0], JSON.stringify({ base }));

    const syncStart = syncAttempts.length;
    t.deepEqual(worker.inspectJournal?.(), { length: 4, pending: true });
    t.is(syncAttempts.length, syncStart, 'inspection does not sync the trim');
    t.is(await readFile(journalPath, 'utf8'), visibleJournal);
    failAppend = true;
    t.throws(() => worker.appendJournal(entries[4]), { is: appendFailure });
    t.deepEqual(syncAttempts.slice(syncStart), [
      journalPath,
      workerPath,
      journalPath,
    ]);
    failAppend = false;
    worker.appendJournal(entries[4]);
    t.deepEqual(worker.inspectJournal?.(), { length: 5, pending: false });
    t.is(worker.journalLength(), 5);
    worker.appendJournal(entries[5]);
    t.is(worker.journalLength(), 6);
    t.deepEqual(worker.readJournal(), entries.slice(base));
    t.deepEqual(worker.readJournal(3), entries.slice(3));
  });
}

test('a torn final line is left out of the count and repaired before the next append', async t => {
  const path = await makeStatePath(t);
  const first = makeFsStore(nodePowers, path).provideWorkerStore(workerId);
  for (let i = 0; i < 3; i += 1) first.appendJournal({ i });
  // A crash mid-append leaves a partial line; the entry was never delivered.
  await appendFile(join(path, 'workers', workerId, 'journal.jsonl'), '{"i":');

  const worker = makeFsStore(nodePowers, path).provideWorkerStore(workerId);
  t.is(worker.journalLength(), 3);
  worker.appendJournal({ i: 3 });
  t.is(worker.journalLength(), 4);
  t.deepEqual(worker.readJournal(), [{ i: 0 }, { i: 1 }, { i: 2 }, { i: 3 }]);
});

test('deleting a worker forgets its store', async t => {
  const path = await makeStatePath(t);
  const store = makeFsStore(nodePowers, path);
  const worker = store.provideWorkerStore(workerId);
  worker.appendJournal({ i: 0 });
  t.is(worker.journalLength(), 1);
  store.deleteWorker(workerId);
  const replacement = store.provideWorkerStore(workerId);
  t.not(replacement, worker);
  t.is(replacement.journalLength(), 0);
});
