// @ts-check

import harden from '../../../packages/harden/index.js';

/** @import { WireTransfer } from './transfer-fixture.mjs' */

const encoder = new TextEncoder();

/**
 * @param {WireTransfer} image
 * @param {string} name
 */
const scan = (image, name) => {
  const prefix = encoder.encode(name);
  return image.points
    .filter(
      ([[space, key]]) =>
        space === 3 && prefix.every((byte, index) => key[index] === byte),
    )
    .map(
      ([[, key], record]) =>
        /** @type {const} */ ([
          new DataView(Uint8Array.from(key.slice(prefix.length)).buffer),
          new DataView(Uint8Array.from(record).buffer),
        ]),
    );
};

/**
 * @param {WireTransfer} image
 * @param {boolean} pending
 */
export const checkSpreadPoints = (image, pending) => {
  const frames = scan(image, 'script-async-frame/');
  const slots = scan(image, 'script-async-spread/');
  const builders = scan(image, 'script-spread-builder/');
  const callees = scan(image, 'script-spread-callee/');
  const receivers = scan(image, 'script-spread-receiver/');
  const entries = scan(image, 'script-spread-entry/');
  const counts = [frames, slots, builders, callees, receivers, entries];
  if (!pending) {
    if (counts.some(points => points.length !== 0)) {
      throw Error('settled checkpoint retained private spread records');
    }
    return;
  }

  const expectedCounts = [1, 2, 2, 1, 1, 3];
  if (counts.some((points, index) => points.length !== expectedCounts[index])) {
    throw Error('pending checkpoint has unexpected spread point counts');
  }
  const [[frameKey, frame]] = frames;
  const frameId = frameKey.getBigUint64(0);
  if (frame.byteLength !== 125 || frame.getUint32(121) !== 2) {
    throw Error('pending checkpoint has an invalid spread frame');
  }
  for (const [index, [slotKey, slot]] of slots.entries()) {
    const [builderKey, header] = builders[index];
    const expected = index === 0 ? [0, 1, 1, 27] : [2, 3, 2, 10];
    const observed = [
      header.getUint8(4),
      header.getUint32(18),
      header.getUint32(22),
      header.getUint32(26),
    ];
    if (
      slotKey.byteLength !== 12 ||
      slot.byteLength !== 12 ||
      builderKey.byteLength !== 8 ||
      header.byteLength !== 30 ||
      slotKey.getBigUint64(0) !== frameId ||
      slotKey.getUint32(8) !== index ||
      slot.getUint32(0) !== header.getUint32(0) ||
      slot.getBigUint64(4) !== builderKey.getBigUint64(0) ||
      header.getUint8(5) !== 1 ||
      header.getBigUint64(6) !== frameId ||
      header.getUint32(14) !== index ||
      observed.some((number, position) => number !== expected[position])
    ) {
      throw Error('invalid persisted spread builder or continuation slot');
    }
  }
};
harden(checkSpreadPoints);
