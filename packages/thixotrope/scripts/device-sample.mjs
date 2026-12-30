// @ts-check
import harden from '@endo/harden';
import { execFile } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import { performance } from 'node:perf_hooks';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';

// The guest init verifies that /state is the device exposing these counters.
const guestStateRoot = '/state';
const quietMs = 25_000;
const runCommand = promisify(execFile);

const readDeviceCounters = async () => {
  await runCommand('sync', ['-f', guestStateRoot]);
  const deadline = performance.now() + 5_000;
  for (;;) {
    const fields = (await readFile('/sys/block/vda/stat', 'utf8'))
      .trim()
      .split(/\s+/);
    // Linux fields 5, 7, 9 and 16 are completed writes, written sectors,
    // I/O in progress and completed flushes.
    const values = [4, 6, 8, 15].map(index => fields[index]);
    if (!values.every(value => /^\d+$/.test(value))) {
      throw Error('Missing vda block counters');
    }
    const [writes, sectors, inFlight, flushes] = values.map(BigInt);
    if (inFlight === 0n) return { writes, sectors, flushes };
    if (performance.now() >= deadline) throw Error('vda did not drain');
    await delay(10);
  }
};

/** @param {bigint} value */
const jsonCount = value => {
  if (value > BigInt(Number.MAX_SAFE_INTEGER)) {
    throw Error('vda counter cannot be represented exactly in the result');
  }
  return Number(value);
};

/** @param {() => Promise<void>} operation */
export const measureDeviceSample = async operation => {
  const before = await readDeviceCounters();
  const started = performance.now();
  await operation();
  const elapsedMs = performance.now() - started;
  const after = await readDeviceCounters();
  if (
    after.sectors < before.sectors ||
    after.writes < before.writes ||
    after.flushes < before.flushes ||
    (after.sectors > before.sectors && after.writes === before.writes)
  ) {
    throw Error('Inconsistent vda block counters');
  }
  return {
    sectorsBefore: jsonCount(before.sectors),
    sectorsAfter: jsonCount(after.sectors),
    writesBefore: jsonCount(before.writes),
    writesAfter: jsonCount(after.writes),
    flushesBefore: jsonCount(before.flushes),
    flushesAfter: jsonCount(after.flushes),
    elapsedMs,
  };
};
harden(measureDeviceSample);

export const waitQuietInterval = async () => {
  const end = performance.now() + quietMs;
  for (
    let remaining = quietMs;
    remaining > 0;
    remaining = end - performance.now()
  ) {
    await delay(Math.ceil(remaining));
  }
};
harden(waitQuietInterval);
