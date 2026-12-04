// @ts-check

import { openIndexedStore } from './indexed-store.mjs';

const name = 'pigiron-indexed-store';
const vat = 'vat';

/** @import { Change, StoreRequest, TraceEvent } from './indexed-store.mjs' */

/** @type {TraceEvent[]} */
const trace = [];
/** @param {number} value */
const bytes = value => Uint8Array.of(value);
/** @type {[number, Uint8Array]} */
const point = [1, bytes(97)];
/** @type {[number, Uint8Array]} */
const other = [1, bytes(98)];
let id = 0;

/** @param {unknown} value */
const canonical = value =>
  JSON.stringify(value, (_, field) =>
    field && typeof field === 'object' && !Array.isArray(field)
      ? Object.fromEntries(
          Object.entries(field).sort(([left], [right]) =>
            left.localeCompare(right),
          ),
        )
      : field,
  );

/** @param {unknown} actual @param {unknown} expected */
const equal = (actual, expected) => {
  if (canonical(actual) !== canonical(expected)) {
    throw new Error(
      `Expected ${JSON.stringify(expected)}; received ${JSON.stringify(actual)}`,
    );
  }
};

/** @template T @typedef {T extends object ? Omit<T, 'id'> : never} NoId */

/** @param {Awaited<ReturnType<typeof openIndexedStore>>} store
 * @param {NoId<StoreRequest>} request
 */
const send = async (store, request) => {
  const correlation = ++id;
  const { id: echoed, ...reply } = await store.request({
    ...request,
    id: correlation,
  });
  equal(echoed, correlation);
  return reply;
};

/** @param {string | null} expected @param {string} revision @param {number} frontier */
const publication = (expected, revision, frontier) => ({
  op: /** @type {const} */ ('publish'),
  expected,
  next: {
    revision,
    frontier: String(frontier),
    formatVersion: '1',
    consumer: bytes(frontier),
  },
  changes: /** @type {Change[]} */ ([
    ['put', point, bytes(frontier)],
    ['put', other, bytes(frontier)],
  ]),
  outputs: [{ tag: 7, payload: bytes(frontier) }],
  retire: [],
});

/** @param {string} revision */
const committed = revision => ({
  status: 'committed',
  checkpoint: { revision, formatVersion: '1' },
});

const main = async () => {
  const phase = new URL(location.href).searchParams.get('phase');
  const options = {
    name,
    vat,
    trace: (/** @type {TraceEvent} */ event) => trace.push(event),
  };
  const writer = await openIndexedStore(options);
  const observer = await openIndexedStore(options);
  const open = /** @type {const} */ ({ op: 'open' });
  if (phase === 'before-submission') {
    equal(Object.isFrozen(writer.request), true);
    equal(await send(writer, open), { status: 'fresh' });
    equal(await send(writer, publication(null, 'r0', 0)), committed('r0'));
    const staged = publication('r0', 'unsubmitted', 1);
    equal(staged.changes.length, 2);
    // The caller retains the private delta in memory and never submits the publication.
    equal(await send(observer, { op: 'read', revision: 'r0', keys: [point] }), {
      status: 'read',
      records: [bytes(0)],
    });
    return;
  }
  if (phase === 'seed') {
    equal(await send(writer, open), {
      status: 'open',
      head: publication(null, 'r0', 0).next,
    });
    equal(
      await send(writer, {
        op: 'reconcile',
        expected: 'r0',
        attempt: 'unsubmitted',
        settled: true,
      }),
      { status: 'unpublished' },
    );
    let putSucceeded = false;
    const rollback = await openIndexedStore({
      ...options,
      testHooks: {
        afterPointPut: () => {
          putSucceeded = true;
          return true;
        },
      },
    });
    const oldView = send(observer, {
      op: 'read',
      revision: 'r0',
      keys: [point, other, point],
    });
    equal(await send(rollback, publication('r0', 'aborted', 1)), {
      status: 'failed',
    });
    equal(putSucceeded, true);
    equal(await oldView, {
      status: 'read',
      records: [bytes(0), bytes(0), bytes(0)],
    });
    equal(
      await send(observer, {
        op: 'batch',
        revision: 'r0',
        batchRevision: 'aborted',
      }),
      { status: 'absent' },
    );
    const loss = await openIndexedStore({
      ...options,
      testHooks: { loseCommitReply: true },
    });
    equal(await send(loss, publication('r0', 'r1', 1)), {
      status: 'indeterminate',
    });
    // The runner kills this Chrome process without closing these open connections.
    return;
  }
  if (phase === 'reopen') {
    const metadata = await openIndexedStore({
      ...options,
      vat: 'artifact-sizes',
    });
    const artifact = /** @type {[number, Uint8Array]} */ ([
      2,
      new Uint8Array(32),
    ]);
    const lookup = {
      op: /** @type {const} */ ('read'),
      revision: 'artifact',
      keys: [artifact],
      maxBytes: 8,
      lengthOnly: true,
    };
    equal(await send(metadata, { ...lookup, revision: null, keys: [point] }), {
      status: 'storage-error',
    });
    equal(await send(metadata, { ...lookup, revision: null }), {
      status: 'length',
      length: null,
    });
    equal(
      await send(metadata, {
        ...publication(null, 'artifact', 0),
        changes: [['put', artifact, new Uint8Array(8)]],
      }),
      committed('artifact'),
    );
    equal(await send(metadata, { ...lookup, keys: [point] }), {
      status: 'storage-error',
    });
    equal(
      await send(metadata, { ...lookup, lengthOnly: false, pointSize: true }),
      { status: 'unsupported-format' },
    );
    const lengthStart = trace.length;
    equal(await send(metadata, lookup), { status: 'length', length: 8 });
    equal(
      trace
        .slice(lengthStart)
        .filter(event => event.access === 'get' || event.access === 'get-key')
        .map(event => [event.access, event.store]),
      [
        ['get', 'heads'],
        ['get', 'pointSizes'],
        ['get-key', 'points'],
      ],
    );
    equal(await send(metadata, { ...lookup, maxBytes: 7 }), {
      status: 'corrupt',
    });
    equal(await send(metadata, { ...lookup, revision: 'older' }), {
      status: 'stale',
    });
    const missing = /** @type {[number, Uint8Array]} */ ([
      2,
      new Uint8Array(32).fill(1),
    ]);
    equal(await send(metadata, { ...lookup, keys: [missing] }), {
      status: 'length',
      length: null,
    });
    metadata.close();

    const probes = await openIndexedStore({ ...options, vat: 'point-probes' });
    try {
      const body = new Uint8Array(1024 * 1024);
      const byteOffset = body.length - 1;
      body[byteOffset] = 42;
      const seed = publication(null, 'initial', 1);
      const next = { ...seed.next, formatVersion: '50' };
      equal(
        await send(probes, { ...seed, next, changes: [['put', point, body]] }),
        {
          status: 'committed',
          checkpoint: { revision: 'initial', formatVersion: '50' },
        },
      );
      const read = {
        ...lookup,
        revision: 'initial',
        keys: [point],
        lengthOnly: false,
        pointSize: true,
        maxBytes: body.length,
      };
      const start = trace.length;
      equal(await send(probes, read), {
        status: 'length',
        length: body.length,
      });
      equal(await send(probes, { ...read, pointSize: false, byteOffset }), {
        status: 'read',
        records: [bytes(42)],
      });
      equal(
        trace
          .slice(start)
          .filter(
            event => event.access === 'result' && event.store === 'points',
          )
          .map(event => event.bytes),
        [1],
      );
      equal(
        await send(probes, {
          ...read,
          revision: 'older',
          pointSize: false,
          byteOffset,
        }),
        { status: 'stale' },
      );
      const tooShort = { ...read, maxBytes: body.length - 1 };
      equal(await send(probes, tooShort), { status: 'corrupt' });
    } finally {
      probes.close();
    }
    equal(await send(observer, open), {
      status: 'open',
      head: publication('r0', 'r1', 1).next,
    });
    equal(
      await send(writer, {
        op: 'reconcile',
        expected: 'r0',
        attempt: 'r1',
        settled: true,
      }),
      committed('r1'),
    );
    equal(
      await send(writer, {
        op: 'reconcile',
        expected: 'r0',
        attempt: 'r1',
        settled: false,
      }),
      { status: 'unresolved' },
    );
    const lookupStart = trace.length;
    equal(await send(observer, { op: 'read', revision: 'r1', keys: [point] }), {
      status: 'read',
      records: [bytes(1)],
    });
    equal(
      trace
        .slice(lookupStart)
        .filter(event => event.access === 'get')
        .map(event => event.store),
      ['heads', 'points'],
    );
    const oversizedStart = trace.length;
    equal(
      await send(observer, {
        op: 'read',
        revision: 'r1',
        keys: [point],
        maxBytes: 0,
      }),
      { status: 'corrupt' },
    );
    equal(
      trace
        .slice(oversizedStart)
        .filter(event => event.access === 'get')
        .map(event => event.store),
      ['heads', 'pointSizes'],
    );
    equal(
      await send(observer, {
        op: 'read',
        revision: 'r1',
        keys: [point],
        maxBytes: 1,
      }),
      { status: 'read', records: [bytes(1)] },
    );
    equal(
      await send(observer, {
        op: 'read',
        revision: 'r0',
        keys: [point, other],
      }),
      { status: 'stale' },
    );
    equal(
      await send(observer, {
        op: 'batch',
        revision: 'r1',
        batchRevision: 'r0',
      }),
      {
        status: 'batch',
        records: [{ id: ['r0', 0], tag: 7, payload: bytes(0) }],
      },
    );

    /** @type {() => void} */
    let settle = () => {
      throw new Error('Missing settlement resolver');
    };
    const settlement = new Promise(resolve => {
      settle = () => resolve(undefined);
    });
    const pending = await openIndexedStore({
      ...options,
      trace: event => {
        options.trace(event);
        if (event.op === 'publish' && event.access === 'complete') settle();
      },
      testHooks: { reportPendingPublication: true },
    });
    equal(await send(pending, publication('r1', 'r2', 2)), {
      status: 'indeterminate',
    });
    equal(
      await send(pending, {
        op: 'reconcile',
        expected: 'r1',
        attempt: 'r2',
        settled: true,
      }),
      { status: 'unresolved' },
    );
    await settlement;
    equal(
      await send(pending, {
        op: 'reconcile',
        expected: 'r1',
        attempt: 'r2',
        settled: true,
      }),
      committed('r2'),
    );
    pending.close();

    const simultaneous = await Promise.all([
      send(writer, { ...publication('r2', 'r3', 3), retire: ['r0'] }),
      send(observer, publication('r2', 'stale-writer', 4)),
    ]);
    equal(simultaneous, [committed('r3'), { status: 'conflict' }]);
    equal(
      await send(writer, { op: 'batch', revision: 'r3', batchRevision: 'r0' }),
      { status: 'absent' },
    );
    equal(
      await send(writer, { op: 'batch', revision: 'r3', batchRevision: 'r1' }),
      {
        status: 'batch',
        records: [{ id: ['r1', 0], tag: 7, payload: bytes(1) }],
      },
    );
    equal(await send(writer, publication('r3', 'r0', 4)), { status: 'failed' });
    writer.close();
    observer.close();
    const reopened = await openIndexedStore(options);
    equal(await send(reopened, open), {
      status: 'open',
      head: publication('r2', 'r3', 3).next,
    });
    const image = await reopened.exportCheckpoint('r3');
    const target = await openIndexedStore({
      ...options,
      name: `${name}-transfer`,
    });
    equal(
      await target.importCheckpoint(
        { ...image, points: [...image.points, image.points[0]] },
        () => true,
      ),
      { status: 'failed' },
    );
    equal(await target.importCheckpoint(image, () => false), {
      status: 'failed',
    });
    equal(await send(target, open), { status: 'fresh' });
    const enrolledVat = '50'.repeat(32);
    const unconfigured = await openIndexedStore({
      ...options,
      name: `${name}-typed-transfer-unconfigured`,
      vat: enrolledVat,
    });
    try {
      for (const formatVersion of [
        '50',
        '50+consumer-invoke-1',
        '52',
        '52+consumer-invoke-1',
        '53',
        '53+consumer-invoke-1',
        '54',
        '54+consumer-invoke-1',
        '55',
        '55+consumer-invoke-1',
        '56',
        '56+consumer-invoke-1',
        '62',
        '62+consumer-invoke-1',
      ]) {
        const relabeled = {
          ...image,
          lineage: enrolledVat,
          head: { ...image.head, formatVersion },
          history: image.history.map(entry => ({
            ...entry,
            head: { ...entry.head, formatVersion },
          })),
        };
        let authorized = false;
        equal(
          await unconfigured.importCheckpoint(relabeled, () => {
            authorized = true;
            return true;
          }),
          { status: 'failed' },
        );
        equal(authorized, false);
        equal(await send(unconfigured, open), { status: 'fresh' });
      }
    } finally {
      unconfigured.close();
    }
    // This is an isolated copy with no real dispatch.
    reopened.close();
    equal(await target.importCheckpoint(image, () => true), committed('r3'));
    equal(await send(target, open), { status: 'open', head: image.head });
    equal(
      await send(target, {
        op: 'read',
        revision: 'r3',
        keys: [point],
        maxBytes: 1,
      }),
      { status: 'read', records: [bytes(3)] },
    );
    equal(
      await send(target, { op: 'batch', revision: 'r3', batchRevision: 'r1' }),
      {
        status: 'batch',
        records: [{ id: ['r1', 0], tag: 7, payload: bytes(1) }],
      },
    );
    equal(await send(target, publication('r3', 'r0', 4)), { status: 'failed' });
    target.close();
    return;
  }
  throw new Error('Unknown test phase');
};

try {
  await main();
  await fetch('/report', {
    method: 'POST',
    body: JSON.stringify({ ok: true, trace }),
  });
} catch (error) {
  await fetch('/report', {
    method: 'POST',
    body: JSON.stringify({ ok: false, error: String(error), trace }),
  });
}
