// @ts-check
import assert from 'node:assert/strict';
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
