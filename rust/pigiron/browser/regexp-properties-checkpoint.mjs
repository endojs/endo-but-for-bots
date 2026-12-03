// @ts-check

import harden from '../../../packages/harden/index.js';

/** @import { WireTransfer } from './transfer-fixture.mjs' */

const sourcePrefix = new TextEncoder().encode('script-regexp-source/');

/**
 * Mutate the first UTF-16 unit of a script alias in its original source record.
 * @param {WireTransfer} image
 * @param {string} alias
 */
export function damagePropertySource(image, alias) {
  const encoded = Array.from(alias, character => [
    0,
    character.charCodeAt(0),
  ]).flat();
  const source = image.points.find(
    ([[space, key]]) =>
      space === 1 && sourcePrefix.every((byte, index) => key[index] === byte),
  )?.[1];
  const offset = source?.findIndex((_, index) =>
    encoded.every((byte, relative) => source[index + relative] === byte),
  );
  if (!source || offset === undefined || offset < 0) {
    throw Error(`expected profile 54 source alias ${alias}`);
  }
  source[offset + 1] = alias[0].toLowerCase().charCodeAt(0);
}
harden(damagePropertySource);
