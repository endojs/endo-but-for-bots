// @ts-check

/** @import { WireTransfer } from './transfer-fixture.mjs' */

const encoder = new TextEncoder();
const families = {
  slot: 'script-async-for-in/',
  cursor: 'script-for-in-cursor/',
  snapshot: 'script-for-in-snapshot/',
  seen: 'script-for-in-seen/',
  visit: 'script-for-in-visit/',
  frame: 'script-async-frame/',
};

/**
 * @param {WireTransfer} image
 * @param {keyof typeof families} family
 */
export function forInPoints(image, family) {
  const prefix = encoder.encode(families[family]);
  return image.points.filter(
    ([[space, key]]) =>
      space === 3 && prefix.every((byte, index) => key[index] === byte),
  );
}

/** @param {WireTransfer} image */
export function checkForInPoints(image) {
  const slots = forInPoints(image, 'slot');
  const cursors = forInPoints(image, 'cursor');
  const frames = forInPoints(image, 'frame').map(([, record]) => record);
  if (
    slots.length !== 3 ||
    cursors.length !== 3 ||
    frames.length !== 3 ||
    forInPoints(image, 'snapshot').length !== 18 ||
    forInPoints(image, 'visit').length !== 3 ||
    forInPoints(image, 'seen').length !== 3 ||
    slots.some(([, record]) => record.length !== 12) ||
    frames.some(record => record.length !== 121 || record[120] !== 1) ||
    frames.filter(record => record[108] === 1).length !== 2
  ) {
    throw Error('expected three suspended enumerations, two inside for-of');
  }

  const firstObject = cursors[0][1].slice(41).join(',');
  if (
    cursors.some(
      ([, record]) =>
        record[4] !== 1 || record.slice(41).join(',') !== firstObject,
    )
  ) {
    throw Error('the suspended cursors must refer to the same object');
  }
}

/** @param {WireTransfer} image */
export function forInDamageCases(image) {
  const [[[, cursorKey], cursor]] = forInPoints(image, 'cursor');
  const [[[, frameKey], frame]] = forInPoints(image, 'frame');
  const primary = forInPoints(image, 'snapshot').find(
    ([[, key]]) => key.at(-1) === 1,
  );
  if (!primary) throw Error('expected an unprocessed for-in candidate');

  /** @param {number[]} record @param {number} index @param {number} byte */
  const replace = (record, index, byte) =>
    record.map((entry, offset) => (offset === index ? byte : entry));

  const overflowingCursor = Uint8Array.from(cursor);
  const dimensions = new DataView(overflowingCursor.buffer, 17, 24);
  dimensions.setUint32(0, 2); // Levels reached
  dimensions.setUint32(4, 16_384); // Snapshot count
  dimensions.setUint32(8, 1); // Next candidate
  dimensions.setUint32(12, 2 ** 31); // Snapshot bytes
  dimensions.setUint32(16, 16_384); // Visited count
  dimensions.setUint32(20, 2 ** 31); // Visited bytes

  return [
    {
      name: 'for-in-owner',
      key: cursorKey,
      record: replace(cursor, 16, 1),
      diagnostic: 'for-in cursor owner or acquisition mismatch',
      importDiagnostic: 'inconsistent for-in cursor owner',
    },
    {
      name: 'for-in-object',
      key: cursorKey,
      record: [...cursor.slice(0, 41), 0],
      diagnostic: 'invalid for-in cursor object',
      importDiagnostic: 'invalid for-in cursor object',
    },
    {
      name: 'for-in-overflowing-dimensions',
      key: cursorKey,
      record: Array.from(overflowingCursor),
      diagnostic: 'invalid for-in cursor dimensions',
      importDiagnostic: 'invalid for-in cursor dimensions',
    },
    {
      name: 'for-in-name',
      key: primary[0][1],
      record: [0],
      diagnostic: 'invalid for-in name record',
      importDiagnostic: 'invalid for-in name record',
    },
    {
      name: 'for-in-frame',
      key: frameKey,
      record: replace(frame, 120, 2),
      diagnostic: 'continuation dimensions',
      importDiagnostic: 'invalid for-in frame layout',
    },
  ];
}

/**
 * @param {WireTransfer} image
 * @param {{key: number[], record: number[]}} damage
 */
export function damageForInImage(image, { key, record }) {
  const malformed = structuredClone(image);
  const point = malformed.points.find(
    ([[space, candidate]]) =>
      space === 3 && candidate.join(',') === key.join(','),
  );
  if (!point) throw Error('expected a for-in checkpoint point to damage');
  point[1] = record;
  return malformed;
}
