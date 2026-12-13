// @ts-check
import '@endo/init';
import { decodeBase64, encodeBase64 } from '@endo/base64';
import { decodeHex, encodeHex } from '@endo/hex';
import { deepStrictEqual, ok, strictEqual } from 'node:assert';
import { fork } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { on, once } from 'node:events';
import {
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
  writeSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

import { readDelivery, readMarker } from './effect-replay.js';
import { observeWalFlush } from './flush-witness.mjs';

/** @import { WorkerMeta } from '../../src/store/store.js' */

/**
 * @typedef {{ ownerId: string, recorderId?: string }} FixtureConfig
 * @typedef {{ b64: string, hubSequence?: string }} JournalEntry
 * @typedef {object} HubSession
 * @property {string} processedUpTo
 * @property {string} nextDelivery
 * @property {string[]} queue
 * @property {string[]} queueSequences
 */

const [action, statePath, mode, offsetArg, sizeArg] = process.argv.slice(2);
const partialFold = action === 'published-partial-fold';
const inspectPage = action === 'read' && mode === 'partial-page';
const writebackTrial = mode === 'writeback';
const shortAppend =
  action === 'effect-no-newline' || action === 'effect-partial';
const failedAppend = action === 'failed-destination-append' || shortAppend;
const sqliteCuts = harden([
  'first-fold',
  'first-delete-before-sync',
  'first-delete-after-sync',
  'first-wal-before-sync',
  'first-wal-after-sync',
  'published-fold',
  'published-partial-fold',
  'wal-before-sync',
  'wal-after-sync',
  'wal-inflight',
  'wal-released',
]);
const checkpointCuts = harden([
  'checkpoint-intent',
  'checkpoint-commit',
  'snapshot',
  'promotion-rename',
  'first-rename',
  ...sqliteCuts,
]);
ok(
  statePath &&
    (mode === undefined
      ? !shortAppend
      : inspectPage ||
        (writebackTrial &&
          (failedAppend ||
            action === 'effect-repair-rename' ||
            action === 'first-rename' ||
            action === 'read'))) &&
    (failedAppend ||
      checkpointCuts.includes(action) ||
      [
        'seed',
        'fold-seed',
        'first-seed',
        'read',
        'checkpoint-recovery',
        'effect-seed',
        'effect-control',
        'effect-read',
        'effect-recovery-sync',
        'effect-repair-rename',
      ].includes(action)),
  'Usage: node virtual-power.mjs <action> <statePath> [writeback | partial-page offset size]',
);
const effect = action.startsWith('effect-') || failedAppend;
const firstSeed = action === 'first-seed';
const foldSeed = action === 'fold-seed';
const seed =
  firstSeed || foldSeed || action === 'seed' || action === 'effect-seed';
const sqliteProbeDir = sqliteCuts.includes(action)
  ? mkdtempSync(join(tmpdir(), 'ih-power-sqlite-'))
  : undefined;
const sqliteTracePath =
  sqliteProbeDir === undefined
    ? undefined
    : join(sqliteProbeDir, 'trace.jsonl');
if (sqliteTracePath !== undefined) {
  writeFileSync(sqliteTracePath, '', { flag: 'wx', mode: 0o600 });
}
const observationPath = effect
  ? join(tmpdir(), `ih-power-observations-${randomUUID()}.jsonl`)
  : undefined;
if (observationPath !== undefined) {
  writeFileSync(observationPath, '', { flag: 'wx', mode: 0o600 });
}

/** @param {string} path */
const readText = path => readFileSync(join(statePath, path), 'utf8');

/** @param {Uint8Array} journal */
const readJournal = journal => {
  const headerEnd = journal.indexOf(0x0a);
  ok(headerEnd >= 0, 'Journal header is missing its newline');
  const text = new TextDecoder().decode(journal);
  const rawLines = text.split('\n');
  const [header, ...lines] = rawLines.filter(Boolean);
  const { base } = /** @type {{ base: number }} */ (JSON.parse(header));
  ok(Number.isInteger(base) && base >= 0, 'Invalid journal base');
  /** @type {JournalEntry[]} */
  const entries = [];
  for (const [index, line] of lines.entries()) {
    try {
      entries.push(/** @type {JournalEntry} */ (JSON.parse(line)));
    } catch (error) {
      // The store ignores an incomplete final append on reopening.
      if (index !== lines.length - 1) throw error;
    }
  }
  return {
    header: createHash('sha256')
      .update(journal.subarray(0, headerEnd + 1))
      .digest('hex'),
    journal: createHash('sha256').update(journal).digest('hex'),
    lineCount: rawLines.length - 1,
    terminated: journal.at(-1) === 0x0a,
    base,
    entries,
  };
};

/** @param {string} id */
const readWorker = id => {
  const path = join('workers', id);
  return {
    meta: /** @type {WorkerMeta} */ (
      JSON.parse(readText(join(path, 'meta.json')))
    ),
    ...readJournal(readFileSync(join(statePath, path, 'journal.jsonl'))),
  };
};

/** @param {ReturnType<typeof readJournal>} journal */
const inspectJournal = ({ journal, base, entries }) => ({
  journal,
  journalBase: base,
  journalEnd: base + entries.length,
  increments: entries.flatMap(({ b64 }, index) =>
    readDelivery(decodeBase64(b64))?.method === 'incr' ? [base + index] : [],
  ),
});

const readFixtureConfig = () =>
  /** @type {FixtureConfig} */ (JSON.parse(readText('process.json')));

const inspectState = ({
  digestHeaps = false,
  oneRecorderLine = false,
} = {}) => {
  const { ownerId, recorderId } = readFixtureConfig();
  const { sessions } = /** @type {{ sessions: Record<string, HubSession> }} */ (
    JSON.parse(readText('hub.json'))
  );
  const owner = readWorker(ownerId);
  const snapshots = join(statePath, 'heaps', 'snapshots');
  const heapRefs = readdirSync(snapshots)
    .filter(name => /^[a-f0-9]{64}\.sqlite$/.test(name))
    .map(name => name.slice(0, -'.sqlite'.length))
    .sort();
  const common = {
    meta: owner.meta,
    watermark: sessions[ownerId].processedUpTo,
    ...inspectJournal(owner),
    heapRefs,
    ...(digestHeaps && {
      heapDigests: Object.fromEntries(
        heapRefs.map(ref => [
          ref,
          createHash('sha256')
            .update(readFileSync(join(snapshots, `${ref}.sqlite`)))
            .digest('hex'),
        ]),
      ),
    }),
  };
  if (observationPath === undefined) return common;

  ok(recorderId, 'Missing recorder');
  const recorder = sessions[recorderId];
  const queue = recorder.queue.map((hex, index) => ({
    b64: encodeBase64(decodeHex(hex)),
    hubSequence: recorder.queueSequences[index],
  }));
  const predecessorCut = owner.meta.snapshot?.cut;
  const input =
    predecessorCut === undefined
      ? undefined
      : owner.entries[predecessorCut - owner.base];
  const sourceInput =
    input !== undefined &&
    readDelivery(decodeBase64(input.b64))?.method === 'incrAndFanOut'
      ? input.b64
      : null;
  const sourceEvents = readFileSync(observationPath, 'utf8')
    .split('\n')
    .filter(Boolean)
    .map(line => JSON.parse(line))
    .filter(({ event }) => event === 'dispatch' || event === 'batch');
  const destination = readWorker(recorderId);
  if (oneRecorderLine) {
    ok(
      destination.terminated &&
        destination.lineCount === 2 &&
        destination.entries.length === 1,
      'Expected one complete recorder line after the journal header',
    );
  }
  /** @type {number[]} */
  const markerIndices = [];
  const markers = destination.entries.flatMap(({ b64, hubSequence }, index) => {
    if (readMarker(decodeBase64(b64)) === undefined) return [];
    ok(typeof hubSequence === 'string', 'Missing marker delivery sequence');
    markerIndices.push(destination.base + index);
    return [{ b64, hubSequence }];
  });
  return {
    ...common,
    recorderId,
    recorderDelivery: recorder.nextDelivery,
    recorderMeta: destination.meta,
    recorderJournal: destination.journal,
    recorderHeader: destination.header,
    recorderTerminated: destination.terminated,
    recorderJournalBase: destination.base,
    recorderJournalEnd: destination.base + destination.entries.length,
    queue,
    markers,
    markerIndices,
    sourceInput,
    sourceEvents,
  };
};

/**
 * @param {string} event
 * @param {object} [details]
 * @param {ReturnType<typeof inspectState>} [state]
 */
const emit = (event, details, state = inspectState()) => {
  const record = { event, ...state, ...details };
  writeSync(1, `IH-POWER ${JSON.stringify(record)}\n`);
};

// Inspect the closed fixture without attaching SQLite. The recovery boot
// receives only the offset and size, never the expected contents.
const publishedHeap = () => {
  const ref = readWorker(readFixtureConfig().ownerId).meta.snapshot?.ref;
  ok(typeof ref === 'string' && /^[0-9a-f]{64}$/.test(ref));
  return join(statePath, 'heaps', 'snapshots', `${ref}.sqlite`);
};

/** @param {Uint8Array} data */
const digest = data => createHash('sha256').update(data).digest('hex');

/**
 * @param {number} offset
 * @param {number} pageSize
 */
const rawPage = (offset, pageSize) => {
  const heap = publishedHeap();
  ok(Number.isInteger(pageSize) && pageSize >= 512 && pageSize <= 65_536);
  ok(Number.isInteger(offset) && offset > 0 && offset % pageSize === 0);
  const page = readFileSync(heap).subarray(offset, offset + pageSize);
  strictEqual(page.length, pageSize);
  const wal = readFileSync(`${heap}-wal`);
  return {
    page,
    wal,
    summary: {
      heap,
      offset,
      pageSize,
      mainSha256: digest(page),
      walSha256: digest(wal),
    },
  };
};

const predecessor = partialFold ? readFileSync(publishedHeap()) : undefined;

/**
 * Identify the final version of the selected page through the synced commit.
 * @param {{offset: number, pageSize: number, length: number, frameOffset: number, databasePages: number}} cut
 */
const partialPageWitness = cut => {
  ok(predecessor);
  const { offset, pageSize, length: split, frameOffset: commit } = cut;
  const { page, wal, summary } = rawPage(offset, pageSize);
  const old = predecessor.subarray(offset, offset + pageSize);
  strictEqual(old.length, pageSize);
  ok(
    Number.isInteger(split) &&
      split > 0 &&
      split < pageSize &&
      split % 512 === 0,
  );
  const header = 32;
  const stride = 24 + pageSize;
  strictEqual(wal.readUInt32BE(8), pageSize);
  ok(
    commit >= header &&
      (commit - header) % stride === 0 &&
      commit + stride <= wal.length,
  );
  strictEqual(wal.readUInt32BE(commit + 4), cut.databasePages);
  const salts = wal.subarray(16, 24);
  const frames = [];
  let frameOffset = 0;
  for (let at = header; at <= commit; at += stride) {
    deepStrictEqual(wal.subarray(at + 8, at + 16), salts);
    const number = wal.readUInt32BE(at);
    frames.push(number);
    if (number === offset / pageSize + 1) frameOffset = at;
  }
  ok(frameOffset >= header, 'Missing owner page in committed WAL');
  const target = wal.subarray(frameOffset + 24, frameOffset + stride);
  deepStrictEqual(page.subarray(0, split), target.subarray(0, split));
  deepStrictEqual(page.subarray(split), old.subarray(split));
  ok(!page.equals(target) && !page.equals(old), 'Expected a mixed page');
  return {
    ...summary,
    oldHex: encodeHex(old),
    targetHex: encodeHex(target),
    frameOffset,
    frames,
  };
};

const beforeRead =
  action === 'read' ? readWorker(readFixtureConfig().ownerId) : undefined;
if (!seed) {
  emit(
    'before',
    inspectPage
      ? { partialPage: rawPage(Number(offsetArg), Number(sizeArg)).summary }
      : undefined,
    inspectState({ digestHeaps: writebackTrial && action === 'read' }),
  );
}
const startupCut =
  action === 'checkpoint-recovery' ||
  action === 'effect-recovery-sync' ||
  action === 'effect-repair-rename';
const child = fork(
  fileURLToPath(new URL('./process-daemon.mjs', import.meta.url)),
  startupCut ? [statePath, action] : [statePath],
  {
    env: {
      ...process.env,
      THIXOTROPE_EFFECT_OBSERVATIONS: observationPath,
      THIXOTROPE_POWER_ACTION: action,
      THIXOTROPE_POWER_SQLITE_TRACE: sqliteTracePath,
    },
    execArgv: [],
    serialization: 'advanced',
    stdio: ['ignore', 'ignore', 'inherit', 'ipc'],
  },
);
const messages = on(child, 'message', { close: ['exit'] });
const exited = once(child, 'exit');

/** @param {string} setting */
const readVmInterval = setting => {
  const interval = readFileSync(`/proc/sys/vm/${setting}`, 'utf8').trim();
  ok(/^\d+$/.test(interval), `Invalid Linux VM setting ${setting}`);
  return Number(interval);
};

/** @param {string} phase */
const observeWriteback = async phase => {
  await null;
  const { pid } = child;
  ok(pid !== undefined, 'Missing daemon PID at writeback boundary');
  const stopped = () =>
    /^State:[ \t]+T\b/m.test(readFileSync(`/proc/${pid}/status`, 'utf8'));
  const stopDeadline = performance.now() + 1000;
  // The boundary message can arrive just before the daemon stops itself.
  while (!stopped()) {
    ok(performance.now() < stopDeadline, 'Daemon did not stop at boundary');
    // eslint-disable-next-line no-await-in-loop
    await delay(10);
  }
  const dirtyExpireCentisecs = readVmInterval('dirty_expire_centisecs');
  const dirtyWritebackCentisecs = readVmInterval('dirty_writeback_centisecs');
  const options = {
    digestHeaps: phase === 'first-rename',
    oneRecorderLine: phase === 'failed-destination-append',
  };
  const before = inspectState(options);
  const started = performance.now();
  const minimumMs = 45_000;
  let elapsedMs = 0;
  // Give Linux time for background writeback while the daemon stays stopped.
  while (elapsedMs < minimumMs) {
    // eslint-disable-next-line no-await-in-loop
    await delay(minimumMs - elapsedMs);
    elapsedMs = Math.floor(performance.now() - started);
  }
  ok(stopped(), 'Daemon is no longer stopped after background writeback');
  const state = inspectState(options);
  deepStrictEqual(state, before, 'Observed state changed during writeback');
  return {
    state,
    writeback: {
      elapsedMs,
      dirtyExpireCentisecs,
      dirtyWritebackCentisecs,
      stoppedBefore: true,
      stoppedAfter: true,
    },
  };
};

/** @param {string} event */
const receive = async event => {
  const { done, value } = await messages.next();
  ok(!done, `Daemon exited before ${event}`);
  const [message] = value;
  if (message.event === 'error') throw Error(message.message);
  strictEqual(message.event, event);
  return message;
};

/** @param {string} phase */
const waitForPowerCut = async phase => {
  const {
    phase: observedPhase,
    checkpointRequest,
    rename,
    sqliteTrace,
    ownerStart,
    journalBeforeTrim,
    repair,
  } = await receive('boundary');
  strictEqual(observedPhase, phase);
  let beforeTrim;
  if (phase === 'published-fold' || partialFold) {
    ok(journalBeforeTrim instanceof Uint8Array, 'Missing journal before trim');
    beforeTrim = inspectJournal(readJournal(journalBeforeTrim));
  }
  if (phase === 'effect-repair-rename') {
    const { recorderId } = readFixtureConfig();
    ok(recorderId && /^[a-f0-9]{32}$/.test(recorderId), 'Invalid recorder ID');
    const destination = join(statePath, 'workers', recorderId, 'journal.jsonl');
    ok(
      repair?.recorderId === recorderId &&
        repair.destination === destination &&
        repair.synced === true &&
        typeof repair.scratch === 'string' &&
        repair.scratch.startsWith(`${destination}.`) &&
        /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}\.tmp$/.test(
          repair.scratch.slice(destination.length + 1),
        ),
      'Unexpected recorder journal repair witness',
    );
  }
  const observed = writebackTrial ? await observeWriteback(phase) : undefined;
  let cutState = observed?.state;
  let nativeSync;
  if (phase === 'wal-inflight' || phase === 'wal-released') {
    const cut = sqliteTrace?.at(-1);
    const daemonPid = child.pid;
    ok(
      sqliteTracePath !== undefined &&
        daemonPid !== undefined &&
        cut?.op === 'cut' &&
        cut.boundary === phase &&
        typeof cut.pid === 'number' &&
        Number.isInteger(cut.pid) &&
        cut.pid > 0 &&
        typeof checkpointRequest?.heap === 'string',
      'Missing WAL synchronization boundary',
    );
    // Capture durable state before the device can become blocked.
    cutState = inspectState();
    nativeSync = await observeWalFlush({
      pid: cut.pid,
      daemonPid,
      wal: `${checkpointRequest.heap}-wal`,
      sqliteTracePath,
      flags: cut.syncFlags,
      release: phase === 'wal-released',
    });
  }
  emit(
    'cut',
    {
      phase,
      checkpointRequest,
      rename,
      sqliteTrace,
      ownerStart,
      beforeTrim,
      partialPage: partialFold
        ? partialPageWitness(sqliteTrace.at(-1))
        : undefined,
      repair,
      nativeSync,
      writeback: observed?.writeback,
    },
    cutState,
  );
  // Leave the stopped daemon and its workers in the guest until the external
  // controller terminates the guest without shutdown.
  const [code, signal] = await exited;
  throw Error(`Daemon exited at ${phase} (code ${code}, signal ${signal})`);
};

const run = async () => {
  const startup = startupCut ? waitForPowerCut(action) : receive('ready');
  const { ownerStart, startupInputs, seedCount } = await startup;
  if (checkpointCuts.includes(action)) {
    child.send({ command: 'kill-at', phase: action });
    await waitForPowerCut(action);
  }
  if (failedAppend) {
    child.send({ command: 'effect-trigger', phase: action });
    await waitForPowerCut(action);
  }

  if (action === 'effect-control') {
    child.send({ command: 'effect-trigger' });
    await receive('effect-delivered');
  }
  /** @type {{ count?: string, names?: string[], ownerStart?: unknown } | undefined} */
  let result;
  if (foldSeed) {
    strictEqual(seedCount, '0');
    result = { count: seedCount };
  }
  if (action === 'read' || firstSeed) {
    if (beforeRead !== undefined) {
      const ready = inspectState();
      const offset = (ready.meta.snapshot?.cut ?? 0) - beforeRead.base;
      ok(
        Number.isInteger(offset) &&
          offset >= 0 &&
          offset <= beforeRead.entries.length,
        'Selected checkpoint cut is outside the pre-start owner journal',
      );
      deepStrictEqual(
        startupInputs,
        beforeRead.entries.slice(offset).map(({ b64 }) => b64),
        'Replay differs from the pre-start owner journal suffix',
      );
      emit(
        'ready',
        { ownerStart, replayedInputs: startupInputs.length },
        ready,
      );
    }
    child.send({ command: 'read' });
    const response = await receive('result');
    strictEqual(response.count, firstSeed ? '0' : '1');
    result = { count: response.count, ownerStart: response.ownerStart };
  }
  if (action === 'effect-read' || action === 'effect-control') {
    emit('ready');
    child.send({ command: 'effect-read' });
    const { count, markers } = await receive('result');
    strictEqual(count, 1n);
    const names = harden(['sync', 'job', 'nested']);
    deepStrictEqual(
      markers,
      names.map(name => [name, 1n]),
    );
    result = { count: String(count), names };
  }

  child.send({ command: 'stop' });
  deepStrictEqual(await exited, [0, null]);
  emit('done', result);
};

await run().finally(async () => {
  if (
    child.pid !== undefined &&
    child.exitCode === null &&
    child.signalCode === null
  ) {
    child.kill('SIGKILL');
  }
  await exited.catch(() => {});
  if (observationPath !== undefined) rmSync(observationPath);
  if (sqliteProbeDir !== undefined) rmSync(sqliteProbeDir, { recursive: true });
});
