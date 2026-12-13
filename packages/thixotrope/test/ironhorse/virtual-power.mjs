// @ts-check
import '@endo/init';
import { decodeBase64, encodeBase64 } from '@endo/base64';
import { decodeHex } from '@endo/hex';
import { deepStrictEqual, ok, strictEqual } from 'node:assert';
import { fork } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { on, once } from 'node:events';
import { readFileSync, rmSync, writeFileSync, writeSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { readDelivery, readMarker } from './effect-replay.js';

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

const [action, statePath] = process.argv.slice(2);
const checkpointCuts = harden([
  'checkpoint-intent',
  'checkpoint-commit',
  'snapshot',
  'promotion-rename',
]);
ok(
  statePath &&
    (checkpointCuts.includes(action) ||
      [
        'seed',
        'read',
        'checkpoint-recovery',
        'effect-seed',
        'failed-destination-append',
        'effect-control',
        'effect-read',
        'effect-recovery-sync',
      ].includes(action)),
  'Usage: node virtual-power.mjs <action> <statePath>',
);
const effect =
  action.startsWith('effect-') || action === 'failed-destination-append';
const seed = action === 'seed' || action === 'effect-seed';
const observationPath = effect
  ? join(tmpdir(), `ih-power-observations-${randomUUID()}.jsonl`)
  : undefined;
if (observationPath !== undefined) {
  writeFileSync(observationPath, '', { flag: 'wx', mode: 0o600 });
}

/** @param {string} path */
const readText = path => readFileSync(join(statePath, path), 'utf8');

/** @param {string} id */
const readWorker = id => {
  const path = join('workers', id);
  const journal = readFileSync(join(statePath, path, 'journal.jsonl'));
  const headerEnd = journal.indexOf(0x0a);
  ok(headerEnd >= 0, 'Journal header is missing its newline');
  const text = new TextDecoder().decode(journal);
  const [header, ...lines] = text.split('\n').filter(Boolean);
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
    meta: /** @type {WorkerMeta} */ (
      JSON.parse(readText(join(path, 'meta.json')))
    ),
    header: createHash('sha256')
      .update(journal.subarray(0, headerEnd + 1))
      .digest('hex'),
    journal: createHash('sha256').update(journal).digest('hex'),
    base,
    entries,
  };
};

const inspectState = () => {
  const { ownerId, recorderId } = /** @type {FixtureConfig} */ (
    JSON.parse(readText('process.json'))
  );
  const { sessions } = /** @type {{ sessions: Record<string, HubSession> }} */ (
    JSON.parse(readText('hub.json'))
  );
  const owner = readWorker(ownerId);
  const common = {
    meta: owner.meta,
    watermark: sessions[ownerId].processedUpTo,
    journal: owner.journal,
    journalBase: owner.base,
    journalEnd: owner.base + owner.entries.length,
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
    recorderDelivery: recorder.nextDelivery,
    recorderMeta: destination.meta,
    recorderJournal: destination.journal,
    recorderHeader: destination.header,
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
 * @param {{ phase?: string, count?: string, names?: string[] }} [details]
 */
const emit = (event, details) => {
  const record = { event, ...inspectState(), ...details };
  writeSync(1, `IH-POWER ${JSON.stringify(record)}\n`);
};

if (!seed) emit('before');
const startupCut =
  action === 'checkpoint-recovery' || action === 'effect-recovery-sync';
const child = fork(
  fileURLToPath(new URL('./process-daemon.mjs', import.meta.url)),
  startupCut ? [statePath, action] : [statePath],
  {
    env: {
      ...process.env,
      THIXOTROPE_EFFECT_OBSERVATIONS: observationPath,
    },
    execArgv: [],
    serialization: 'advanced',
    stdio: ['ignore', 'ignore', 'inherit', 'ipc'],
  },
);
const messages = on(child, 'message', { close: ['exit'] });
const exited = once(child, 'exit');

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
  const boundary = await receive('boundary');
  strictEqual(boundary.phase, phase);
  emit('cut', { phase });
  // Leave the stopped daemon and its workers in the guest until the external
  // controller terminates the guest without shutdown.
  const [code, signal] = await exited;
  throw Error(`Daemon exited at ${phase} (code ${code}, signal ${signal})`);
};

const run = async () => {
  const startup = startupCut ? waitForPowerCut(action) : receive('ready');
  await startup;
  if (checkpointCuts.includes(action)) {
    child.send({ command: 'kill-at', phase: action });
    await waitForPowerCut(action);
  }
  if (action === 'failed-destination-append') {
    child.send({ command: 'effect-trigger', phase: action });
    await waitForPowerCut(action);
  }

  if (action === 'effect-control') {
    child.send({ command: 'effect-trigger' });
    await receive('effect-delivered');
  }
  /** @type {{ count?: string, names?: string[] } | undefined} */
  let result;
  if (action === 'read') {
    emit('ready');
    child.send({ command: 'read' });
    const { count } = await receive('result');
    strictEqual(count, '1');
    result = { count };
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
});
