// @ts-nocheck
/* eslint-disable no-bitwise */
import test from '@endo/ses-ava/prepare-endo.js';

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import url from 'node:url';
import { PassThrough } from 'node:stream';

import { Far } from '@endo/far';
import { makePromiseKit } from '@endo/promise-kit';
import { encodeUtf8 } from '@endo/utf8/encode.js';

import { encodeEnvelope, writeFrameToStream } from '../src/envelope.js';
import { makeFilePowers } from '../src/manager-node-powers.js';
import { makeDaemonicGoControlPowers } from '../src/manager-go-powers.js';

// A CBOR encoder for the supervisor's answers, after rust/endo/src/codec.rs.
/**
 * @param {number[]} buf
 * @param {number} major
 * @param {number} value
 */
const cborHead = (buf, major, value) => {
  if (value < 24) {
    buf.push((major << 5) | value);
  } else if (value < 0x100) {
    buf.push((major << 5) | 24, value);
  } else if (value < 0x1_0000) {
    buf.push((major << 5) | 25, value >> 8, value & 0xff);
  } else {
    buf.push(
      (major << 5) | 26,
      (value >>> 24) & 0xff,
      (value >>> 16) & 0xff,
      (value >>> 8) & 0xff,
      value & 0xff,
    );
  }
};
const cborText = (buf, text) => {
  const bytes = encodeUtf8(text);
  cborHead(buf, 3, bytes.length);
  buf.push(...bytes);
};

// encode_worker_list: an array of six-entry maps.
const encodeWorkerList = workers => {
  const buf = [];
  cborHead(buf, 4, workers.length);
  for (const { handle, pid } of workers) {
    cborHead(buf, 5, 6);
    cborText(buf, 'handle');
    cborHead(buf, 0, handle);
    cborText(buf, 'platform');
    cborText(buf, 'separate');
    cborText(buf, 'command');
    cborText(buf, process.execPath);
    cborText(buf, 'args');
    cborHead(buf, 4, 1);
    cborText(buf, 'worker-go.js');
    cborText(buf, 'pid');
    cborHead(buf, 0, pid);
    cborText(buf, 'started');
    cborText(buf, '2026-12-13T00:00:00Z');
  }
  return new Uint8Array(buf);
};

const encodeHandle = handle => {
  const buf = [];
  cborHead(buf, 0, handle);
  return new Uint8Array(buf);
};

// A stand-in supervisor: it answers each spawn with the next handle and
// each list with its table, in order, as endor does.
const makeSupervisor = workers => {
  const envelopeReadStream = new PassThrough();
  const sent = [];
  let nextHandle = 0;
  const reply = env =>
    writeFrameToStream(envelopeReadStream, encodeEnvelope(env));
  const sendEnvelope = async (handle, verb, payload, nonce) => {
    sent.push({ handle, verb, nonce });
    if (handle !== 0) return;
    if (verb === 'spawn') {
      const workerHandle = workers[nextHandle].handle;
      nextHandle += 1;
      reply({
        handle: 0,
        verb: 'spawned',
        payload: encodeHandle(workerHandle),
        nonce,
      });
    } else if (verb === 'list') {
      reply({ handle: 0, verb: 'workers', payload: encodeWorkerList(workers) });
    }
  };
  const exit = handle => reply({ handle, verb: 'exited' });
  return { envelopeReadStream, sendEnvelope, sent, exit };
};

const exists = file =>
  fs.promises.access(file).then(
    () => true,
    () => false,
  );

test('the Go manager writes and removes worker.pid from the supervisor list', async t => {
  const root = await fs.promises.mkdtemp(
    path.join(os.tmpdir(), 'endo-go-pid-'),
  );
  t.teardown(() => fs.promises.rm(root, { recursive: true, force: true }));
  const config = {
    statePath: path.join(root, 'state'),
    ephemeralStatePath: path.join(root, 'run'),
  };
  // Two workers, the second with a pid past 16 bits.
  const workers = [
    { handle: 7, pid: 4321 },
    { handle: 9, pid: 1_234_567 },
  ];
  const supervisor = makeSupervisor(workers);
  const filePowers = makeFilePowers({ fs, path });
  const { makeWorker, startEnvelopeReader } = makeDaemonicGoControlPowers(
    config,
    url.fileURLToPath,
    filePowers,
    supervisor,
  );
  startEnvelopeReader();

  const cancelledKit = makePromiseKit();
  cancelledKit.promise.catch(() => {});
  t.teardown(() => cancelledKit.reject(Error('test over')));
  const facet = Far('DaemonWorkerFacet', {});
  const forceCancelled = new Promise(() => {});

  const first = await makeWorker(
    'a1',
    facet,
    cancelledKit.promise,
    forceCancelled,
  );
  const second = await makeWorker(
    'b2',
    facet,
    cancelledKit.promise,
    forceCancelled,
  );
  first.workerDaemonFacet.catch(() => {});
  second.workerDaemonFacet.catch(() => {});

  const pidFile = id =>
    path.join(config.ephemeralStatePath, 'worker', id, 'worker.pid');
  t.is(await fs.promises.readFile(pidFile('a1'), 'utf8'), '4321\n');
  t.is(await fs.promises.readFile(pidFile('b2'), 'utf8'), '1234567\n');
  t.deepEqual(
    supervisor.sent.filter(s => s.handle === 0).map(s => s.verb),
    ['spawn', 'list', 'spawn', 'list'],
  );

  supervisor.exit(7);
  await first.workerTerminated;
  // eslint-disable-next-line no-await-in-loop
  for (let i = 0; i < 100 && (await exists(pidFile('a1'))); i += 1) {
    // eslint-disable-next-line no-await-in-loop
    await new Promise(resolve => setTimeout(resolve, 10));
  }
  t.false(
    await exists(pidFile('a1')),
    'worker.pid is removed when the worker exits',
  );
  t.true(await exists(pidFile('b2')), 'another worker keeps its worker.pid');
});
