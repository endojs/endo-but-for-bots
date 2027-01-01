// @ts-check
import harden from '@endo/harden';
import { AsyncLocalStorage } from 'node:async_hooks';

import { makeOcapnHub as makeHub } from '../../src/net/hub.js';

/**
 * @typedef {(workerId: string, frames: Array<{bytes: Uint8Array, sequenceNumber: number}>) => void} BatchObserver
 */

/** @type {AsyncLocalStorage<BatchObserver>} */
const observers = new AsyncLocalStorage();

/**
 * @template T
 * @param {BatchObserver} observer
 * @param {() => T} build
 */
export const withBatchObserver = (observer, build) =>
  observers.run(observer, build);
harden(withBatchObserver);

/** @type {typeof makeHub} */
export const makeOcapnHub = options => {
  const hub = makeHub(options);
  const observe = observers.getStore();
  if (!observe) return hub;
  return harden({
    ...hub,
    attachSession: (sessionKey, powers) => {
      const sink = hub.attachSession(sessionKey, powers);
      return harden({
        ...sink,
        deliverBatch: frames => {
          // IH-RECOVERY-EFFECT-1. Record the transport's actual identities
          // before the real sink can suppress an already committed batch.
          observe(
            sessionKey,
            frames.map(({ bytes, sequenceNumber }) => {
              if (typeof sequenceNumber !== 'number') {
                throw Error('Expected a numbered worker batch');
              }
              return { bytes: bytes.slice(), sequenceNumber };
            }),
          );
          sink.deliverBatch(frames);
        },
      });
    },
  });
};
harden(makeOcapnHub);
