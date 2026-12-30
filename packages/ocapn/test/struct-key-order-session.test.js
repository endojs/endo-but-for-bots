// @ts-check

// A struct answer through a live session. Spritely Goblins writes Syrup's
// canonical order, sorting by each key's encoding, so that `2"op` precedes
// `3"key`. These tests tap the test netlayer's TCP socket writes: one checks
// that Endo writes that order on the wire, and one rewrites an answer into
// JavaScript key order to show that the reader refuses the noncanonical form.

import net from 'node:net';
import harden from '@endo/harden';
import { E } from '@endo/eventual-send';
import { Far } from '@endo/marshal';
import { test, makeTestClientPair, fetchRemote } from './_util.js';
import { encodeSwissnum } from '../src/client/util.js';

/** @import { ERef } from '@endo/eventual-send' */
/** @typedef {{ set: (key: string, value: string) => ERef<unknown> }} Store */

// Each test uses its own key and value, so that the tests, which run at
// the same time in this process, each see only their own answer.
/**
 * @param {string} key
 * @param {string} value
 */
const jsOrder = (key, value) =>
  Buffer.from(`{3"key1"${key}2"op3"set5"value1"${value}}`);
/**
 * @param {string} key
 * @param {string} value
 */
const syrupOrder = (key, value) =>
  Buffer.from(`{2"op3"set3"key1"${key}5"value1"${value}}`);

/**
 * Taps every TCP socket write in this process until the returned function
 * is called.
 *
 * @param {(chunk: Buffer) => Buffer} tap
 */
const tapSocketWrites = tap => {
  const { write } = net.Socket.prototype;
  net.Socket.prototype.write = function tappedWrite(chunk, ...rest) {
    const bytes = typeof chunk === 'string' ? chunk : tap(Buffer.from(chunk));
    return write.call(this, bytes, ...rest);
  };
  return () => {
    net.Socket.prototype.write = write;
  };
};

/**
 * @param {Promise<unknown>} promise
 * @param {number} ms
 */
const settleWithin = (promise, ms) =>
  Promise.race([
    promise.then(
      value => ({ state: 'fulfilled', value }),
      reason => ({ state: 'rejected', reason }),
    ),
    new Promise(resolve => setTimeout(() => resolve({ state: 'pending' }), ms)),
  ]);

const makeStoreTable = () =>
  new Map([
    [
      'Store',
      Far('store', {
        set: (key, value) => harden({ key, op: 'set', value }),
      }),
    ],
  ]);

/**
 * @param {string} key
 * @param {string} value
 * @param {(chunk: Buffer) => Buffer} tap
 */
const callSetThroughTap = async (key, value, tap) => {
  const { establishSession, shutdownBoth } = await makeTestClientPair({
    makeDefaultSwissnumTable: makeStoreTable,
  });
  const untap = tapSocketWrites(tap);
  try {
    const {
      sessionA: { ocapn: ocapnA },
    } = await establishSession();
    const store = await /** @type {ERef<Store>} */ (
      fetchRemote(ocapnA.getRemoteBootstrap(), encodeSwissnum('Store'))
    );
    return await settleWithin(E(store).set(key, value), 3000);
  } finally {
    untap();
    shutdownBoth();
  }
};

test('a struct answer goes on the wire in Syrup key order', async t => {
  let syrupOrderFrames = 0;
  let jsOrderFrames = 0;
  const result = await callSetThroughTap('k', 'v', chunk => {
    if (chunk.includes(syrupOrder('k', 'v'))) syrupOrderFrames += 1;
    if (chunk.includes(jsOrder('k', 'v'))) jsOrderFrames += 1;
    return chunk;
  });
  t.deepEqual(result, {
    state: 'fulfilled',
    value: { key: 'k', op: 'set', value: 'v' },
  });
  t.is(syrupOrderFrames, 1);
  t.is(jsOrderFrames, 0);
});

test('a struct answer in noncanonical key order rejects', async t => {
  let rewrites = 0;
  const result = await callSetThroughTap('j', 'w', chunk => {
    const from = syrupOrder('j', 'w');
    const at = chunk.indexOf(from);
    if (at >= 0) {
      // Same length, so the frame's length prefix still holds.
      const rewritten = Buffer.from(chunk);
      jsOrder('j', 'w').copy(rewritten, at);
      rewrites += 1;
      return rewritten;
    }
    return chunk;
  });
  t.is(rewrites, 1);
  t.is(result.state, 'rejected');
});
