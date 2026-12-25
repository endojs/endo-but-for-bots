// @ts-check
/** @import { SyncFilePowers } from '../platform/sync-files.js' */
/** @import { PathPowers } from '../platform/paths.js' */
/** @import { SessionStore, TablesRecord, ThixotropeStore, WorkerMeta, WorkerStore } from './store.js' */
import { Fail, q } from '@endo/errors';
import harden from '@endo/harden';

import {
  assertBundleDigest,
  assertSessionToken,
  assertWorkerId,
  bundleDigestOf,
} from './store-validators.js';

export { assertWorkerId, isSessionToken } from './store-validators.js';

/**
 * Filesystem-backed {@link ThixotropeStore}. All writes are synchronous
 * write-through so durable state always precedes any message reaching a
 * worker ("disk before graph").
 *
 * Layout under `statePath`:
 * - `workers/<workerId>/meta.json`
 * - `workers/<workerId>/tables.json`
 * - `workers/<workerId>/journal.jsonl`
 * - `sessions/<token>/meta.json`
 * - `bundles/<digest>.cjs`
 *
 * @param {{ syncFiles: SyncFilePowers, paths: PathPowers }} powers
 * @param {string} statePath
 * @returns {ThixotropeStore}
 */
export const makeFsStore = ({ syncFiles, paths }, statePath) => {
  const { join } = paths;
  /**
   * @param {string} path
   * @returns {any}
   */
  const readJsonMaybe = path => {
    if (!syncFiles.exists(path)) {
      return undefined;
    }
    return JSON.parse(syncFiles.readText(path));
  };

  const workersPath = join(statePath, 'workers');
  const sessionsPath = join(statePath, 'sessions');
  const bundlesPath = join(statePath, 'bundles');
  syncFiles.makeDirectory(workersPath);
  syncFiles.makeDirectory(sessionsPath);
  syncFiles.makeDirectory(bundlesPath);

  /** @param {string} digest */
  const bundlePath = digest => {
    assertBundleDigest(digest);
    return join(bundlesPath, `${digest}.cjs`);
  };

  /** @param {string} token */
  const makeSessionStore = token => {
    assertSessionToken(token);
    const sessionPath = join(sessionsPath, token);
    syncFiles.makeDirectory(sessionPath);
    const metaPath = join(sessionPath, 'meta.json');
    /** @type {SessionStore} */
    const sessionStore = {
      getMeta: () => readJsonMaybe(metaPath) ?? {},
      setMeta: meta =>
        syncFiles.writeTextAtomic(metaPath, `${JSON.stringify(meta)}\n`),
    };
    return harden(sessionStore);
  };

  /** @param {string} workerId */
  const makeWorkerStore = workerId => {
    assertWorkerId(workerId);
    const workerPath = join(workersPath, workerId);
    syncFiles.makeDirectory(workerPath);
    const tablesPath = join(workerPath, 'tables.json');
    const metaPath = join(workerPath, 'meta.json');
    const journalPath = join(workerPath, 'journal.jsonl');

    // The journal's first line is a header recording the absolute index
    // of the first entry line, so truncation can drop a prefix while
    // keeping absolute indices stable. Truncation rewrites the file via
    // rename so the base and the entries change atomically. Appends can
    // leave an uncertain suffix if the write or sync fails.

    /** @typedef {{ base: number, lines: string[] }} Journal */

    /** @param {string} line */
    const isWholeJsonLine = line => {
      try {
        JSON.parse(line);
        return true;
      } catch (_error) {
        return false;
      }
    };

    // This store is the only writer under the lease, so successful appends
    // can advance the count without rereading the journal.
    let journalBase = 0;
    let journalCount = 0;

    /** @returns {Journal & { exists: boolean, needsRewrite: boolean }} */
    const readJournalFile = () => {
      if (!syncFiles.exists(journalPath)) {
        return { base: 0, lines: [], exists: false, needsRewrite: false };
      }
      const text = syncFiles.readText(journalPath);
      const lines = text.split('\n').filter(line => line !== '');
      const header = JSON.parse(lines[0] ?? '{}');
      typeof header.base === 'number' ||
        Fail`Journal at ${q(journalPath)} is missing its base header`;
      const entries = lines.slice(1);
      const torn =
        entries.length > 0 && !isWholeJsonLine(entries[entries.length - 1]);
      if (torn) {
        entries.pop();
      }
      return {
        base: header.base,
        lines: entries,
        exists: true,
        needsRewrite: torn || !text.endsWith('\n'),
      };
    };

    /** @param {Journal} journal */
    const writeJournalFile = ({ base, lines }) => {
      const text = [JSON.stringify({ base }), ...lines, ''].join('\n');
      syncFiles.writeTextAtomic(journalPath, text);
    };

    const reopenJournal = () => {
      const journal = readJournalFile();
      // A complete tail from a predecessor may still be in the OS cache.
      // Make it durable before any replay or duplicate suppression.
      if (journal.needsRewrite) {
        writeJournalFile(journal);
      } else if (journal.exists) {
        syncFiles.syncFileAndDirectory(journalPath);
      }
      return journal;
    };

    const repairAppend = () => {
      const { base, lines } = readJournalFile();
      (base === journalBase &&
        lines.length >= journalCount &&
        lines.length <= journalCount + 1) ||
        Fail`Journal at ${q(journalPath)} has an unexpected acknowledged prefix`;
      const prefix = { base, lines: lines.slice(0, journalCount) };
      writeJournalFile(prefix);
      return prefix;
    };

    /** @type {(() => Journal) | undefined} */
    let pendingJournalRepair = reopenJournal;

    /** @param {Journal} journal */
    const rememberJournal = ({ base, lines }) => {
      journalBase = base;
      journalCount = lines.length;
      pendingJournalRepair = undefined;
    };

    const repairJournalIfNeeded = () => {
      if (pendingJournalRepair === undefined) return undefined;
      const journal = pendingJournalRepair();
      rememberJournal(journal);
      return journal;
    };

    const readJournal = () => repairJournalIfNeeded() ?? readJournalFile();

    /** @type {WorkerStore} */
    const workerStore = {
      getTablesRecord: () => readJsonMaybe(tablesPath),
      setTablesRecord: record =>
        syncFiles.writeTextAtomic(tablesPath, `${JSON.stringify(record)}\n`),
      getMeta: () => readJsonMaybe(metaPath) ?? {},
      setMeta: meta =>
        syncFiles.writeTextAtomic(metaPath, `${JSON.stringify(meta)}\n`),
      appendJournal: entry => {
        repairJournalIfNeeded();
        const text = `${JSON.stringify(entry)}\n`;
        pendingJournalRepair = repairAppend;
        if (!syncFiles.exists(journalPath)) {
          (journalBase === 0 && journalCount === 0) ||
            Fail`Journal at ${q(journalPath)} is missing`;
          writeJournalFile({ base: 0, lines: [] });
        }
        syncFiles.appendTextDurable(journalPath, text);
        journalCount += 1;
        pendingJournalRepair = undefined;
      },
      readJournal: (from = 0) => {
        const { base, lines } = readJournal();
        return lines
          .slice(Math.max(0, from - base))
          .map(line => JSON.parse(line));
      },
      journalLength: () => {
        repairJournalIfNeeded();
        return journalBase + journalCount;
      },
      inspectJournal: () => {
        pendingJournalRepair !== reopenJournal ||
          Fail`Journal at ${q(journalPath)} has not been initialized`;
        return harden({
          length: journalBase + journalCount,
          pending: pendingJournalRepair !== undefined,
        });
      },
      truncateJournal: upTo => {
        const { base, lines } = readJournal();
        if (upTo <= base) {
          return;
        }
        const end = base + lines.length;
        upTo <= end || Fail`Cannot truncate journal beyond its length`;
        // A sync failure after rename can leave either base visible. Verify
        // that the absolute end survives before accepting that base.
        pendingJournalRepair = () => {
          const journal = readJournalFile();
          (journal.exists &&
            !journal.needsRewrite &&
            (journal.base === base || journal.base === upTo) &&
            journal.base + journal.lines.length === end) ||
            Fail`Journal at ${q(journalPath)} has an unexpected truncation`;
          syncFiles.syncFileAndDirectory(journalPath);
          return journal;
        };
        const trimmed = { base: upTo, lines: lines.slice(upTo - base) };
        writeJournalFile(trimmed);
        rememberJournal(trimmed);
      },
    };
    return harden(workerStore);
  };

  // One store per worker, so every holder of a worker's store shares its
  // journal count.
  /** @type {Map<string, WorkerStore>} */
  const workerStores = new Map();

  /** @type {ThixotropeStore} */
  const store = {
    statePath,
    listWorkerIds: () =>
      syncFiles.exists(workersPath)
        ? syncFiles.listDirectory(workersPath).sort()
        : [],
    provideWorkerStore: workerId => {
      let workerStore = workerStores.get(workerId);
      if (workerStore === undefined) {
        workerStore = makeWorkerStore(workerId);
        workerStores.set(workerId, workerStore);
      }
      return workerStore;
    },
    deleteWorker: workerId => {
      assertWorkerId(workerId);
      workerStores.delete(workerId);
      syncFiles.remove(join(workersPath, workerId), {
        recursive: true,
        force: true,
      });
    },
    getHubState: () => readJsonMaybe(join(statePath, 'hub.json')),
    setHubState: state =>
      syncFiles.writeTextAtomic(
        join(statePath, 'hub.json'),
        `${JSON.stringify(state)}\n`,
      ),
    listSessionTokens: () =>
      syncFiles.exists(sessionsPath)
        ? syncFiles.listDirectory(sessionsPath).sort()
        : [],
    provideSessionStore: makeSessionStore,
    putBundle: text => {
      const digest = bundleDigestOf(text);
      const path = bundlePath(digest);
      // The digest names the bytes: a file already there holds them.
      if (!syncFiles.exists(path)) syncFiles.writeTextAtomic(path, text);
      return digest;
    },
    bundlePath,
    readBundle: digest => {
      const path = bundlePath(digest);
      return syncFiles.exists(path) ? syncFiles.readText(path) : undefined;
    },
    listBundles: () =>
      syncFiles
        .listDirectory(bundlesPath)
        .flatMap(name => {
          // A scratch file left by a crash before its rename is not a bundle.
          const match = /^([0-9a-f]{64})\.cjs$/.exec(name);
          return match ? [match[1]] : [];
        })
        .sort(),
    deleteBundle: digest => {
      syncFiles.remove(bundlePath(digest), { force: true });
    },
  };
  return harden(store);
};
harden(makeFsStore);
