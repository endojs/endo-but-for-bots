// @ts-check
import assert from 'node:assert/strict';
import { mkdir, mkdtemp, rm, symlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';

import parsers from './sample-ironhorse-service.mjs';

const {
  belongsToSupervisor,
  deviceNumber,
  parseCgroup,
  parseListener,
  parseProcess,
  parseServiceBytes,
  projectStatus,
  readStatusWithHeapBytes,
  withStatusClient,
} = parsers;

test('keeps all cgroup devices and exact write counters', () => {
  assert.deepEqual(
    parseServiceBytes(
      '259:1 rbytes=0 wbytes=9007199254740993 rios=0\n8:0 wbytes=0 rbytes=1\n',
    ),
    {
      '259:1': '9007199254740993',
      '8:0': '0',
    },
  );
  for (const input of [
    '8:0 rbytes=1',
    '8:0 wbytes=-1',
    '8:0 wbytes=1 wbytes=2',
    '8:0 wbytes=1\n8:0 wbytes=2',
  ]) {
    assert.throws(() => parseServiceBytes(input), /counter/);
  }
});

test('decodes Linux device and process generation fields', () => {
  assert.equal(deviceNumber(0x10300002n), '0:66306');
  assert.equal(deviceNumber(0x100n * 259n + 1n), '259:1');
  const zeros = '0 '.repeat(17);
  assert.deepEqual(
    parseProcess(`24 (worker (3) status) S 13 ${zeros}9007199254740993 0`, 24),
    { parent: 13, startTicks: '9007199254740993' },
  );
  assert.throws(() => parseProcess('25 (worker)', 24), /proc stat/);
  assert.equal(
    parseCgroup('0::/system.slice/service.scope\n'),
    '/system.slice/service.scope',
  );
  assert.throws(() => parseCgroup('2:io:/service.scope\n'), /cgroup v2/);
  assert.throws(() => parseCgroup('0::/../service.scope\n'), /cgroup v2/);
});

test('proves ancestry in addition to service cgroup membership', async () => {
  const parents = new Map([
    [1, 0],
    [10, 1],
    [11, 10],
    [12, 11],
    [20, 1],
  ]);
  /** @param {number} pid */
  const inspect = async pid => {
    const parent = parents.get(pid);
    assert.notEqual(parent, undefined);
    return { parent: /** @type {number} */ (parent), startTicks: '1' };
  };
  assert.equal(await belongsToSupervisor(10, 10, inspect), true);
  assert.equal(await belongsToSupervisor(11, 10, inspect), true);
  assert.equal(await belongsToSupervisor(12, 10, inspect), true);
  assert.equal(await belongsToSupervisor(20, 10, inspect), false);
});

test('filters for the exact control listener and refuses ambiguity', () => {
  const path = '/state directory/control.sock';
  const header = 'Num       RefCount Protocol Flags    Type St Inode Path\n';
  const connected = `0000: 00000003 00000000 00000000 0001 03 31 ${path}\n`;
  const listener = `0000: 00000002 00000000 00010000 0001 01 32 ${path}\n`;
  assert.equal(parseListener(header + connected + listener, path), '32');
  assert.throws(
    () => parseListener(header + connected, path),
    /one control.sock listener/,
  );
  assert.throws(
    () => parseListener(header + listener + listener, path),
    /one control.sock listener/,
  );
});

test('retains only selected status values and distinguishes absent pending from false', () => {
  const metric = { count: 1, milliseconds: 3.5 };
  const timings = { delivery: metric, snapshot: metric, wake: metric };
  const worker = { workerId: 'id', awake: false, journalLength: 1 };
  assert.deepEqual(
    projectStatus({
      registry: 'registry',
      workers: [
        {
          ...worker,
          debugLabel: 'label',
          token: 'token',
          timings: { restore: metric },
        },
        {
          ...worker,
          workerId: 'other',
          pending: false,
          snapshot: { ref: 'ref' },
        },
      ],
      timings,
    }),
    {
      workers: [
        { ...worker, timings: { restore: metric } },
        { ...worker, workerId: 'other', pending: false },
      ],
      timings,
    },
  );
  assert.throws(
    () => projectStatus({ workers: [], timings: {} }),
    /engine counters/,
  );
});

const metric = { count: 1, milliseconds: 3.5 };
const timings = { delivery: metric, snapshot: metric, wake: metric };
const worker = {
  workerId: 'worker',
  awake: false,
  journalLength: 5,
  pending: false,
  timings,
  snapshot: { ref: 'a'.repeat(64), token: 'private token', cut: 4 },
  debugLabel: 'private label',
};
const largeFile = { size: 9007199254740993n, isFile: () => true };

/** @param {unknown} first @param {unknown} second */
const statusReader = (first, second) => {
  const states = [first, second];
  return async () => {
    assert.ok(states.length > 0, 'only two status requests');
    return states.shift();
  };
};

test('brackets all heap stats with two status queries and projects exact lengths', async () => {
  const other = {
    ...worker,
    workerId: 'other',
    snapshot: { ...worker.snapshot, ref: 'b'.repeat(64) },
  };
  const active = { ...worker, workerId: 'active', awake: true };
  const before = { workers: [worker, other, active], timings };
  const after = {
    workers: [{ ...active, journalLength: 6 }, other, worker],
    timings,
  };
  for (const endpoint of /** @type {const} */ (['before', 'after'])) {
    /** @type {string[]} */
    const events = [];
    const read = statusReader(before, after);
    const status = await readStatusWithHeapBytes(
      '/state directory',
      endpoint,
      () => {
        events.push('status');
        return read();
      },
      async path => {
        events.push('lstat');
        const base = '/state directory/heaps/snapshots/';
        assert.ok(
          [worker, other].some(({ snapshot: { ref } }) =>
            ['', '-wal', '-shm', '-journal'].some(
              suffix => path === `${base}${ref}.sqlite${suffix}`,
            ),
          ),
        );
        return path.endsWith('.sqlite') ? largeFile : undefined;
      },
    );
    assert.deepEqual(events, ['status', ...Array(8).fill('lstat'), 'status']);
    assert.deepEqual(
      status,
      projectStatus(
        endpoint === 'before' ? after : before,
        new Map([
          ['worker', '9007199254740993'],
          ['other', '9007199254740993'],
        ]),
      ),
    );
    const json = JSON.stringify(status);
    for (const secret of [
      worker.snapshot.ref,
      other.snapshot.ref,
      worker.snapshot.token,
      worker.debugLabel,
    ]) {
      assert.ok(!json.includes(secret));
    }
  }
});

test('heap size is absent when status lacks eligible snapshot evidence', async () => {
  for (const uncertain of [
    { awake: true },
    { pending: undefined },
    { pending: true },
    { pendingSnapshot: {} },
    { timings: undefined },
    { snapshot: null },
    { snapshot: { ref: '../unexpected' } },
    { snapshot: { ref: 'A'.repeat(64) } },
    {
      snapshot: {
        ref: `${'a'.repeat(64)}
`,
      },
    },
    { snapshot: { ref: worker.snapshot.ref, cut: -1 } },
  ]) {
    const value = { workers: [{ ...worker, ...uncertain }], timings };
    let calls = 0;
    assert.deepEqual(
      await readStatusWithHeapBytes(
        '/state',
        'before',
        statusReader(value, value),
        async () => {
          calls += 1;
          return undefined;
        },
      ),
      projectStatus(value),
    );
    assert.equal(calls, 0);
  }
});

test('reads only the length of a regular snapshot without sidecars', async t => {
  const state = await mkdtemp(join(tmpdir(), 'sample-ironhorse-service-'));
  t.after(() => rm(state, { recursive: true, force: true }));
  const snapshots = join(state, 'heaps', 'snapshots');
  await mkdir(snapshots, { recursive: true });
  const path = join(snapshots, `${worker.snapshot.ref}.sqlite`);
  const value = { workers: [worker], timings };
  const observe = () =>
    readStatusWithHeapBytes(state, 'after', statusReader(value, value));
  assert.deepEqual(await observe(), projectStatus(value));

  const target = join(state, 'other-file');
  await writeFile(target, 'payload');
  await symlink(target, path);
  assert.deepEqual(await observe(), projectStatus(value));

  await rm(path);
  await writeFile(path, 'payload');
  assert.equal((await observe()).workers[0].heapBytes, '7');

  await symlink(join(state, 'missing'), `${path}-wal`);
  assert.deepEqual(await observe(), projectStatus(value));
});

test('heap size is omitted for missing, inaccessible or unclosed files', async () => {
  const value = { workers: [worker], timings };
  for (const inspect of [
    async () => undefined,
    async () => ({ ...largeFile, size: 0n }),
    async () => ({ ...largeFile, isFile: () => false }),
    async () => {
      throw Error('private file path');
    },
    ...['-wal', '-shm', '-journal'].map(
      suffix => async (/** @type {string} */ path) =>
        path.endsWith('.sqlite') || path.endsWith(suffix)
          ? largeFile
          : undefined,
    ),
    async (/** @type {string} */ path) => {
      if (path.endsWith('.sqlite-wal')) throw Error('private sidecar path');
      return path.endsWith('.sqlite') ? largeFile : undefined;
    },
  ]) {
    assert.deepEqual(
      await readStatusWithHeapBytes(
        '/state',
        'after',
        statusReader(value, value),
        inspect,
      ),
      projectStatus(value),
    );
  }
});

test('worker activity and replacement across heap stats omit size', async () => {
  const before = { workers: [worker], timings };
  for (const workers of [
    [],
    [worker, worker],
    [{ ...worker, workerId: 'replacement' }],
    [{ ...worker, awake: true }],
    [{ ...worker, pending: true }],
    [{ ...worker, pendingSnapshot: {} }],
    [{ ...worker, journalLength: 6 }],
    [{ ...worker, timings: { ...timings, wake: { ...metric, count: 2 } } }],
    [{ ...worker, snapshot: { ...worker.snapshot, ref: 'b'.repeat(64) } }],
    [{ ...worker, snapshot: { ...worker.snapshot, token: 'next token' } }],
    [{ ...worker, snapshot: { ...worker.snapshot, cut: 5 } }],
  ]) {
    const after = { workers, timings };
    assert.deepEqual(
      await readStatusWithHeapBytes(
        '/state',
        'before',
        statusReader(before, after),
        async path => (path.endsWith('.sqlite') ? largeFile : undefined),
      ),
      projectStatus(after),
    );
  }
});

test('a failed optional status query preserves the endpoint status', async () => {
  const value = { workers: [worker], timings };
  for (const endpoint of /** @type {const} */ (['before', 'after'])) {
    let index = 0;
    assert.deepEqual(
      await readStatusWithHeapBytes(
        '/state',
        endpoint,
        async () => {
          index += 1;
          if (index === (endpoint === 'before' ? 1 : 2)) {
            throw Error('private status error');
          }
          return value;
        },
        async path => (path.endsWith('.sqlite') ? largeFile : undefined),
      ),
      projectStatus(value),
    );
    assert.equal(index, 2);
  }
});

/**
 * @param {string[]} events
 * @param {'connect' | 'request' | 'stall connect' | 'stall request' | 'stall close' | 'close'} [failure]
 * @returns {NonNullable<Parameters<typeof withStatusClient>[2]>}
 */
const mockStatusControl = (events, failure) => async () => {
  const end = async () =>
    /** @type {const} */ ({ done: true, value: undefined });
  /** @type {Promise<never>} */
  const never = new Promise(() => {});
  return {
    random: { randomBytes: length => new Uint8Array(length) },
    sockets: {
      connectPath(path) {
        events.push(path);
        return {
          reader: {
            [Symbol.asyncIterator]() {
              return this;
            },
            next: end,
            throw: end,
            return: () => {
              events.push('drop');
              return failure === 'stall close' ? never : end();
            },
          },
          writer: {
            [Symbol.asyncIterator]() {
              return this;
            },
            next: end,
            throw: end,
            return: end,
          },
          closed: Promise.resolve(),
        };
      },
      probePath: async () => false,
      listenPath: async () => {
        throw Error('Unexpected listen');
      },
    },
    async connect({ sockets }, socketPath) {
      sockets.connectPath(socketPath);
      if (failure === 'connect') throw Error('private connect path');
      if (failure === 'stall connect') return never;
      return {
        close() {
          events.push('close');
          if (failure === 'close') throw Error('private cleanup details');
        },
        async call(method) {
          events.push(method);
          if (failure === 'request') throw Error('private request details');
          if (failure === 'stall request') return never;
          return { workers: [], timings };
        },
      };
    },
  };
};

test('uses one connection for both status brackets and closes it', async () => {
  const events = [];
  const state = '/sample/state';
  await withStatusClient(
    state,
    async read => {
      await readStatusWithHeapBytes(state, 'before', read);
      events.push('counters');
      await readStatusWithHeapBytes(state, 'after', read);
    },
    mockStatusControl(events),
  );
  assert.deepEqual(events, [
    join(state, 'control.sock'),
    'status',
    'status',
    'counters',
    'status',
    'status',
    'close',
    'drop',
  ]);
});

test('redacts connection and request failures and bounds stalled peers', async () => {
  const state = '/sample/state';
  for (const failure of /** @type {const} */ ([
    'connect',
    'stall connect',
    'request',
    'stall request',
    'stall close',
    'close',
  ])) {
    const events = [];
    await assert.rejects(
      withStatusClient(
        state,
        read => read(),
        mockStatusControl(events, failure),
        10,
      ),
      { message: 'Local thix status command failed' },
    );
    const connected = !failure.endsWith('connect');
    assert.deepEqual(events, [
      join(state, 'control.sock'),
      ...(connected ? ['status', 'close'] : []),
      'drop',
    ]);
  }
});

test('releases the single status client when identity verification fails', async () => {
  /** @type {string[]} */
  const events = [];
  await assert.rejects(
    withStatusClient(
      '/sample/state',
      async read => {
        await read();
        throw Error('Service identity changed during sampling');
      },
      mockStatusControl(events),
    ),
    { message: 'Service identity changed during sampling' },
  );
  assert.deepEqual(events, [
    '/sample/state/control.sock',
    'status',
    'close',
    'drop',
  ]);
});
