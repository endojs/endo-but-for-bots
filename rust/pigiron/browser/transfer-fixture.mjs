// @ts-check

import harden from '../../../packages/harden/index.js';

/** @import { Head, Output, Transfer } from './indexed-store.mjs' */

/** @typedef {Omit<Head, 'consumer'> & {consumer: number[]}} WireHead */
/** @typedef {Omit<Output, 'payload'> & {payload: number[]}} WireOutput */
/**
 * @typedef {{lineage: string, head: WireHead,
 *   points: [[number, number[]], number[]][],
 *   history: {head: WireHead, parent: string | null}[],
 *   batches: [string, WireOutput[]][]}} WireTransfer
 */

/**
 * Represent bytes as JSON arrays only at the trusted test transport edge.
 * Native validation checks exact bytes, keys and verified artifact bindings.
 *
 * @param {Transfer} transfer
 * @returns {WireTransfer}
 */
export const transferWire = transfer =>
  JSON.parse(
    JSON.stringify(transfer, (_, value) =>
      value instanceof Uint8Array ? Array.from(value) : value,
    ),
  );
harden(transferWire);

/** @param {WireTransfer} wire @returns {Transfer} */
export const decodeTransfer = wire =>
  harden({
    lineage: wire.lineage,
    head: { ...wire.head, consumer: Uint8Array.from(wire.head.consumer) },
    points: wire.points.map(([[space, key], value]) => [
      [space, Uint8Array.from(key)],
      Uint8Array.from(value),
    ]),
    history: wire.history.map(entry => ({
      ...entry,
      head: { ...entry.head, consumer: Uint8Array.from(entry.head.consumer) },
    })),
    batches: wire.batches.map(([revision, outputs]) => [
      revision,
      outputs.map(output => ({
        ...output,
        payload: Uint8Array.from(output.payload),
      })),
    ]),
  });
harden(decodeTransfer);
