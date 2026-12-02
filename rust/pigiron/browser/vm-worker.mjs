// @ts-check

import harden from '../../../packages/harden/index.js';

/** @import { openIndexedStore, Outcome, StoreRequest } from './indexed-store.mjs' */

const frameLimit = 64 * 1024 * 1024;
const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { fatal: true });

/** @param {any} request @returns {StoreRequest} */
const reconstruct = request => {
  /** @param {[number, number[]]} point */
  const pointKey = ([space, key]) => [space, Uint8Array.from(key)];
  if (request.op === 'read') {
    request.keys = request.keys.map(pointKey);
  } else if (request.op === 'publish') {
    request.next.consumer = Uint8Array.from(request.next.consumer);
    request.changes = request.changes.map(
      (/** @type {any[]} */ [op, point, value]) =>
        op === 'put'
          ? [op, pointKey(point), Uint8Array.from(value)]
          : [op, pointKey(point)],
    );
    for (const output of request.outputs) {
      output.payload = Uint8Array.from(output.payload);
    }
  }
  return request;
};

/**
 * Run one trusted command with a fresh VM instance. JSPI suspends the WASI
 * read, so the VM's stack, fuel and private group survive an IndexedDB wait.
 * No WASI files, browser objects or callbacks are installed in the Script realm.
 *
 * @param {WebAssembly.Module} module
 * @param {Pick<Awaited<ReturnType<typeof openIndexedStore>>, 'request'>} store
 * @param {{command: string, profile?: string, shortBudget?: number, revisions?: string[], transfer?: unknown, enrollment?: string}} command
 * @param {{beforeReply?: (request: StoreRequest, response: Outcome) => Promise<void>,
 *          observe?: (event: {direction: string, bytes: number, op?: string}) => void}} [hooks]
 */
export const runVm = async (module, store, command, hooks = {}) => {
  // TypeScript DOM declarations may predate browser JSPI.
  const { Suspending, promising } = /** @type {any} */ (WebAssembly);
  if (!Suspending || !promising) {
    throw Error('WebAssembly JavaScript Promise Integration is required');
  }

  /** @type {WebAssembly.Memory} */
  let memory;
  /** @param {number} pointer @param {number} length */
  const region = (pointer, length) =>
    new Uint8Array(memory.buffer, pointer, length);
  /** @param {number} pointer @param {number} value */
  const set = (pointer, value) =>
    new DataView(memory.buffer).setUint32(pointer, value, true);
  /** @param {number} pointer */
  const get = pointer => new DataView(memory.buffer).getUint32(pointer, true);
  /** @param {any} frame */
  const encodeFrame = frame => {
    const bytes = encoder.encode(
      `${JSON.stringify(frame, (_, value) =>
        value instanceof Uint8Array ? Array.from(value) : value,
      )}\n`,
    );
    if (bytes.length > frameLimit) {
      throw Error('browser VM frame exceeds transport limit');
    }
    return bytes;
  };

  let readable = encodeFrame(command);
  let offset = 0;
  /** @type {Uint8Array | undefined} */
  let writable;
  let written = 0;
  let expectedId = 0n;
  /** @type {any} */
  let result;
  /** @type {string[]} */
  const diagnostics = [];
  const importObject = {
    wasi_snapshot_preview1: {
      fd_read: new Suspending(
        async (
          /** @type {number} */ fd,
          /** @type {number} */ iovs,
          /** @type {number} */ count,
          /** @type {number} */ resultPointer,
        ) => {
          if (fd !== 0) {
            return 8; // WASI EBADF
          }
          if (offset === readable.length) {
            if (!writable || !written || writable[written - 1] !== 10) {
              throw Error('Wasm read without a completed request frame');
            }
            const request = reconstruct(
              JSON.parse(decoder.decode(writable.subarray(0, written))),
            );
            if (request.id !== expectedId.toString()) {
              throw Error(
                'Wasm store request ID does not match the next sequence number',
              );
            }
            expectedId += 1n;
            hooks.observe?.({
              direction: 'request',
              bytes: written,
              op: request.op,
            });
            written = 0;
            const response = await store.request(request);
            await hooks.beforeReply?.(request, response);
            readable = encodeFrame(response);
            hooks.observe?.({
              direction: 'response',
              bytes: readable.length,
              op: request.op,
            });
            offset = 0;
          }

          const initial = offset;
          for (let i = 0; i < count && offset < readable.length; i += 1) {
            const pointer = get(iovs + 8 * i);
            const length = Math.min(
              get(iovs + 8 * i + 4),
              readable.length - offset,
            );
            region(pointer, length).set(
              readable.subarray(offset, offset + length),
            );
            offset += length;
          }
          set(resultPointer, offset - initial);
          return 0;
        },
      ),
      /** @param {number} fd @param {number} iovs @param {number} count @param {number} resultPointer */
      fd_write(fd, iovs, count, resultPointer) {
        if (fd !== 1 && fd !== 2) {
          return 8;
        }
        let total = 0;
        for (let i = 0; i < count; i += 1) {
          const bytes = region(get(iovs + 8 * i), get(iovs + 8 * i + 4));
          total += bytes.length;
          if (fd === 2) {
            diagnostics.push(decoder.decode(bytes));
          } else {
            if (
              written + bytes.length > frameLimit ||
              writable?.[written - 1] === 10
            ) {
              throw Error('Wasm write exceeds frame boundary');
            }
            if (!writable || writable.length < written + bytes.length) {
              const grown = new Uint8Array(
                Math.min(
                  frameLimit,
                  Math.max(
                    4096,
                    (writable?.length ?? 0) * 2,
                    written + bytes.length,
                  ),
                ),
              );
              if (writable) {
                grown.set(writable.subarray(0, written));
              }
              writable = grown;
            }
            writable.set(bytes, written);
            written += bytes.length;
          }
        }
        set(resultPointer, total);
        return 0;
      },
      environ_get: () => 0,
      /** @param {number} count @param {number} bytes */
      environ_sizes_get(count, bytes) {
        set(count, 0);
        set(bytes, 0);
        return 0;
      },
      /** @param {number} code */
      proc_exit(code) {
        throw Error(`Wasm exited with code ${code}`);
      },
    },
  };
  const instance = await WebAssembly.instantiate(module, importObject);
  memory = /** @type {WebAssembly.Memory} */ (instance.exports.memory);
  try {
    await promising(instance.exports._start)();
    if (!writable || !written || writable[written - 1] !== 10) {
      throw Error('Wasm did not return its fixture result');
    }
    ({ result } = JSON.parse(decoder.decode(writable.subarray(0, written))));
    if (result === undefined) {
      throw Error('Wasm returned a request in place of its fixture result');
    }
  } catch (error) {
    throw Error(
      `${String(error)}${diagnostics.length ? `\n${diagnostics.join('')}` : ''}`,
      {
        cause: error,
      },
    );
  }
  return result;
};
harden(runVm);
