// @ts-check

import harden from '../../../packages/harden/index.js';

/** @import { WireTransfer } from './transfer-fixture.mjs' */

const encoder = new TextEncoder();
const encoded = [7, 17, ...encoder.encode('String.fromCodePoint')];
const boundPrefix = encoder.encode('script-bound-function/');

/**
 * @param {WireTransfer} image
 * @param {'saved' | 'bound'} kind
 */
export function damageFromCodePointReference(image, kind) {
  const matches = (/** @type {number[]} */ value) =>
    encoded.every((byte, index) => byte === value[index]);
  const saved = image.points.find(
    ([[space, key], value]) => space === 1 && key[0] === 2 && matches(value),
  );
  const bound = image.points.find(
    ([[space, key], value]) =>
      space === 3 &&
      boundPrefix.every((byte, index) => byte === key[index]) &&
      matches(value),
  );
  if (!saved || !bound) {
    throw Error('expected saved and bound String.fromCodePoint references');
  }
  const [, value] = kind === 'saved' ? saved : bound;
  value[encoded.length - 1] = 0;
}
harden(damageFromCodePointReference);
