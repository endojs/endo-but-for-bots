// @ts-check

import harden from '../../../packages/harden/index.js';

/** @import { WireTransfer } from './transfer-fixture.mjs' */

const encoder = new TextEncoder();
const one = [0, 0, 0, 0, 0, 0, 0, 1];
const bytes = (/** @type {string} */ value) =>
  Array.from(encoder.encode(value));

const rolePrefix = bytes('script-async-object-literal/');
const ownerPrefix = bytes('script-object-literal-owner/');
const framePrefix = bytes('script-async-frame/');
const operandPrefix = bytes('script-async-value/');
const globalKey = [...bytes('script-global/'), ...one];

/** @type {number[]} */
export const lateSourceKey = [
  ...bytes('script-lexical/'),
  ...one,
  ...bytes('lateSource'),
];
harden(lateSourceKey);

/** @param {number[]} left @param {number[]} right */
const equal = (left, right) =>
  left.length === right.length &&
  left.every((byte, index) => byte === right[index]);

/** @param {number[]} record */
const view = record => new DataView(Uint8Array.from(record).buffer);

/** @param {WireTransfer} image @param {number[]} prefix */
const scan = (image, prefix) =>
  image.points.filter(
    ([[space, key]]) =>
      space === 3 && prefix.every((byte, index) => key[index] === byte),
  );

/** @param {WireTransfer} image @param {boolean} pending */
export const checkObjectLiteralPoints = (image, pending) => {
  const frames = scan(image, framePrefix);
  const roles = scan(image, rolePrefix);
  const owners = scan(image, ownerPrefix);
  if (!pending) {
    if (frames.length || roles.length || owners.length) {
      throw Error(
        'settled checkpoint retained private object literal ownership',
      );
    }
    return;
  }

  if (frames.length !== 1 || roles.length !== 1 || owners.length !== 1) {
    throw Error('pending checkpoint has unexpected object literal roles');
  }
  const [[, frameKey], frame] = frames[0];
  const [[, roleKey], role] = roles[0];
  const [[, ownerKey], owner] = owners[0];
  const frameId = frameKey.slice(framePrefix.length);
  const target = role.slice(8);
  const slot = [0, 0, 0, 0];
  if (
    frame.length !== 129 ||
    view(frame).getUint32(125) !== 1 ||
    view(frame).getUint32(121) !== 0 ||
    role.length !== 16 ||
    owner.length !== 12 ||
    !equal(roleKey, [...rolePrefix, ...frameId, ...slot]) ||
    !equal(ownerKey, [...ownerPrefix, ...target]) ||
    !equal(owner, [...frameId, ...slot])
  ) {
    throw Error('pending object literal role or backlink has the wrong shape');
  }
  const position = view(role).getUint32(4);
  const index = new Uint8Array(4);
  new DataView(index.buffer).setUint32(0, position + 2);
  const key = [...operandPrefix, ...frameId, ...index];
  const operand = image.points.find(
    ([[space, stored]]) => space === 3 && equal(stored, key),
  );
  if (!operand || !equal(operand[1], [6, ...target])) {
    throw Error('private target does not match its saved operand');
  }
  const global = image.points.find(
    ([[space, stored]]) => space === 0 && equal(stored, globalKey),
  );
  if (!global || global[1].length !== 8 || equal(global[1], target)) {
    throw Error('expected an unrelated ordinary compartment global');
  }
  return { key, record: [6, ...global[1]] };
};
harden(checkObjectLiteralPoints);
