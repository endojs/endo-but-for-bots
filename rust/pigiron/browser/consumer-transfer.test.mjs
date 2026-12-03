// @ts-check
import { openIndexedStore } from './indexed-store.mjs';
import { decodeTransfer, transferWire } from './transfer-fixture.mjs';
import { runVm } from './vm-worker.mjs';

/** @import { Transfer } from './indexed-store.mjs' */
/** @import { WireTransfer } from './transfer-fixture.mjs' */

const lineage = '35'.repeat(32);
const prefix = new TextEncoder().encode('consumer-invoke-1/');
const fixtureName = new URLSearchParams(location.search).get('profile');
/** @type {Record<string, [string, string, number]>} */
const profiles = {
  'consumer-invoke': ['21', 'exponentiation', 42],
  'consumer-invoke-bitwise': ['22', 'bitwise', 37],
  'consumer-invoke-boxed-scalars': ['23', 'boxed-scalars', 43],
  'consumer-invoke-durable-set': ['24', 'durable-set', 44],
  'consumer-invoke-set-composition': ['25', 'set-composition', 45],
  'consumer-invoke-native-errors': ['26', 'native-errors', 46],
  'consumer-invoke-aggregate-error': ['27', 'aggregate-error', 47],
  'consumer-invoke-generators': ['28', 'generators', 48],
  'consumer-invoke-promise-combinators': ['29', 'promise-combinators', 49],
  'consumer-invoke-template-literals': ['30', 'template-literals', 50],
  'consumer-invoke-uint8array-iteration': ['31', 'uint8array-iteration', 51],
  'consumer-invoke-base-classes': ['32', 'base-classes', 55],
  'consumer-invoke-new-target': ['33', 'new-target', 59],
  'consumer-invoke-derived-classes': ['34', 'derived-classes', 63],
  'consumer-invoke-reflect-call': ['35', 'reflect-call', 67],
  'consumer-invoke-arguments-object': ['36', 'arguments-object', 71],
  'consumer-invoke-public-class-elements': ['37', 'public-class-elements', 75],
  'consumer-invoke-private-class-elements': [
    '38',
    'private-class-elements',
    79,
  ],
  'consumer-invoke-optional-chains-and-logical-assignment': [
    '39',
    'optional-chains-and-logical-assignment',
    83,
  ],
  'consumer-invoke-async-iteration': ['40', 'async-iteration', 87],
  'consumer-invoke-async-generators': ['41', 'async-generators', 91],
  'consumer-invoke-assignment-patterns': ['42', 'assignment-patterns', 95],
  'consumer-invoke-regexp43': ['43', 'regexp43', 42],
};
const [baseFormat, scriptProfile, replyByte] =
  profiles[fixtureName ?? 'consumer-invoke'];
const format = `${baseFormat}+consumer-invoke-1`;
/** @param {Uint8Array | number[] | undefined} bytes */
const matchesReply = bytes =>
  scriptProfile === 'regexp43'
    ? bytes?.join(',') === '42,1,2,43'
    : bytes?.[0] === replyByte;
const module = await WebAssembly.compileStreaming(
  fetch('/pigiron-browser.wasm'),
);
const fixture = await fetch(`/native.json?profile=${fixtureName}`).then(
  response => response.json(),
);

/** @param {boolean} condition @param {string} diagnostic */
const assert = (condition, diagnostic) => {
  if (!condition) throw Error(diagnostic);
};

/** @param {string} name */
const open = name =>
  openIndexedStore({
    name: `${fixtureName}-${name}`,
    vat: lineage,
    consumerTransferValidator: module,
  });

/** @param {Transfer} image */
const points = image =>
  image.points.filter(([[, key]]) =>
    prefix.every((byte, index) => key[index] === byte),
  );

/** @param {Transfer} image */
const livePin = image => {
  const pin = points(image).find(([[, key]]) => key.length === 38);
  if (!pin) throw Error('missing live pin');
  return pin;
};

try {
  assert(fixture.backend === 'sqlite', 'expected a native SQLite export');
  const source = await open('consumer-source');
  await runVm(module, source, {
    command: 'consumerSeed',
    profile: scriptProfile,
  });
  const browserExport = transferWire(await source.exportCheckpoint('pending'));
  source.close();

  const original = decodeTransfer(
    /** @type {WireTransfer} */ (fixture.nativeExport),
  );
  assert(original.head.formatVersion === format, 'expected ingress format');
  const unconfigured = await openIndexedStore({
    name: `${fixtureName}-consumer-unconfigured`,
    vat: lineage,
  });
  try {
    assert(
      (await unconfigured.importCheckpoint(original, () => true)).status ===
        'failed',
      'authority callback bypassed required transfer validation',
    );
  } finally {
    unconfigured.close();
  }

  const target = await open('consumer-target');
  const authority = (/** @type {Transfer} */ image) =>
    image.head.revision === 'pending';
  try {
    // Invalid images must fail even if the authority check would accept the head.
    for (const mutate of [
      (/** @type {Transfer} */ image) => {
        livePin(image)[1][41] ^= 1;
      },
      (/** @type {Transfer} */ image) => {
        livePin(image)[1][8] = 2;
      },
      (/** @type {Transfer} */ image) => {
        livePin(image)[1][32] = 0xff;
      },
      (/** @type {Transfer} */ image) => {
        livePin(image)[1][40] = 2;
      },
      (/** @type {Transfer} */ image) => {
        livePin(image)[0][1][37] = 0;
      },
      (/** @type {Transfer} */ image) => {
        livePin(image)[0][1][37] = 2;
      },
      (/** @type {Transfer} */ image) => {
        const row = points(image)[0];
        row[0][0] = 3;
      },
      (/** @type {Transfer} */ image) => {
        const metadata = points(image).find(([, value]) => value.length === 33);
        if (!metadata) throw Error('missing lineage');
        metadata[1][1] ^= 1;
      },
      (/** @type {Transfer} */ image) => {
        image.head.formatVersion = baseFormat;
        for (const entry of image.history)
          entry.head.formatVersion = baseFormat;
      },
      (/** @type {Transfer} */ image) => {
        const other = baseFormat === '22' ? '21' : '22';
        image.head.formatVersion = `${other}+consumer-invoke-1`;
        for (const entry of image.history)
          entry.head.formatVersion = image.head.formatVersion;
      },
      (/** @type {Transfer} */ image) => {
        image.head.formatVersion = '20+consumer-invoke-1';
        for (const entry of image.history)
          entry.head.formatVersion = image.head.formatVersion;
      },
    ]) {
      const malformed = structuredClone(original);
      mutate(malformed);
      assert(
        (await target.importCheckpoint(malformed, authority)).status ===
          'failed',
        'invalid ingress image imported',
      );
      assert(
        (await target.request({ id: 'open', op: 'open' })).status === 'fresh',
        'invalid import exposed a browser head',
      );
    }
    assert(
      (await target.importCheckpoint(original, authority)).status ===
        'committed',
      'valid SQLite ingress image did not import',
    );
  } finally {
    target.close();
  }

  const reopened = await open('consumer-target');
  let retired;
  let reply;
  try {
    reply = await runVm(module, reopened, { command: 'consumerReply' });
    assert(
      JSON.stringify(reply) === JSON.stringify(fixture.control.reply),
      'IndexedDB reply fuel, output or frontier differs from SQLite',
    );
    assert(
      matchesReply(reply.state.batches[0][0].payload),
      'typed retained reply did not reach the guest',
    );
    retired = await reopened.exportCheckpoint('retired');
  } finally {
    reopened.close();
  }

  const handoff = await open('consumer-retired');
  try {
    const authoritative = (/** @type {Transfer} */ image) =>
      image.head.revision === retired.head.revision;
    assert(
      (await handoff.importCheckpoint(original, authoritative)).status ===
        'failed',
      'stale export regained retired pin authority',
    );
    assert(
      (await handoff.importCheckpoint(retired, authoritative)).status ===
        'committed',
      'retired checkpoint did not transfer',
    );
    const batch = await handoff.request({
      id: 'batch',
      op: 'batch',
      revision: 'retired',
      batchRevision: 'retired',
    });
    assert(
      batch.status === 'batch' &&
        batch.records[0]?.id[0] === 'retired' &&
        batch.records[0]?.id[1] === 0 &&
        matchesReply(batch.records[0]?.payload),
      'handoff changed retained output identity or payload',
    );
    const result = await runVm(module, handoff, { command: 'consumerReply' });
    assert(result.retired === true, 'retired pin revived after transfer');
  } finally {
    handoff.close();
  }
  await fetch('/report', {
    method: 'POST',
    body: JSON.stringify({
      ok: true,
      evidence: { browserExport, sqliteToBrowser: reply },
    }),
  });
} catch (error) {
  await fetch('/report', {
    method: 'POST',
    body: JSON.stringify({ ok: false, error: String(error) }),
  });
}
