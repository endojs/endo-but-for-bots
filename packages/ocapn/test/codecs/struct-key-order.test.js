// @ts-check

// OCapN structs use Syrup's canonical dictionary order for both reading and
// writing. That order sorts entries by the bytes of their encoded keys (Syrup
// README, "Pseudo-specification"), the same order the generic Syrup dictionary
// codec writes and that Spritely Goblins writes.
// A Syrup string key is its UTF-8 byte length in decimal, `"`, then its
// UTF-8 bytes, so this order compares UTF-8 bytes, never JavaScript's
// UTF-16 code units, and compares the length prefix first.

import test from '@endo/ses-ava/test.js';
import harden from '@endo/harden';

import {
  makeStructCodecForValues,
  sortStructKeys,
} from '../../src/codecs/subtypes.js';
import {
  AnyCodec,
  decodeSyrup,
  encodeSyrup,
} from '../../src/syrup/js-representation.js';
import { makeSyrupReader } from '../../src/syrup/decode.js';
import { makeSyrupWriter } from '../../src/syrup/encode.js';
import { makeCodecTestKit } from './_codecs_util.js';

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

const StructCodec = makeStructCodecForValues('OcapnStruct', () => AnyCodec);

/** @param {string} syrup */
const readStruct = syrup =>
  StructCodec.read(makeSyrupReader(textEncoder.encode(syrup), { name: syrup }));

/** @param {Record<string, unknown>} value */
const writeStruct = value => {
  const writer = makeSyrupWriter();
  StructCodec.write(harden(value), writer);
  return textDecoder.decode(writer.getBytes());
};

// The two orders of one struct from the report: JavaScript string order,
// which the struct writer used to write and the struct reader used to
// require, and Syrup's encoded-key order, which Goblins writes.
const JS_ORDER = '{3"key1"k2"op3"set5"value1"v}';
const SYRUP_ORDER = '{2"op3"set3"key1"k5"value1"v}';

test('the struct reader accepts canonical Syrup order', t => {
  const expected = { key: 'k', op: 'set', value: 'v' };
  t.deepEqual(readStruct(SYRUP_ORDER), expected);
});

test('the struct reader refuses JavaScript key order', t => {
  const error = t.throws(() => readStruct(JS_ORDER));
  t.is(
    /** @type {Error} */ (error.cause).message,
    'OcapnStruct keys must be in canonical Syrup order, got "op" immediately after "key" at index 9 of {3"key1"k2"op3"set5"value1"v}',
  );
});

test('the struct writer and the generic Syrup writer write the same bytes', t => {
  const value = { key: 'k', op: 'set', value: 'v' };
  t.is(writeStruct(value), SYRUP_ORDER);
  t.is(textDecoder.decode(encodeSyrup(value)), SYRUP_ORDER);
  // So the generic Syrup decoder, which requires canonical order, accepts
  // what the struct writer writes.
  t.deepEqual(decodeSyrup(textEncoder.encode(writeStruct(value))), value);
});

test('encoded-key order puts `op` before `key`', t => {
  // The raw UTF-8 bytes of the keys would put `key` before `op`; the Syrup
  // encoding compares `2"op` with `3"key`, so the shorter key comes first.
  t.deepEqual(sortStructKeys(['key', 'op']), ['op', 'key']);
  t.is(writeStruct({ key: 1n, op: 2n }), '{2"op2+3"key1+}');
});

test('encoded-key order compares UTF-8 bytes, not UTF-16 code units', t => {
  // Both keys are four UTF-8 bytes, so their length prefixes are equal.
  // U+FF61 is EF BD A1 in UTF-8 and U+1F600 is F0 9F 98 80, so by bytes
  // '｡a' comes first; by UTF-16 code units (0xFF61 against the high
  // surrogate 0xD83D) JavaScript's `<` puts '\u{1F600}' first.
  const halfwidth = '｡a';
  const emoji = '\u{1F600}';
  t.true(emoji < halfwidth, 'JavaScript order differs');
  t.deepEqual(sortStructKeys([emoji, halfwidth]), [halfwidth, emoji]);
  t.is(
    writeStruct({ [emoji]: 1n, [halfwidth]: 2n }),
    `{4"${halfwidth}2+4"${emoji}1+}`,
  );
  t.is(
    textDecoder.decode(encodeSyrup({ [emoji]: 1n, [halfwidth]: 2n })),
    `{4"${halfwidth}2+4"${emoji}1+}`,
  );
});

test('encoded-key order compares the decimal length prefix as bytes', t => {
  // `10"` sorts before `9"`, so a ten-byte key precedes a nine-byte key.
  const ten = 'abcdefghij';
  const nine = 'abcdefghi';
  t.deepEqual(sortStructKeys([nine, ten]), [ten, nine]);
  t.is(writeStruct({ [nine]: 9n, [ten]: 10n }), `{10"${ten}10+9"${nine}9+}`);
  t.is(
    textDecoder.decode(encodeSyrup({ [nine]: 9n, [ten]: 10n })),
    `{10"${ten}10+9"${nine}9+}`,
  );
});

test('structs round-trip through the passable codec in canonical order', t => {
  const { PassableCodec } = makeCodecTestKit();
  const value = PassableCodec.read(
    makeSyrupReader(textEncoder.encode(SYRUP_ORDER), { name: SYRUP_ORDER }),
  );
  t.deepEqual(value, { key: 'k', op: 'set', value: 'v' });
  const writer = makeSyrupWriter();
  PassableCodec.write(harden(value), writer);
  t.is(textDecoder.decode(writer.getBytes()), SYRUP_ORDER);
});
