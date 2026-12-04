// @ts-check
import { openIndexedStore } from './indexed-store.mjs';
import { checkLargeByteViewsPoints } from './large-byte-views-checkpoint.mjs';
import { damagePropertySource } from './regexp-properties-checkpoint.mjs';
import { damageFromCodePointReference } from './string-from-code-point-checkpoint.mjs';
import { decodeTransfer, transferWire } from './transfer-fixture.mjs';
import { runVm } from './vm-worker.mjs';

/** @import { Transfer } from './indexed-store.mjs' */
/** @import { WireTransfer } from './transfer-fixture.mjs' */

const lineage = '35'.repeat(32);
const prefix = new TextEncoder().encode('consumer-invoke-1/');
const parameters = new URLSearchParams(location.search);
const fixtureName = parameters.get('profile');
const phase = parameters.get('phase');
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
  'consumer-invoke-large-byte-views': ['50', 'large-byte-views', 96],
  'consumer-invoke-named-async-functions': ['52', 'named-async-functions', 101],
  'consumer-invoke-array-reduction': ['53', 'array-reduction', 106],
  'consumer-invoke-regexp-properties': ['54', 'regexp-properties', 42],
  'consumer-invoke-string-from-code-point': [
    '55',
    'string-from-code-point',
    42,
  ],
  'consumer-invoke-array-string': ['56', 'array-string', 42],
  'consumer-invoke-bigint-objects': ['57', 'bigint-objects', 42],
  'consumer-invoke-bigint-comparisons': ['58', 'bigint-comparisons', 42],
  'consumer-invoke-bigint-operators': ['59', 'bigint-operators', 42],
  'consumer-invoke-proxy62': ['62', 'proxy62', 42],
  'consumer-invoke-json': ['61', 'json', 42],
  'consumer-invoke-object-descriptors': ['60', 'object-descriptors', 42],
  'consumer-invoke-regexp43': ['43', 'regexp43', 42],
};
const [baseFormat, scriptProfile, replyByte] =
  profiles[fixtureName ?? 'consumer-invoke'];
const format = `${baseFormat}+consumer-invoke-1`;
/** @param {Uint8Array | number[] | undefined} bytes */
const matchesReply = bytes =>
  scriptProfile === 'regexp43'
    ? bytes?.join(',') === '42,1,2,43'
    : scriptProfile === 'regexp-properties'
      ? bytes?.join(',') === '42,1,3,2'
      : scriptProfile === 'string-from-code-point'
        ? bytes?.join(',') === '42,4,0,2'
        : [
              'large-byte-views',
              'array-reduction',
              'array-string',
              'bigint-objects',
              'bigint-comparisons',
              'bigint-operators',
              'json',
              'proxy62',
              'object-descriptors',
            ].includes(scriptProfile)
          ? bytes?.length === 1 && bytes[0] === replyByte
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

/** @param {Transfer} original */
async function prepare(original) {
  const source = await open('consumer-source');
  try {
    await runVm(module, source, {
      command: 'consumerSeed',
      profile: scriptProfile,
    });
  } finally {
    source.close();
  }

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
        let other =
          scriptProfile === 'object-descriptors'
            ? '59'
            : scriptProfile === 'bigint-operators'
              ? '58'
              : scriptProfile === 'bigint-comparisons'
                ? '57'
                : scriptProfile === 'bigint-objects'
                  ? '56'
                  : scriptProfile === 'array-string'
                    ? '55'
                    : scriptProfile === 'regexp-properties'
                      ? '53'
                      : scriptProfile === 'string-from-code-point'
                        ? '54'
                        : scriptProfile === 'large-byte-views'
                          ? '49'
                          : baseFormat === '22'
                            ? '21'
                            : '22';
        if (scriptProfile === 'json') other = '60';
        if (scriptProfile === 'proxy62') other = '61';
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
    if (scriptProfile === 'string-from-code-point') {
      for (const kind of /** @type {const} */ (['saved', 'bound'])) {
        const damaged = transferWire(original);
        damageFromCodePointReference(damaged, kind);
        assert(
          (await target.importCheckpoint(decodeTransfer(damaged), authority))
            .status === 'failed',
          'malformed String.fromCodePoint reference imported into consumer store',
        );
        assert(
          (await target.request({ id: 'open', op: 'open' })).status === 'fresh',
          'malformed String.fromCodePoint reference exposed a consumer head',
        );
      }
    }
    if (scriptProfile === 'regexp-properties') {
      const damaged = transferWire(original);
      damagePropertySource(damaged, 'Hira');
      assert(
        (await target.importCheckpoint(decodeTransfer(damaged), authority))
          .status === 'failed',
        'malformed property source imported into consumer store',
      );
      assert(
        (await target.request({ id: 'open', op: 'open' })).status === 'fresh',
        'malformed property source exposed a browser consumer head',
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
}

/** @param {Transfer} image @param {number} tag */
function proxyHeader(image, tag) {
  const [header, ...extras] = image.points.filter(
    ([[space, key], record]) =>
      space === 1 && key[0] === 1 && record[0] === tag,
  );
  if (!header || extras.length)
    throw Error('expected one Proxy or revoker header');
  return header;
}

/** @param {Transfer} image */
function checkLiveProxy(image) {
  const [[, proxyKey], proxy] = proxyHeader(image, 0x23);
  const [, revoker] = proxyHeader(image, 0x24);
  assert(
    proxy.length === 23 &&
      proxy[1] === 1 &&
      proxy[2] === 1 &&
      proxy[3] === 9 &&
      proxy[4] === 6 &&
      proxy[13] === 9 &&
      proxy[14] === 6,
    'live callable Proxy did not retain both heap references',
  );
  assert(
    revoker[1] === 1 &&
      revoker.subarray(2).join(',') === proxyKey.subarray(1).join(','),
    'saved revoker did not point to the live Proxy',
  );
}

/** @param {Transfer} live @param {Transfer} retired */
function checkRevokedProxy(live, retired) {
  for (const expected of ['35,1,0', '36,0']) {
    const tag = Number(expected.split(',')[0]);
    const [[, key], record] = proxyHeader(retired, tag);
    const [[, liveKey]] = proxyHeader(live, tag);
    assert(
      key.join(',') === liveKey.join(',') && record.join(',') === expected,
      'revocation changed an identity or retained a cleared slot',
    );
  }
}

async function abortProxyPublication() {
  let injected = false;
  let aborted = false;
  let stagedOutputs = false;
  const store = await openIndexedStore({
    name: `${fixtureName}-consumer-target`,
    vat: lineage,
    consumerTransferValidator: module,
    trace(event) {
      if (event.op !== 'publish') return;
      aborted ||= event.access === 'abort';
      stagedOutputs ||=
        event.access === 'add' &&
        event.store === 'batches' &&
        event.bytes === 2;
    },
    testHooks: {
      afterPointPut() {
        if (injected) return false;
        injected = true;
        return true;
      },
    },
  });
  try {
    const before = JSON.stringify(
      transferWire(await store.exportCheckpoint('pending')),
    );
    const failure = await runVm(module, store, {
      command: 'consumerReplyAbort',
    });
    assert(
      injected && aborted && stagedOutputs,
      'expected an aborted publication of the guest outputs',
    );
    assert(
      JSON.stringify(failure.aborted) ===
        JSON.stringify(fixture.control.reply.fuel) &&
        failure.state.revision === 'pending',
      'discarded publication did not execute the full guest delivery',
    );
    assert(
      before ===
        JSON.stringify(transferWire(await store.exportCheckpoint('pending'))),
      'failed publication changed the pending checkpoint',
    );
    return failure;
  } finally {
    store.close();
  }
}

/** @param {Transfer} original */
async function transfer(original) {
  const source = await open('consumer-source');
  let browserExport;
  try {
    const pending = await source.exportCheckpoint('pending');
    if (scriptProfile === 'proxy62') checkLiveProxy(pending);
    browserExport = transferWire(pending);
    if (scriptProfile === 'large-byte-views') {
      checkLargeByteViewsPoints(browserExport, format);
      checkLargeByteViewsPoints(fixture.nativeExport, format);
    }
  } finally {
    source.close();
  }

  const reopened = await open('consumer-target');
  let retired;
  let reply;
  let retry;
  try {
    if (
      [
        'regexp-properties',
        'string-from-code-point',
        'array-string',
        'bigint-objects',
        'bigint-comparisons',
        'bigint-operators',
        'json',
        'object-descriptors',
        'proxy62',
      ].includes(scriptProfile)
    ) {
      const { exhausted, exact } = fixture.retry;
      const before = JSON.stringify(
        transferWire(await reopened.exportCheckpoint('pending')),
      );
      const failed = await runVm(module, reopened, {
        command: 'consumerReply',
        shortBudget: exhausted.exhausted.initial,
      });
      assert(
        JSON.stringify(failed) === JSON.stringify(exhausted),
        'one-short IndexedDB consumer reply differs from SQLite',
      );
      const after = JSON.stringify(
        transferWire(await reopened.exportCheckpoint('pending')),
      );
      assert(
        before === after,
        'consumer fuel exhaustion changed the checkpoint',
      );
      const completed = await runVm(module, reopened, {
        command: 'consumerReply',
        shortBudget: exact.fuel.initial,
      });
      assert(
        JSON.stringify(completed) === JSON.stringify(exact),
        'exact-fuel IndexedDB consumer retry differs from SQLite',
      );
      retry = { exhausted: failed, exact: completed };
      reply = completed;
    } else {
      reply = await runVm(module, reopened, { command: 'consumerReply' });
    }
    assert(
      JSON.stringify(reply.state) ===
        JSON.stringify(fixture.control.reply.state) &&
        reply.fuel.consumed === fixture.control.reply.fuel.consumed &&
        (retry !== undefined ||
          JSON.stringify(reply.fuel) ===
            JSON.stringify(fixture.control.reply.fuel)),
      'IndexedDB reply fuel, output or frontier differs from SQLite',
    );
    assert(
      matchesReply(reply.state.batches[0][0].payload),
      'typed retained reply did not reach the guest',
    );
    if (scriptProfile === 'proxy62') {
      assert(
        reply.fuel.schedule === 'pigiron-script-work-62+consumer-invoke-1' &&
          JSON.stringify(
            reply.state.batches[0].map(record => record.payload),
          ) === '[[42],[43]]',
        'profile 62 did not observe live apply and stable callable classification after revocation',
      );
    }
    retired = await reopened.exportCheckpoint('retired');
    if (scriptProfile === 'proxy62') checkRevokedProxy(original, retired);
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
  return { browserExport, sqliteToBrowser: reply, retry };
}

try {
  assert(fixture.backend === 'sqlite', 'expected a native SQLite export');
  const original = decodeTransfer(
    /** @type {WireTransfer} */ (fixture.nativeExport),
  );
  assert(original.head.formatVersion === format, 'expected ingress format');
  if (scriptProfile === 'proxy62') checkLiveProxy(original);
  if (
    ![
      'large-byte-views',
      'named-async-functions',
      'array-reduction',
      'regexp-properties',
      'string-from-code-point',
      'array-string',
      'bigint-objects',
      'bigint-comparisons',
      'bigint-operators',
      'json',
      'object-descriptors',
      'proxy62',
    ].includes(scriptProfile) ||
    phase === 'consumer-seed'
  ) {
    await prepare(original);
  }
  let evidence = {};
  if (phase === 'consumer-abort') {
    evidence = { publicationAbort: await abortProxyPublication() };
  } else if (phase === 'transfer') {
    evidence = await transfer(original);
  }
  await fetch('/report', {
    method: 'POST',
    body: JSON.stringify({ ok: true, evidence }),
  });
} catch (error) {
  await fetch('/report', {
    method: 'POST',
    body: JSON.stringify({ ok: false, error: String(error) }),
  });
}
