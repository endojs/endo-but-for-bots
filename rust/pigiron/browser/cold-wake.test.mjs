// @ts-check

import { openIndexedStore } from './indexed-store.mjs';
import { runVm } from './vm-worker.mjs';

/** @import { StoreRequest, TraceEvent } from './indexed-store.mjs' */

const params = new URL(location.href).searchParams;
const phase = params.get('phase');
const size = Number(params.get('size'));
const name = `pigiron-cold-wake-${size}`;
const vat = 'await';
const batchSize = 2048;

// Heap record registry: space 1, tag 01 followed by the big-endian ObjectId,
// with the one-byte kind 01 for a plain object. End both ranges at the
// same allocated identity so wake allocates the same subsequent identities.
const highWater = 0x10000000 + 1_000_000 - 1;
const first = highWater - size + 1;
const allocationKey = new TextEncoder().encode('object');
const objectValue = Uint8Array.of(1);
/** @param {number} index */
const heapKey = index => [
  vat,
  1,
  '01' + (first + index).toString(16).padStart(16, '0'),
];
/** @param {unknown} key */
const isUnrelated = key =>
  Array.isArray(key) &&
  key.length === 3 &&
  key[0] === vat &&
  key[1] === 1 &&
  typeof key[2] === 'string' &&
  key[2] >= heapKey(0)[2] &&
  key[2] <= heapKey(size - 1)[2];
const blobKey = [vat, 1, 'monolithic-control'];
/** @param {IDBTransaction} tx */
const done = tx =>
  new Promise((resolve, reject) => {
    tx.oncomplete = resolve;
    tx.onabort = () =>
      reject(tx.error ?? Error('IndexedDB transaction aborted'));
  });
/** @template T @param {IDBRequest<T>} request @returns {Promise<T>} */
const value = request =>
  new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
const reopen = () => value(indexedDB.open(name, 1));

const makeCounters = (keepEvents = false) => {
  const totals = {
    requests: 0,
    enumerationRequests: 0,
    unrelatedRecords: 0,
    unrelatedBytesReturned: 0,
    unrelatedBytesCopied: 0,
    unrelatedRecordsDecoded: 0,
    peakUnrelatedReturnBytes: 0,
  };
  /** @type {{op: string, store: string, key: IDBValidKey | undefined}[]} */
  const events = [];
  /**
   * @param {string} op
   * @param {string} store
   * @param {IDBValidKey | IDBKeyRange | undefined} key
   * @param {boolean} bulk
   */
  const observe = (op, store, key, bulk, count = 0, bytes = 0) => {
    totals.requests += 1;
    totals.enumerationRequests += Number(bulk);
    totals.unrelatedRecords += count;
    totals.unrelatedBytesReturned += bytes;
    totals.peakUnrelatedReturnBytes = Math.max(
      totals.peakUnrelatedReturnBytes,
      bytes,
    );
    if (keepEvents) {
      events.push({
        op,
        store,
        key: key instanceof IDBKeyRange ? 'range' : key,
      });
    }
  };
  return { totals, events, observe };
};

/** @param {ReturnType<typeof makeCounters>} monitor */
const assertPointWake = ({ totals }) => {
  if (totals.enumerationRequests) throw Error('enumeration');
  if (totals.peakUnrelatedReturnBytes > objectValue.byteLength)
    throw Error('monolithic return');
  if (totals.unrelatedRecords || totals.unrelatedBytesReturned)
    throw Error('unrelated point traffic');
};

/** @param {WebAssembly.Module} module */
const seed = async module => {
  const store = await openIndexedStore({ name, vat });
  const db = await reopen();
  try {
    for (let start = 0; start < size; start += batchSize) {
      const tx = db.transaction(['points', 'pointSizes'], 'readwrite', {
        durability: 'strict',
      });
      const complete = done(tx);
      const points = tx.objectStore('points');
      const sizes = tx.objectStore('pointSizes');
      for (let i = start; i < Math.min(size, start + batchSize); i += 1) {
        const key = heapKey(i);
        points.add(objectValue, key);
        sizes.add(objectValue.byteLength, key);
      }
      await complete;
    }
    // Independently confirm committed cardinality in both record groups.
    const bounds = IDBKeyRange.bound(heapKey(0), heapKey(size - 1));
    const count = db.transaction(['points', 'pointSizes']);
    const physicalCounts = await Promise.all(
      ['points', 'pointSizes'].map(group =>
        value(count.objectStore(group).count(bounds)),
      ),
    );
    if (physicalCounts.some(total => total !== size))
      throw Error(`Incorrect seed count: ${physicalCounts}`);

    const result = await runVm(
      module,
      {
        ...store,
        async request(request) {
          if (request.op === 'publish') {
            const allocator = request.changes.find(
              ([, [space, key]]) =>
                space === 4 &&
                key.length === allocationKey.length &&
                key.every((byte, i) => byte === allocationKey[i]),
            );
            if (
              allocator?.[0] !== 'put' ||
              new DataView(
                allocator[2].buffer,
                allocator[2].byteOffset,
                allocator[2].byteLength,
              ).getBigUint64(0) >= BigInt(first)
            ) {
              throw Error(
                'Seed fixture did not allocate below the reserved IDs',
              );
            }
            const reserved = new Uint8Array(8);
            new DataView(reserved.buffer).setBigUint64(0, BigInt(highWater));
            allocator[2] = reserved;
          }
          return store.request(request);
        },
      },
      { command: 'seed' },
    );
    if (result.state.revision !== 'pending')
      throw Error('No pending checkpoint');
    return { physicalCounts, result };
  } finally {
    db.close();
    store.close();
  }
};

// Cross-check the adapter's semantic trace against the actual object-store API.
// Keep the wrappers installed until the store is closed. Cursor, range and bulk
// operations are classified separately from repeated exact point calls.
/** @param {WebAssembly.Module} module */
const traceWake = async module => {
  const monitor = makeCounters(true);
  // Web IDL methods are wrapped by name to keep the audit independent of the adapter.
  const prototype = /** @type {Record<string, Function | undefined>} */ (
    /** @type {unknown} */ (IDBObjectStore.prototype)
  );
  /** @type {Map<string, Function>} */
  const originals = new Map();
  /** @type {Set<Promise<unknown>>} */
  const transactions = new Set();
  const originalTransaction = IDBDatabase.prototype.transaction;
  IDBDatabase.prototype.transaction = function (
    /** @type {Parameters<IDBDatabase['transaction']>} */ ...args
  ) {
    const tx = Reflect.apply(originalTransaction, this, args);
    const finished = new Promise(resolve => {
      tx.addEventListener('complete', resolve, { once: true });
      tx.addEventListener('abort', resolve, { once: true });
    });
    transactions.add(finished);
    finished.then(() => transactions.delete(finished));
    return tx;
  };
  const originalSlice = Uint8Array.prototype.slice;
  let explicitCopyBytes = 0;
  /** @type {Uint8Array['slice']} */
  Uint8Array.prototype.slice = function (...args) {
    const copy = Reflect.apply(originalSlice, this, args);
    explicitCopyBytes += copy.byteLength;
    return copy;
  };
  const physicalOperations = [
    'get',
    'getKey',
    'getAll',
    'getAllKeys',
    'getAllRecords',
    'count',
    'openCursor',
    'openKeyCursor',
    'put',
    'add',
    'delete',
    'clear',
  ];
  for (const op of physicalOperations) {
    const original = prototype[op];
    if (typeof original !== 'function') continue;
    originals.set(op, original);
    /** @this {IDBObjectStore} */
    prototype[op] = function (/** @type {...any} */ ...args) {
      const key = op === 'put' || op === 'add' ? args[1] : args[0];
      const bulk =
        key instanceof IDBKeyRange ||
        !['get', 'getKey', 'put', 'add', 'delete'].includes(op);
      monitor.observe(
        op,
        this.name,
        key,
        bulk,
        Number(
          isUnrelated(key) || (Array.isArray(key) && key[2] === blobKey[2]),
        ),
      );
      assertPointWake(monitor);
      return Reflect.apply(original, this, args);
    };
  }

  /** @type {{phase: string, event: TraceEvent}[]} */
  const physical = [];
  /** @type {{phase: string, direction: string, bytes: number, op?: string}[]} */
  const transport = [];
  /**
   * @type {{phase: string, request: StoreRequest, status: string, recordEnvelopes: number,
   *   bytesReturned: number, adapterExplicitCopyBytes: number}[]}
   */
  const logical = [];
  const pending = new Set();
  /** @type {Awaited<ReturnType<typeof openIndexedStore>> | undefined} */
  let store;
  let stage = 'open';
  try {
    store = await openIndexedStore({
      name,
      vat,
      trace: event => physical.push({ phase: stage, event }),
    });
    const port = store;
    const result = await runVm(
      module,
      {
        ...port,
        request(request) {
          const operation = port.request(request);
          pending.add(operation);
          operation.then(() => pending.delete(operation));
          return operation;
        },
      },
      { command: 'resume' },
      {
        observe(event) {
          if (event.direction === 'request' && event.op === 'publish')
            stage = 'publish';
          transport.push({ phase: stage, ...event });
          if (event.direction === 'response' && stage === 'open')
            stage = 'execute';
          if (event.direction === 'response' && stage === 'publish')
            stage = 'output';
        },
        async beforeReply(request, response) {
          // Keep ordered request fields and a count of decoded response records.
          // The adapter validates Uint8Array envelopes and leaves payloads opaque.
          const records =
            response.status === 'read'
              ? response.records.filter(record => record !== null)
              : response.status === 'batch'
                ? response.records.map(({ payload }) => payload)
                : response.status === 'open'
                  ? [response.head.consumer]
                  : [];
          if (request.op === 'publish' && response.status !== 'committed')
            throw Error('Delivery did not commit');
          logical.push({
            phase: stage,
            request,
            status: response.status,
            recordEnvelopes: records.length,
            bytesReturned: records.reduce(
              (sum, bytes) => sum + bytes.byteLength,
              0,
            ),
            adapterExplicitCopyBytes:
              request.op === 'publish'
                ? request.next.consumer.length +
                  request.outputs.reduce(
                    (size, { payload }) => size + payload.length,
                    0,
                  ) +
                  request.changes.reduce(
                    (size, change) => size + (change[2]?.length ?? 0),
                    0,
                  )
                : 0,
          });
        },
      },
    );
    stage = 'deferred';
    // The adapter completes requests on transaction completion and schedules
    // no timer or worker. Drain tracked promises/transactions and a task turn.
    await Promise.all([...pending, ...transactions]);
    await new Promise(resolve => setTimeout(resolve, 0));
    if (pending.size || transactions.size)
      throw Error('Outstanding work after wake');
    const requestEvents = physical
      .filter(({ event }) =>
        ['get', 'get-key', 'put', 'add', 'delete'].includes(event.access),
      )
      .map(({ event }) => ({
        op: event.access === 'get-key' ? 'getKey' : event.access,
        store: event.store,
        key: event.key,
      }));
    if (JSON.stringify(requestEvents) !== JSON.stringify(monitor.events))
      throw Error(
        'An IndexedDB request escaped the semantic trace or ran after wake',
      );
    assertPointWake(monitor);
    if (
      explicitCopyBytes !==
      logical.reduce(
        (size, record) => size + record.adapterExplicitCopyBytes,
        0,
      )
    ) {
      throw Error('A byte-array slice escaped the adapter copy accounting');
    }
    return {
      result,
      logical,
      transport,
      physical,
      monitored: monitor.totals,
      explicitCopyBytes,
    };
  } finally {
    store?.close();
    for (const [op, original] of originals) prototype[op] = original;
    IDBDatabase.prototype.transaction = originalTransaction;
    Uint8Array.prototype.slice = originalSlice;
  }
};

const controls = async () => {
  const db = await reopen();
  try {
    // A separate process runs the controls so they cannot prime wake caches.
    const blob = new Uint8Array(size).fill(objectValue[0]);
    const setup = db.transaction('points', 'readwrite');
    const committed = done(setup);
    setup.objectStore('points').add(blob, blobKey);
    await committed;

    /** @type {Record<string, unknown>} */
    const reports = {};
    const strategies = /** @type {const} */ ([
      'enumerate',
      'monolithic',
      'pointLoop',
    ]);
    for (const strategy of strategies) {
      const monitor = makeCounters();
      if (strategy === 'monolithic') {
        const record = await value(
          db.transaction('points').objectStore('points').get(blobKey),
        );
        monitor.observe(
          'get',
          'points',
          blobKey,
          false,
          size,
          record.byteLength,
        );
        const expanded = record.slice();
        monitor.totals.unrelatedBytesCopied += expanded.byteLength;
        for (const part of expanded) {
          if (part !== objectValue[0])
            throw Error('Invalid monolithic control data');
          monitor.totals.unrelatedRecordsDecoded += 1;
        }
      } else {
        for (let start = 0; start < size; start += batchSize) {
          const end = Math.min(size, start + batchSize);
          const points = db.transaction('points').objectStore('points');
          /** @param {Uint8Array[]} records @param {boolean} bulk */
          const retain = (records, bulk) => {
            monitor.observe(
              bulk ? 'getAll' : 'get',
              'points',
              undefined,
              bulk,
              records.length,
              records.reduce((sum, record) => sum + record.byteLength, 0),
            );
            for (const record of records) {
              if (record.length !== 1 || record[0] !== objectValue[0])
                throw Error(`Invalid ${strategy} control point`);
              monitor.totals.unrelatedRecordsDecoded += 1;
            }
          };
          if (strategy === 'enumerate') {
            const range = IDBKeyRange.bound(heapKey(start), heapKey(end - 1));
            retain(await value(points.getAll(range)), true);
          } else {
            await Promise.all(
              Array.from({ length: end - start }, (_, i) =>
                value(points.get(heapKey(start + i))).then(record =>
                  retain([record], false),
                ),
              ),
            );
          }
        }
      }
      if (
        monitor.totals.unrelatedBytesReturned !== size ||
        monitor.totals.unrelatedRecordsDecoded !== size
      )
        throw Error(`Incomplete ${strategy} negative control`);
      let reason;
      try {
        assertPointWake(monitor);
      } catch (error) {
        reason = /** @type {Error} */ (error).message;
      }
      if (
        reason !==
        {
          enumerate: 'enumeration',
          monolithic: 'monolithic return',
          pointLoop: 'unrelated point traffic',
        }[strategy]
      ) {
        throw Error(`Failed to detect ${strategy} negative control`);
      }
      reports[strategy] = { ...monitor.totals, reason };
    }
    return reports;
  } finally {
    db.close();
  }
};

/** @param {unknown} result */
const report = result =>
  fetch('/report', {
    method: 'POST',
    body: JSON.stringify(result, (_, field) =>
      field instanceof Uint8Array ? Array.from(field) : field,
    ),
  });

try {
  let evidence;
  if (phase === 'controls') {
    evidence = await controls();
  } else {
    const module = await WebAssembly.compileStreaming(
      fetch('/pigiron-browser.wasm'),
    );
    evidence = await (phase === 'seed' ? seed(module) : traceWake(module));
  }
  await report({ ok: true, evidence });
} catch (error) {
  await report({ ok: false, error: /** @type {Error} */ (error).stack });
}
