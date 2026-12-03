// @ts-check

import harden from '../../../packages/harden/index.js';

/** @import { WireTransfer } from './transfer-fixture.mjs' */

/** @param {WireTransfer} image @param {string} format */
export function checkLargeByteViewsPoints(image, format) {
  if (
    image.head.formatVersion !== format ||
    image.history.some(entry => entry.head.formatVersion !== format)
  ) {
    throw Error(`expected the ${format} checkpoint tuple throughout history`);
  }

  /** @type {Map<string, Map<number, number[]>>} */
  const buffers = new Map();
  for (const [[space, key], record] of image.points) {
    if (space !== 1 || key[0] !== 5) continue;
    const buffer = key.slice(1, -4).join(',');
    const pageBytes = Uint8Array.from(key.slice(-4));
    const index = new DataView(pageBytes.buffer).getUint32(0);
    if (!buffers.has(buffer)) buffers.set(buffer, new Map());
    buffers.get(buffer)?.set(index, record);
  }
  const backing = [...buffers.values()].filter(pages => pages.has(25_599));
  const [pages] = backing;
  if (
    backing.length !== 1 ||
    pages?.size !== 3 ||
    [...pages.values()].some(page => page.length !== 4096) ||
    pages.get(0)?.[4095] !== 17 ||
    pages.get(1)?.[0] !== 23 ||
    pages.get(25_599)?.[4095] !== 31
  ) {
    throw Error('expected exactly three persisted pages on the 100 MiB buffer');
  }
}
harden(checkLargeByteViewsPoints);
