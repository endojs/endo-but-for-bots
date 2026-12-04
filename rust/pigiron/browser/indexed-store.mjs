// @ts-check

import harden from '../../../packages/harden/index.js';

/** @typedef {{revision: string, formatVersion: string}} Checkpoint */
/** @typedef {Checkpoint & {frontier: string, consumer: Uint8Array}} Head */
/** @typedef {[space: number, key: Uint8Array]} PointKey */
/** @typedef {['put', PointKey, Uint8Array] | ['delete', PointKey]} Change */
/** @typedef {{tag: number, payload: Uint8Array}} Output */
/** @typedef {Output & {id: [revision: string, ordinal: number]}} OutboundRecord */
/** @typedef {{head: Head, parent: string | null}} HistoryEntry */
/**
 * @typedef {{lineage: string, head: Head, points: [PointKey, Uint8Array][],
 *   history: HistoryEntry[], batches: [string, Output[]][]}} Transfer
 */
/** @typedef {string | number} RequestId */
/**
 * @typedef {{id: RequestId} & (
 *   {op: 'open'} |
 *   {op: 'read', revision: string | null, keys: PointKey[], maxBytes?: number,
 *     lengthOnly?: boolean, pointSize?: boolean, byteOffset?: number} |
 *   {op: 'batch', revision: string, batchRevision: string} |
 *   {op: 'publish', expected: string | null, next: Head, changes: Change[],
 *     outputs: Output[], retire: string[]} |
 *   {op: 'reconcile', expected: string | null, attempt: string, settled: boolean}
 * )} StoreRequest
 */
/**
 * @typedef {{status: 'open', head: Head} |
 *   {status: 'read', records: (Uint8Array | null)[]} |
 *   {status: 'length', length: number | null} |
 *   {status: 'batch', records: OutboundRecord[]} |
 *   {status: 'committed', checkpoint: Checkpoint} |
 *   {status: 'fresh' | 'stale' | 'absent' | 'corrupt' | 'unsupported-format' |
 *     'storage-error' | 'contention' | 'conflict' | 'failed' | 'indeterminate' |
 *     'unpublished' | 'unresolved'}} Outcome
 */
/**
 * @typedef {{op: 'open' | 'read' | 'batch' | 'publish' | 'reconcile' | 'export' | 'import',
 *   access: 'get' | 'get-key' | 'result' | 'enumerate' | 'put' | 'add' | 'delete' | 'transaction' | 'complete' | 'abort',
 *   store?: string, key?: IDBValidKey, bytes?: number, durability?: 'strict'}} TraceEvent
 */
/**
 * @typedef {{name: string, vat: string, indexedDB?: IDBFactory,
 *   trace?: (event: TraceEvent) => void,
 *   consumerTransferValidator?: WebAssembly.Module,
 *   testHooks?: {afterPointPut?: () => boolean, loseCommitReply?: boolean,
 *     reportPendingPublication?: boolean}}} Options
 */

const stores = harden(['heads', 'points', 'pointSizes', 'history', 'batches']);

/** @param {Uint8Array} bytes */
const hex = bytes =>
  Array.from(bytes, byte => byte.toString(16).padStart(2, '0')).join('');

/** @param {unknown} value @returns {value is string} */
const revision = value => typeof value === 'string' && value.length > 0;

/** @param {unknown} value @returns {value is string} */
const frontier = value =>
  typeof value === 'string' && /^(0|[1-9][0-9]*)$/.test(value);

/** @param {string} value */
const isConsumerFormat = value =>
  value === '21+consumer-invoke-1' ||
  value === '22+consumer-invoke-1' ||
  value === '23+consumer-invoke-1' ||
  value === '24+consumer-invoke-1' ||
  value === '25+consumer-invoke-1' ||
  value === '26+consumer-invoke-1' ||
  value === '27+consumer-invoke-1' ||
  value === '28+consumer-invoke-1' ||
  value === '29+consumer-invoke-1' ||
  value === '30+consumer-invoke-1' ||
  value === '31+consumer-invoke-1' ||
  value === '32+consumer-invoke-1' ||
  value === '33+consumer-invoke-1' ||
  value === '34+consumer-invoke-1' ||
  value === '35+consumer-invoke-1' ||
  value === '36+consumer-invoke-1' ||
  value === '37+consumer-invoke-1' ||
  value === '38+consumer-invoke-1' ||
  value === '39+consumer-invoke-1' ||
  value === '40+consumer-invoke-1' ||
  value === '41+consumer-invoke-1' ||
  value === '42+consumer-invoke-1' ||
  value === '43+consumer-invoke-1' ||
  value === '50+consumer-invoke-1' ||
  value === '52+consumer-invoke-1' ||
  value === '53+consumer-invoke-1' ||
  value === '54+consumer-invoke-1' ||
  value === '55+consumer-invoke-1' ||
  value === '56+consumer-invoke-1' ||
  value === '57+consumer-invoke-1' ||
  value === '58+consumer-invoke-1' ||
  value === '59+consumer-invoke-1' ||
  value === '60+consumer-invoke-1' ||
  value === '61+consumer-invoke-1' ||
  value === '62+consumer-invoke-1';
const consumerPrefix = new TextEncoder().encode('consumer-invoke-1/');

/** @param {string} value */
const canonicalConsumerLineage = value =>
  value.length === 64 && /^[0-9a-f]+$/.test(value);

/** @param {string} value */
const supported = value =>
  value === '1' ||
  value === '2' ||
  value === '3' ||
  value === '4' ||
  value === '5' ||
  value === '6' ||
  value === '7' ||
  value === '8' ||
  value === '9' ||
  value === '10' ||
  value === '11' ||
  value === '12' ||
  value === '13' ||
  value === '14' ||
  value === '15' ||
  value === '16' ||
  value === '17' ||
  value === '18' ||
  value === '19' ||
  value === '20' ||
  value === '21' ||
  value === '22' ||
  value === '23' ||
  value === '24' ||
  value === '25' ||
  value === '26' ||
  value === '27' ||
  value === '28' ||
  value === '29' ||
  value === '30' ||
  value === '31' ||
  value === '32' ||
  value === '33' ||
  value === '34' ||
  value === '35' ||
  value === '36' ||
  value === '37' ||
  value === '38' ||
  value === '39' ||
  value === '40' ||
  value === '41' ||
  value === '42' ||
  value === '43' ||
  value === '50' ||
  value === '52' ||
  value === '53' ||
  value === '54' ||
  value === '55' ||
  value === '56' ||
  value === '57' ||
  value === '58' ||
  value === '59' ||
  value === '60' ||
  value === '61' ||
  value === '62' ||
  isConsumerFormat(value);

/** @param {string} format */
const usesBlobPoints = format =>
  format === '50' ||
  format === '50+consumer-invoke-1' ||
  format === '52' ||
  format === '52+consumer-invoke-1' ||
  format === '53' ||
  format === '53+consumer-invoke-1' ||
  format === '54' ||
  format === '54+consumer-invoke-1' ||
  format === '55' ||
  format === '55+consumer-invoke-1' ||
  format === '56' ||
  format === '56+consumer-invoke-1' ||
  format === '57' ||
  format === '57+consumer-invoke-1' ||
  format === '58' ||
  format === '58+consumer-invoke-1' ||
  format === '59' ||
  format === '59+consumer-invoke-1' ||
  format === '60' ||
  format === '60+consumer-invoke-1' ||
  format === '61' ||
  format === '61+consumer-invoke-1' ||
  format === '62' ||
  format === '62+consumer-invoke-1';

/** @param {string} format */
const requiresTransferValidation = format =>
  usesBlobPoints(format) || isConsumerFormat(format);

/** @param {unknown} value @returns {value is Head} */
const isHead = value =>
  !!value &&
  typeof value === 'object' &&
  'revision' in value &&
  revision(value.revision) &&
  'formatVersion' in value &&
  revision(value.formatVersion) &&
  'frontier' in value &&
  frontier(value.frontier) &&
  'consumer' in value &&
  value.consumer instanceof Uint8Array;

/** @param {unknown} value @returns {value is Output} */
const isOutput = value =>
  !!value &&
  typeof value === 'object' &&
  'tag' in value &&
  typeof value.tag === 'number' &&
  Number.isInteger(value.tag) &&
  value.tag >= 0 &&
  value.tag <= 0xffffffff &&
  'payload' in value &&
  value.payload instanceof Uint8Array;

/** @param {unknown} value @returns {value is PointKey} */
const isKey = value =>
  Array.isArray(value) &&
  value.length === 2 &&
  Number.isInteger(value[0]) &&
  value[0] >= 0 &&
  value[0] <= 4 &&
  value[1] instanceof Uint8Array;

/** @param {Head} head @returns {Outcome} */
const committed = ({ revision: marker, formatVersion }) => ({
  status: 'committed',
  checkpoint: { revision: marker, formatVersion },
});

/**
 * Trusted browser storage port. The execution driver owns its private delta and recovery policy.
 * Request IDs are echoed to the caller for correlation. Uint8Array values are copied by
 * IndexedDB structured cloning or during request capture and are never shared with the guest.
 * A null revision refers to a fresh store. Committed snapshots use an opaque revision string.
 * Reconciliation requires explicit settlement from the exclusive driver and also checks for
 * local publication still in flight. A caller can retire older batches in the publishing
 * transaction after recording their disposition in its consumer metadata.
 *
 * @param {Options} options
 */
export async function openIndexedStore({
  name,
  vat,
  indexedDB = globalThis.indexedDB,
  trace: observe,
  consumerTransferValidator,
  testHooks,
}) {
  if (!revision(vat)) throw new TypeError('Expected a nonempty vat key');
  /** @type {IDBDatabase} */
  const db = await new Promise((resolve, reject) => {
    let blocked = false;
    const open = indexedDB.open(name, 1);
    open.onupgradeneeded = () => {
      for (const store of stores) open.result.createObjectStore(store);
    };
    open.onsuccess = () => {
      if (blocked) open.result.close();
      else resolve(open.result);
    };
    open.onerror = () => reject(open.error);
    open.onblocked = () => {
      blocked = true;
      reject(new Error('IndexedDB database upgrade is blocked'));
    };
  });
  db.onversionchange = () => db.close();
  /** @type {Set<string>} */
  const pending = new Set();

  /** @param {TraceEvent} event */
  const trace = event => {
    if (observe) observe(structuredClone(event));
  };

  /** @param {PointKey} key @returns {IDBValidKey} */
  const point = ([space, key]) => [vat, space, hex(key)];

  /**
   * @param {TraceEvent['op']} op
   * @param {string[]} scope
   * @param {string | null} attempt
   * @param {(tx: IDBTransaction, setOutcome: (outcome: Outcome) => void) => void} start
   * @returns {Promise<Outcome>}
   */
  const transact = (op, scope, attempt, start) =>
    new Promise(resolve => {
      const write = attempt !== null;
      if (write && pending.has(attempt)) {
        resolve({ status: 'indeterminate' });
        return;
      }
      /** @type {Outcome} */
      let outcome = { status: write ? 'indeterminate' : 'storage-error' };
      /** @type {IDBTransaction} */
      let tx;
      try {
        tx = write
          ? db.transaction(scope, 'readwrite', { durability: 'strict' })
          : db.transaction(scope);
      } catch {
        resolve({ status: write ? 'failed' : 'storage-error' });
        return;
      }
      if (write) pending.add(attempt);
      tx.oncomplete = () => {
        if (write) pending.delete(attempt);
        resolve(
          op === 'publish' &&
            outcome.status === 'committed' &&
            testHooks?.loseCommitReply
            ? { status: 'indeterminate' }
            : outcome,
        );
        trace({ op, access: 'complete' });
      };
      tx.onabort = () => {
        if (write) pending.delete(attempt);
        resolve({ status: write ? 'failed' : 'storage-error' });
        trace({ op, access: 'abort' });
      };
      try {
        if (write) trace({ op, access: 'transaction', durability: 'strict' });
        start(tx, result => {
          outcome = result;
        });
      } catch {
        tx.abort();
      }
      if (op === 'publish' && testHooks?.reportPendingPublication)
        resolve({ status: 'indeterminate' });
    });

  /**
   * @param {IDBTransaction} tx
   * @param {TraceEvent['op']} op
   * @param {(head: Head | null) => void} use
   * @param {(outcome: Outcome) => void} fail
   */
  const withHead = (tx, op, use, fail) => {
    trace({ op, access: 'get', store: 'heads', key: vat });
    const get = tx.objectStore('heads').get(vat);
    get.onsuccess = () => {
      const head = get.result;
      trace({
        op,
        access: 'result',
        store: 'heads',
        key: vat,
        bytes: isHead(head) ? head.consumer.byteLength : 0,
      });
      if (head === undefined) use(null);
      else if (!isHead(head)) fail({ status: 'corrupt' });
      else if (!supported(head.formatVersion))
        fail({ status: 'unsupported-format' });
      else if (
        isConsumerFormat(head.formatVersion) &&
        !canonicalConsumerLineage(vat)
      )
        fail({ status: 'corrupt' });
      else use(head);
    };
  };

  /** @param {Extract<StoreRequest, {op: 'publish'}>} message @returns {Promise<Outcome>} */
  const publish = message => {
    const { expected, next, retire } = message;
    if (
      !isHead(next) ||
      !supported(next.formatVersion) ||
      (isConsumerFormat(next.formatVersion) &&
        !canonicalConsumerLineage(vat)) ||
      pending.has(next.revision) ||
      (expected !== null && !revision(expected)) ||
      retire.some(id => !revision(id) || id === next.revision) ||
      !message.outputs.every(isOutput)
    )
      return Promise.resolve({ status: 'failed' });
    const changes = message.changes.map(change => {
      if (!isKey(change[1])) throw new TypeError('Invalid point key');
      if (change[0] === 'delete')
        return { key: point(change[1]), record: null };
      if (change[0] !== 'put' || !(change[2] instanceof Uint8Array))
        throw new TypeError('Invalid point change');
      return { key: point(change[1]), record: change[2].slice() };
    });
    const head = {
      revision: next.revision,
      formatVersion: next.formatVersion,
      frontier: next.frontier,
      consumer: next.consumer.slice(),
    };
    const retirements = retire.slice();
    const outputs = message.outputs.map(({ tag, payload }) => ({
      tag,
      payload: payload.slice(),
    }));
    return transact('publish', [...stores], head.revision, (tx, setOutcome) => {
      withHead(
        tx,
        'publish',
        parent => {
          if ((parent?.revision ?? null) !== expected) {
            setOutcome({ status: 'conflict' });
            return;
          }
          if (
            parent &&
            (parent.formatVersion !== head.formatVersion ||
              BigInt(head.frontier) < BigInt(parent.frontier))
          ) {
            setOutcome({ status: 'failed' });
            return;
          }
          // Add, rather than put, keeps every publication marker unique for this lineage.
          const marker = [vat, head.revision];
          trace({
            op: 'publish',
            access: 'add',
            store: 'history',
            key: marker,
            bytes: head.consumer.byteLength,
          });
          tx.objectStore('history').add({ head, parent: expected }, marker);
          const points = tx.objectStore('points');
          const sizes = tx.objectStore('pointSizes');
          for (const { key, record } of changes) {
            if (record === null) {
              trace({ op: 'publish', access: 'delete', store: 'points', key });
              points.delete(key);
              trace({
                op: 'publish',
                access: 'delete',
                store: 'pointSizes',
                key,
              });
              sizes.delete(key);
            } else {
              trace({
                op: 'publish',
                access: 'put',
                store: 'points',
                key,
                bytes: record.byteLength,
              });
              const put = points.put(
                usesBlobPoints(head.formatVersion)
                  ? new Blob([record])
                  : record,
                key,
              );
              trace({ op: 'publish', access: 'put', store: 'pointSizes', key });
              sizes.put(record.byteLength, key);
              put.onsuccess = () => {
                if (testHooks?.afterPointPut?.()) tx.abort();
              };
            }
          }
          const batches = tx.objectStore('batches');
          if (outputs.length > 0) {
            trace({
              op: 'publish',
              access: 'add',
              store: 'batches',
              key: marker,
              bytes: outputs.reduce(
                (sum, record) => sum + record.payload.byteLength,
                0,
              ),
            });
            batches.add(outputs, marker);
          }
          for (const id of retirements) {
            const key = [vat, id];
            trace({ op: 'publish', access: 'delete', store: 'batches', key });
            batches.delete(key);
          }
          trace({
            op: 'publish',
            access: 'put',
            store: 'heads',
            key: vat,
            bytes: head.consumer.byteLength,
          });
          tx.objectStore('heads').put(head, vat);
          setOutcome(committed(head));
        },
        () => setOutcome({ status: 'failed' }),
      );
    });
  };

  /** @param {StoreRequest} message @returns {Promise<Outcome>} */
  const perform = message => {
    switch (message.op) {
      case 'open':
        return transact('open', ['heads'], null, (tx, finish) => {
          withHead(
            tx,
            'open',
            head =>
              finish(head ? { status: 'open', head } : { status: 'fresh' }),
            finish,
          );
        });
      case 'read': {
        const {
          revision: expected,
          maxBytes,
          lengthOnly = false,
          pointSize = false,
          byteOffset,
        } = message;
        const keys = message.keys.map(key => {
          if (!isKey(key)) throw new TypeError('Invalid point key');
          return point(key);
        });
        if (
          maxBytes !== undefined &&
          (!Number.isInteger(maxBytes) ||
            maxBytes < 0 ||
            maxBytes > 0xffffffff ||
            keys.length !== 1)
        ) {
          return Promise.resolve({ status: 'storage-error' });
        }
        if (
          typeof lengthOnly !== 'boolean' ||
          typeof pointSize !== 'boolean' ||
          (lengthOnly &&
            (pointSize ||
              message.keys[0]?.[0] !== 2 ||
              message.keys[0][1].byteLength !== 32)) ||
          ((lengthOnly || pointSize) &&
            (maxBytes === undefined || byteOffset !== undefined)) ||
          (byteOffset !== undefined &&
            (maxBytes === undefined ||
              !Number.isInteger(byteOffset) ||
              byteOffset < 0 ||
              byteOffset >= maxBytes))
        ) {
          return Promise.resolve({ status: 'storage-error' });
        }
        const scope =
          maxBytes === undefined
            ? ['heads', 'points']
            : ['heads', 'points', 'pointSizes'];
        const sizeOnly = lengthOnly || pointSize;
        /** @type {(() => Promise<void>)[]} */
        const loads = [];
        return transact('read', scope, null, (tx, finish) => {
          withHead(
            tx,
            'read',
            head => {
              if ((head?.revision ?? null) !== expected) {
                finish({ status: 'stale' });
                return;
              }
              if (head === null) {
                finish(
                  sizeOnly
                    ? { status: 'length', length: null }
                    : { status: 'read', records: keys.map(() => null) },
                );
                return;
              }
              if (
                (pointSize || byteOffset !== undefined) &&
                !usesBlobPoints(head.formatVersion)
              ) {
                finish({ status: 'unsupported-format' });
                return;
              }
              /** @type {(Uint8Array | null)[]} */
              const records = keys.map(() => null);
              let corrupt = false;
              finish({ status: 'read', records });
              /** @param {IDBValidKey} key @param {number} index @param {number} [size] */
              const load = (key, index, size) => {
                trace({ op: 'read', access: 'get', store: 'points', key });
                const get = tx.objectStore('points').get(key);
                get.onsuccess = () => {
                  const record = get.result;
                  const storeResult = (/** @type {Uint8Array} */ value) => {
                    records[index] = value;
                    trace({
                      op: 'read',
                      access: 'result',
                      store: 'points',
                      key,
                      bytes: value.byteLength,
                    });
                  };
                  if (
                    record instanceof Blob &&
                    usesBlobPoints(head.formatVersion) &&
                    (size === undefined || size === record.size)
                  ) {
                    if (byteOffset !== undefined && byteOffset >= record.size) {
                      finish({ status: 'corrupt' });
                      return;
                    }
                    const selected =
                      byteOffset === undefined
                        ? record
                        : record.slice(byteOffset, byteOffset + 1);
                    // Retain the immutable Blob selected by this revision's transaction.
                    // Read its bytes after selection without keeping that transaction alive.
                    loads.push(async () => {
                      storeResult(new Uint8Array(await selected.arrayBuffer()));
                    });
                  } else if (
                    byteOffset === undefined &&
                    record instanceof Uint8Array &&
                    !usesBlobPoints(head.formatVersion) &&
                    (size === undefined || size === record.byteLength)
                  ) {
                    storeResult(record);
                  } else {
                    trace({
                      op: 'read',
                      access: 'result',
                      store: 'points',
                      key,
                      bytes: 0,
                    });
                    if (size !== undefined || record !== undefined)
                      corrupt = true;
                  }
                  if (corrupt) finish({ status: 'corrupt' });
                };
              };
              if (maxBytes === undefined) {
                keys.forEach((key, index) => load(key, index));
                return;
              }
              const [key] = keys;
              trace({ op: 'read', access: 'get', store: 'pointSizes', key });
              const get = tx.objectStore('pointSizes').get(key);
              get.onsuccess = () => {
                const size = get.result;
                if (size === undefined || sizeOnly) {
                  // Check for an inconsistent size index with a key-only request.
                  trace({
                    op: 'read',
                    access: 'get-key',
                    store: 'points',
                    key,
                  });
                  const lookup = tx.objectStore('points').getKey(key);
                  lookup.onsuccess = () => {
                    if (
                      (lookup.result === undefined) !==
                      (size === undefined)
                    ) {
                      finish({ status: 'corrupt' });
                    } else if (sizeOnly) {
                      if (size === undefined) {
                        finish({ status: 'length', length: null });
                      } else if (
                        !Number.isInteger(size) ||
                        size < 0 ||
                        size > maxBytes
                      ) {
                        finish({ status: 'corrupt' });
                      } else {
                        finish({ status: 'length', length: size });
                      }
                    }
                  };
                  return;
                }
                if (!Number.isInteger(size) || size < 0 || size > maxBytes) {
                  finish({ status: 'corrupt' });
                  return;
                }
                load(key, 0, size);
              };
            },
            finish,
          );
        }).then(async outcome => {
          if (outcome.status !== 'read') return outcome;
          try {
            await Promise.all(loads.map(load => load()));
            return outcome;
          } catch {
            return { status: 'storage-error' };
          }
        });
      }
      case 'batch': {
        const { revision: expected, batchRevision } = message;
        return transact('batch', ['heads', 'batches'], null, (tx, finish) => {
          withHead(
            tx,
            'batch',
            head => {
              if (!head || head.revision !== expected) {
                finish({ status: 'stale' });
                return;
              }
              const key = [vat, batchRevision];
              trace({ op: 'batch', access: 'get', store: 'batches', key });
              const get = tx.objectStore('batches').get(key);
              get.onsuccess = () => {
                const outputs = get.result;
                if (outputs === undefined) finish({ status: 'absent' });
                else if (
                  !Array.isArray(outputs) ||
                  outputs.length === 0 ||
                  !outputs.every(isOutput)
                ) {
                  finish({ status: 'corrupt' });
                } else {
                  trace({
                    op: 'batch',
                    access: 'result',
                    store: 'batches',
                    key,
                    bytes: outputs.reduce(
                      (sum, record) => sum + record.payload.byteLength,
                      0,
                    ),
                  });
                  finish({
                    status: 'batch',
                    records: outputs.map(({ tag, payload }, ordinal) => ({
                      id: [batchRevision, ordinal],
                      tag,
                      payload,
                    })),
                  });
                }
              };
            },
            finish,
          );
        });
      }
      case 'publish':
        return publish(message);
      case 'reconcile': {
        const { expected, attempt, settled } = message;
        if (!settled || pending.has(attempt))
          return Promise.resolve({ status: 'unresolved' });
        return transact('reconcile', ['heads'], null, (tx, finish) => {
          withHead(
            tx,
            'reconcile',
            head => {
              if (head?.revision === attempt) finish(committed(head));
              else if ((head?.revision ?? null) === expected)
                finish({ status: 'unpublished' });
              else finish({ status: 'unresolved' });
            },
            () => finish({ status: 'unresolved' }),
          );
        }).then(outcome =>
          outcome.status === 'storage-error'
            ? { status: 'unresolved' }
            : outcome,
        );
      }
      default:
        throw new TypeError('Unknown storage operation');
    }
  };

  /** @param {Transfer} image */
  const validateTypedTransfer = async image => {
    if (!requiresTransferValidation(image.head.formatVersion)) return true;
    if (!consumerTransferValidator) return false;
    const { runVm } = await import('./vm-worker.mjs');
    const validatorStore = {
      request() {
        throw Error('Checkpoint validation has no storage authority');
      },
    };
    const check = await runVm(consumerTransferValidator, validatorStore, {
      command: 'validateConsumerTransfer',
      enrollment: vat,
      transfer: image,
    });
    return check.valid === true;
  };

  /**
   * Capture logical records from one coherent committed view after the consumer freezes the
   * source. Export is an explicit privileged operation that can enumerate the whole lineage.
   *
   * @param {string} expected
   * @returns {Promise<Transfer>}
   */
  const captureCheckpoint = expected =>
    new Promise((resolve, reject) => {
      if (pending.size > 0) {
        reject(new Error('Publication is still pending'));
        return;
      }
      const tx = db.transaction(['heads', 'points', 'history', 'batches']);
      /** @type {Transfer | undefined} */
      let image;
      /** @type {[PointKey, Uint8Array | Blob][]} */
      const points = [];
      tx.onabort = () =>
        reject(tx.error ?? new Error('Checkpoint export aborted'));
      tx.oncomplete = () => {
        if (!image) {
          reject(new Error('Checkpoint export requires the requested head'));
          return;
        }
        const snapshot = image;
        Promise.all(
          points.map(async ([key, value]) => {
            const bytes =
              value instanceof Blob
                ? new Uint8Array(await value.arrayBuffer())
                : value;
            return /** @type {[PointKey, Uint8Array]} */ ([key, bytes]);
          }),
        ).then(
          pointImages => resolve({ ...snapshot, points: pointImages }),
          reject,
        );
      };
      withHead(
        tx,
        'export',
        head => {
          if (!head || head.revision !== expected) return;
          /** @type {Transfer} */
          const snapshot = {
            lineage: vat,
            head,
            points: [],
            history: [],
            batches: [],
          };
          image = snapshot;
          // Array keys for a lineage all lie between these two prefix bounds.
          const bounds = IDBKeyRange.bound([vat], [vat, []], true, true);
          /** @param {string} store @param {(key: IDBValidKey, value: any) => void} read */
          const collect = (store, read) => {
            trace({ op: 'export', access: 'enumerate', store });
            const request = tx.objectStore(store).openCursor(bounds);
            request.onsuccess = () => {
              const cursor = request.result;
              if (!cursor) return;
              read(cursor.key, cursor.value);
              cursor.continue();
            };
          };
          collect('points', (key, value) => {
            if (
              !Array.isArray(key) ||
              key.length !== 3 ||
              typeof key[1] !== 'number' ||
              typeof key[2] !== 'string' ||
              !/^(?:[0-9a-f]{2})*$/.test(key[2]) ||
              !(usesBlobPoints(head.formatVersion)
                ? value instanceof Blob
                : value instanceof Uint8Array)
            )
              throw new Error('Invalid exported point');
            const encoded = key[2];
            const bytes = Uint8Array.from(encoded.match(/../g) ?? [], byte =>
              parseInt(byte, 16),
            );
            const pointKey = [key[1], bytes];
            if (!isKey(pointKey))
              throw new Error('Invalid exported point namespace');
            points.push([pointKey, value]);
          });
          collect('history', (key, entry) => {
            if (
              !Array.isArray(key) ||
              key.length !== 2 ||
              !isHead(entry?.head) ||
              key[1] !== entry.head.revision
            )
              throw new Error('Invalid exported history');
            snapshot.history.push(entry);
          });
          collect('batches', (key, outputs) => {
            if (
              !Array.isArray(key) ||
              key.length !== 2 ||
              !revision(key[1]) ||
              !Array.isArray(outputs) ||
              outputs.length === 0 ||
              !outputs.every(isOutput)
            ) {
              throw new Error('Invalid exported batch');
            }
            snapshot.batches.push([key[1], outputs]);
          });
        },
        () => {},
      );
    });

  /** @param {string} expected */
  const exportCheckpoint = async expected => {
    const image = await captureCheckpoint(expected);
    if (!(await validateTypedTransfer(image))) {
      throw Error(
        isConsumerFormat(image.head.formatVersion)
          ? 'Consumer checkpoint failed transfer validation'
          : `Profile ${image.head.formatVersion} checkpoint failed typed transfer validation`,
      );
    }
    return image;
  };

  /**
   * Install a complete imported lineage in one strict transaction. The trusted consumer
   * supplies an authority and compatibility check that covers its enrollment, source
   * relinquishment, and the integrity of artifact records and their admitted dependencies.
   * Blob-point and consumer-invocation images require the embedding's Rust
   * transfer validator against its protected enrollment. The authority check must also
   * attest that this exact head is the authoritative source, including pin retirements.
   *
   * @param {Transfer} input
   * @param {(image: Transfer) => boolean | Promise<boolean>} authorize
   * @returns {Promise<Outcome>}
   */
  const importCheckpoint = async (input, authorize) => {
    try {
      const image = structuredClone(input);
      const { lineage, head, points, history, batches } = image;
      if (lineage !== vat || !isHead(head) || !supported(head.formatVersion)) {
        return { status: 'failed' };
      }
      const isConsumer = isConsumerFormat(head.formatVersion);
      if (
        (isConsumer && !canonicalConsumerLineage(lineage)) ||
        (requiresTransferValidation(head.formatVersion) &&
          !consumerTransferValidator)
      ) {
        return { status: 'failed' };
      }
      /** @type {Map<string, HistoryEntry>} */
      const entries = new Map();
      for (const entry of history) {
        if (
          !isHead(entry.head) ||
          entry.head.formatVersion !== head.formatVersion ||
          (entry.parent !== null && !revision(entry.parent)) ||
          entries.has(entry.head.revision)
        ) {
          return { status: 'failed' };
        }
        entries.set(entry.head.revision, entry);
      }
      const leaf = entries.get(head.revision)?.head;
      if (
        !leaf ||
        leaf.frontier !== head.frontier ||
        hex(leaf.consumer) !== hex(head.consumer)
      ) {
        return { status: 'failed' };
      }
      const visited = new Set();
      let child = head;
      for (let marker = entries.get(head.revision)?.parent; marker != null;) {
        const entry = entries.get(marker);
        if (
          !entry ||
          marker === head.revision ||
          visited.has(marker) ||
          BigInt(entry.head.frontier) > BigInt(child.frontier)
        )
          return { status: 'failed' };
        visited.add(marker);
        child = entry.head;
        marker = entry.parent;
      }
      if (visited.size + 1 !== entries.size) return { status: 'failed' };
      const pointKeys = new Set();
      for (const [key, value] of points) {
        if (!isKey(key) || !(value instanceof Uint8Array))
          return { status: 'failed' };
        if (
          (!isConsumer || key[0] !== 0) &&
          consumerPrefix.every((byte, index) => key[1][index] === byte)
        ) {
          return { status: 'failed' };
        }
        const identity = JSON.stringify(point(key));
        if (pointKeys.has(identity)) return { status: 'failed' };
        pointKeys.add(identity);
      }
      const batchIds = new Set();
      for (const [id, outputs] of batches) {
        if (
          !entries.has(id) ||
          batchIds.has(id) ||
          !Array.isArray(outputs) ||
          outputs.length === 0 ||
          !outputs.every(isOutput)
        )
          return { status: 'failed' };
        batchIds.add(id);
      }
      if (!(await validateTypedTransfer(image))) return { status: 'failed' };
      if (!(await authorize(structuredClone(image))))
        return { status: 'failed' };
      return transact('import', [...stores], head.revision, (tx, finish) => {
        withHead(
          tx,
          'import',
          current => {
            if (current) {
              finish({ status: 'conflict' });
              return;
            }
            const write = (
              /** @type {string} */ store,
              /** @type {IDBValidKey} */ key,
              /** @type {unknown} */ data,
            ) => {
              trace({ op: 'import', access: 'add', store, key });
              tx.objectStore(store).add(data, key);
            };
            for (const [key, value] of points) {
              const physical = point(key);
              write(
                'points',
                physical,
                usesBlobPoints(head.formatVersion) ? new Blob([value]) : value,
              );
              write('pointSizes', physical, value.byteLength);
            }
            for (const entry of history)
              write('history', [vat, entry.head.revision], entry);
            for (const [id, outputs] of batches)
              write('batches', [vat, id], outputs);
            write('heads', vat, head);
            finish(committed(head));
          },
          () => finish({ status: 'failed' }),
        );
      });
    } catch {
      return { status: 'failed' };
    }
  };

  return harden({
    exportCheckpoint,
    importCheckpoint,
    /** @param {StoreRequest} message @returns {Promise<Outcome & {id: RequestId}>} */
    async request(message) {
      const { id, op } = message;
      try {
        return { ...(await perform(message)), id };
      } catch {
        return { id, status: op === 'publish' ? 'failed' : 'storage-error' };
      }
    },
    close() {
      db.close();
    },
  });
}
harden(openIndexedStore);
