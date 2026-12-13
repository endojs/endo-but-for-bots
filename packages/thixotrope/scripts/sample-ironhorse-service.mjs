// @ts-check
import {
  lstat,
  readFile,
  readdir,
  readlink,
  stat,
  statfs,
} from 'node:fs/promises';
import { join, resolve } from 'node:path';
import process from 'node:process';
import { clearTimeout, setTimeout } from 'node:timers';
import { setTimeout as delay } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

/** @import { connectLocalControl } from '../src/control/local-control.js' */
/** @import { SocketConnection } from '../src/platform/sockets.js' */
/** @param {string} path */
const readText = path => readFile(path, 'utf8');
const cgroupMount = '/sys/fs/cgroup';
const statusTimeoutMs = 30_000;
const nsPerMs = 1_000_000n;

/** @param {unknown} value */
const decimal = value => {
  if (typeof value !== 'string' || !/^\d+$/.test(value)) {
    throw Error('Missing or invalid decimal kernel counter');
  }
  return BigInt(value).toString();
};

/** @param {string} contents @param {number} pid */
const parseProcess = (contents, pid) => {
  const end = contents.lastIndexOf(')');
  if (!contents.startsWith(`${pid} (`) || end < 0) {
    throw Error('Invalid supervisor proc stat');
  }
  // comm may have spaces or parentheses. The remaining fields begin at 3.
  const fields = contents
    .slice(end + 1)
    .trim()
    .split(/\s+/);
  return {
    parent: Number(decimal(fields[1])),
    startTicks: decimal(fields[19]),
  };
};

/** @param {number} pid */
const readProcess = async pid =>
  parseProcess(await readText(`/proc/${pid}/stat`), pid);

/** @param {number} pid @param {number} supervisor @param {typeof readProcess} inspect */
const belongsToSupervisor = async (pid, supervisor, inspect) => {
  const seen = new Set();
  for (
    let current = pid;
    current > 0;
    current = (await inspect(current)).parent
  ) {
    if (current === supervisor) return true;
    if (seen.has(current)) return false;
    seen.add(current);
  }
  return false;
};

/** @param {string} contents */
const parseCgroup = contents => {
  const rows = contents.split('\n').filter(row => row.startsWith('0::'));
  const path = rows[0]?.slice(3);
  if (rows.length !== 1 || !path?.startsWith('/') || resolve(path) !== path) {
    throw Error('Expected one canonical cgroup v2 path');
  }
  return path;
};

/** @param {string} contents @param {string} path */
const parseListener = (contents, path) => {
  const listeners = [];
  for (const line of contents.split('\n').slice(1)) {
    const entry =
      /^\s*\S+\s+\S+\s+\S+\s+([0-9A-Fa-f]+)\s+(\S+)\s+(\S+)\s+(\d+)\s+(.*)$/.exec(
        line,
      );
    if (entry === null) continue;
    const [, flags, type, state, inode, name] = entry;
    // The listening flag distinguishes the unconnected stream listener.
    if (
      name === path &&
      type === '0001' &&
      state === '01' &&
      (BigInt(`0x${flags}`) & 0x10000n) !== 0n
    ) {
      listeners.push(decimal(inode));
    }
  }
  if (listeners.length !== 1) throw Error('Expected one control.sock listener');
  return listeners[0];
};

/** @param {string} contents */
const parseServiceBytes = contents => {
  const devices = new Map();
  for (const row of contents.trim().split('\n')) {
    const [device, ...fields] = row.trim().split(/\s+/);
    const writes = fields.filter(field => field.startsWith('wbytes='));
    if (
      !/^\d+:\d+$/.test(device) ||
      devices.has(device) ||
      writes.length !== 1
    ) {
      throw Error('Missing or duplicate cgroup v2 device write counter');
    }
    devices.set(device, decimal(writes[0].slice('wbytes='.length)));
  }
  return Object.fromEntries(devices);
};

/** @param {bigint} dev */
const deviceNumber = dev => {
  // Linux's dev_t packs high and low bits of both components separately.
  const major = ((dev >> 8n) & 0xfffn) | ((dev >> 32n) & 0xfffff000n);
  const minor = (dev & 0xffn) | ((dev >> 12n) & 0xffffff00n);
  return `${major}:${minor}`;
};

/** @param {number} supervisor @param {string} socket @param {string} cgroup */
const readOwnedListener = async (supervisor, socket, cgroup) => {
  const proc = `/proc/${supervisor}`;
  const entry = await lstat(socket, { bigint: true });
  const target = await lstat(`${proc}/root${socket}`, { bigint: true });
  if (
    !entry.isSocket() ||
    entry.dev !== target.dev ||
    entry.ino !== target.ino
  ) {
    throw Error('Observer and supervisor do not share the control socket');
  }
  const inode = parseListener(await readText(`${proc}/net/unix`), socket);
  // Normally the supervisor's native control adapter listens. The supervisor
  // can also listen itself when the adapter is unavailable.
  const members = (await readText(`${cgroupMount}${cgroup}/cgroup.procs`))
    .trim()
    .split(/\s+/)
    .map(value => Number(decimal(value)));
  if (!members.includes(supervisor)) {
    throw Error('Supervisor missing from sampled cgroup');
  }
  for (const pid of new Set(members)) {
    try {
      const generation = (await readProcess(pid)).startTicks;
      if (!(await ownsSocket(pid, inode))) continue;
      if (parseCgroup(await readText(`/proc/${pid}/cgroup`)) !== cgroup)
        continue;
      if (!(await belongsToSupervisor(pid, supervisor, readProcess))) continue;
      if ((await readProcess(pid)).startTicks !== generation) continue;
      return `${pid}:${generation}:${inode}:${entry.dev}:${entry.ino}:${entry.ctimeNs}`;
    } catch (error) {
      // Other service processes can exit or run as a different user.
      const { code } = /** @type {NodeJS.ErrnoException} */ (error);
      if (
        code !== 'ENOENT' &&
        code !== 'ESRCH' &&
        code !== 'EACCES' &&
        code !== 'EPERM'
      )
        throw error;
    }
  }
  throw Error(
    'Control.sock listener has no verified owner in the supervisor process tree and cgroup',
  );
};

/** @param {number} pid @param {string} inode */
const ownsSocket = async (pid, inode) => {
  const dir = `/proc/${pid}/fd`;
  for (const fd of await readdir(dir)) {
    try {
      if ((await readlink(`${dir}/${fd}`)) === `socket:[${inode}]`) return true;
    } catch (error) {
      // An unrelated connection may close between listing and reading its fd.
      if (/** @type {NodeJS.ErrnoException} */ (error).code !== 'ENOENT')
        throw error;
    }
  }
  return false;
};

/** @param {string} state @param {number} pid @param {string} revisionFile */
const readIdentity = async (state, pid, revisionFile) => {
  const proc = `/proc/${pid}`;
  const { startTicks } = await readProcess(pid);
  const bootId = (await readText('/proc/sys/kernel/random/boot_id')).trim();
  const revision = (await readText(revisionFile)).trim();
  if (!bootId || !revision) throw Error('Missing boot or deployment revision');
  const cgroup = parseCgroup(await readText(`${proc}/cgroup`));
  const observer = parseCgroup(await readText('/proc/self/cgroup'));
  if (
    cgroup === '/' ||
    observer === cgroup ||
    observer.startsWith(`${cgroup}/`)
  ) {
    throw Error('Observer must be outside the service cgroup');
  }
  const cgroupDir = `${cgroupMount}${cgroup}`;
  const { ino: cgroupInode } = await stat(cgroupDir, { bigint: true });
  const volume = await stat(state, { bigint: true });
  const serviceVolume = await stat(`${proc}/root${state}`, { bigint: true });
  if (
    !volume.isDirectory() ||
    volume.dev !== serviceVolume.dev ||
    volume.ino !== serviceVolume.ino
  ) {
    throw Error('Observer and supervisor do not share the state directory');
  }
  const listener = await readOwnedListener(
    pid,
    join(state, 'control.sock'),
    cgroup,
  );
  const device = deviceNumber(volume.dev);
  if ((await readProcess(pid)).startTicks !== startTicks) {
    throw Error('Supervisor changed during identity collection');
  }
  return {
    bootId,
    pid,
    startTicks,
    cgroup,
    cgroupInode: String(cgroupInode),
    listener,
    device,
    revision,
  };
};

/** @param {unknown} value @returns {value is Record<string, unknown>} */
const isRecord = value =>
  value !== null && typeof value === 'object' && !Array.isArray(value);

/** @param {unknown} value */
const readTimings = value => {
  if (!isRecord(value)) throw Error('Invalid supervisor timings');
  return Object.fromEntries(
    Object.entries(value).map(([name, metric]) => {
      if (
        !isRecord(metric) ||
        typeof metric.count !== 'number' ||
        !Number.isInteger(metric.count) ||
        metric.count < 0 ||
        typeof metric.milliseconds !== 'number' ||
        !Number.isFinite(metric.milliseconds) ||
        metric.milliseconds < 0
      ) {
        throw Error('Invalid supervisor timing metric');
      }
      return [name, { count: metric.count, milliseconds: metric.milliseconds }];
    }),
  );
};

/**
 * @param {unknown} value
 * @param {Map<string, string>} [heapSizes]
 */
const projectStatus = (value, heapSizes) => {
  if (!isRecord(value) || !Array.isArray(value.workers))
    throw Error('Missing supervisor worker status');
  const timings = readTimings(value.timings);
  if (
    !Object.hasOwn(timings, 'wake') ||
    !Object.hasOwn(timings, 'delivery') ||
    !Object.hasOwn(timings, 'snapshot')
  ) {
    throw Error('Missing supervisor engine counters');
  }
  const workers = value.workers.map((/** @type {unknown} */ worker) => {
    if (
      !isRecord(worker) ||
      typeof worker.workerId !== 'string' ||
      typeof worker.awake !== 'boolean' ||
      typeof worker.journalLength !== 'number' ||
      !Number.isInteger(worker.journalLength) ||
      worker.journalLength < 0
    ) {
      throw Error('Invalid supervisor worker status');
    }
    const { workerId, awake, journalLength, pending } = worker;
    if (pending !== undefined && typeof pending !== 'boolean')
      throw Error('Invalid worker pending state');
    const heapBytes = heapSizes?.get(workerId);
    return {
      workerId,
      awake,
      journalLength,
      ...(pending === undefined ? {} : { pending }),
      ...(worker.timings === undefined
        ? {}
        : { timings: readTimings(worker.timings) }),
      ...(heapBytes === undefined ? {} : { heapBytes }),
    };
  });
  return { workers, timings };
};

// The guest benchmark imports the projection helpers without starting SES or
// loading the host control client.
const loadStatusControl = async () => {
  await import('@endo/init');
  const [{ connectLocalControl: connect }, { makeNodePowers }] =
    await Promise.all([
      import('../src/control/local-control.js'),
      import('../src/platform/node/powers.js'),
    ]);
  const { sockets, random } = makeNodePowers();
  return { connect, sockets, random };
};

/**
 * @template T
 * @param {() => Promise<T>} operation
 * @param {number} timeoutMs
 * @returns {Promise<T>}
 */
const withStatusTimeout = async (operation, timeoutMs) => {
  const error = Error('Local thix status command failed');
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let timer;
  /** @type {Promise<never>} */
  const expired = new Promise((_, reject) => {
    timer = setTimeout(() => reject(error), timeoutMs);
  });
  try {
    return await Promise.race([operation(), expired]);
  } catch {
    throw error;
  } finally {
    clearTimeout(timer);
  }
};

/**
 * @typedef {Pick<Awaited<ReturnType<typeof connectLocalControl>>, 'call' | 'close'>} StatusClient
 * @typedef {Awaited<ReturnType<typeof loadStatusControl>>} StatusControl
 */

/**
 * @template T
 * @param {string} state
 * @param {(read: () => Promise<unknown>) => Promise<T>} use
 * @param {() => Promise<Pick<StatusControl, 'sockets' | 'random'> & {
 *   connect: (...args: Parameters<typeof connectLocalControl>) => Promise<StatusClient>
 * }>} [load]
 * @param {number} [timeoutMs]
 * @returns {Promise<T>}
 */
const withStatusClient = async (
  state,
  use,
  load = loadStatusControl,
  timeoutMs = statusTimeoutMs,
) => {
  /** @type {SocketConnection | undefined} */
  let socket;
  /** @type {StatusClient | undefined} */
  let client;
  try {
    const { connect, sockets, random } = await withStatusTimeout(
      load,
      timeoutMs,
    );
    const active = await withStatusTimeout(
      () =>
        connect(
          {
            random,
            sockets: {
              ...sockets,
              connectPath: path => {
                socket = sockets.connectPath(path);
                return socket;
              },
            },
          },
          join(state, 'control.sock'),
        ),
      timeoutMs,
    );
    client = active;
    return await use(() =>
      withStatusTimeout(() => active.call('status'), timeoutMs),
    );
  } finally {
    await withStatusTimeout(async () => {
      try {
        client?.close();
      } finally {
        // Bootstrap can stall before connectLocalControl returns a client.
        // Drop the local socket even when client cleanup fails.
        await socket?.reader.return(undefined);
        await socket?.closed;
      }
    }, timeoutMs);
  }
};

/** @param {unknown} value */
const heapCandidates = value => {
  /** @type {Map<string, {ref: string, token: unknown, cut: unknown, journalLength: unknown, timings: unknown}>} */
  const candidates = new Map();
  const seen = new Set();
  if (!isRecord(value) || !Array.isArray(value.workers)) return candidates;
  for (const worker of value.workers) {
    if (!isRecord(worker) || typeof worker.workerId !== 'string') continue;
    const { workerId, awake, pending, pendingSnapshot, snapshot, timings } =
      worker;
    if (seen.has(workerId)) {
      candidates.delete(workerId);
      continue;
    }
    seen.add(workerId);
    if (
      awake !== false ||
      pending !== false ||
      pendingSnapshot !== undefined ||
      !isRecord(timings) ||
      !isRecord(snapshot)
    ) {
      continue;
    }
    const { ref, token, cut } = snapshot;
    if (
      typeof ref !== 'string' ||
      ref.length !== 64 ||
      !/^[0-9a-f]+$/.test(ref) ||
      (token !== undefined && typeof token !== 'string') ||
      (cut !== undefined &&
        (typeof cut !== 'number' || !Number.isInteger(cut) || cut < 0))
    ) {
      continue;
    }
    candidates.set(workerId, {
      ref,
      token,
      cut,
      journalLength: worker.journalLength,
      timings,
    });
  }
  return candidates;
};

/** @param {string} path */
const inspectHeapFile = async path => {
  try {
    return await lstat(path, { bigint: true });
  } catch (error) {
    if (/** @type {NodeJS.ErrnoException} */ (error).code !== 'ENOENT') {
      throw error;
    }
    return undefined;
  }
};

/**
 * @param {string} path
 * @param {(path: string) => Promise<{size: bigint, isFile: () => boolean} | undefined>} inspect
 */
const readHeapBytes = async (path, inspect) => {
  try {
    const file = await inspect(path);
    if (!file?.isFile() || file.size <= 0n) return undefined;
    const sidecars = await Promise.all(
      ['-wal', '-shm', '-journal'].map(suffix => inspect(path + suffix)),
    );
    if (sidecars.every(sidecar => sidecar === undefined)) {
      return file.size.toString();
    }
  } catch {
    // An inaccessible file or sidecar leaves the heap size unknown.
  }
  return undefined;
};

/**
 * @param {string} state
 * @param {'before' | 'after'} endpoint
 * @param {(state: string) => Promise<unknown>} read
 * @param {Parameters<typeof readHeapBytes>[1]} [inspect]
 */
const readStatusWithHeapBytes = async (
  state,
  endpoint,
  read,
  inspect = inspectHeapFile,
) => {
  // Keep the optional filesystem observations outside the status window.
  const earlier = await (endpoint === 'before'
    ? read(state).catch(() => undefined)
    : read(state));
  const candidates = heapCandidates(earlier);
  const sizes = await Promise.all(
    Array.from(candidates, async ([id, { ref }]) => {
      const path = join(state, 'heaps', 'snapshots', `${ref}.sqlite`);
      return /** @type {const} */ ([id, await readHeapBytes(path, inspect)]);
    }),
  );
  const later = await (endpoint === 'after'
    ? read(state).catch(() => undefined)
    : read(state));
  const current = heapCandidates(later);
  /** @type {Map<string, string>} */
  const stableSizes = new Map();
  for (const [id, size] of sizes) {
    if (
      size !== undefined &&
      isDeepStrictEqual(candidates.get(id), current.get(id))
    ) {
      stableSizes.set(id, size);
    }
  }
  return projectStatus(endpoint === 'before' ? later : earlier, stableSizes);
};

/** @param {string} state @param {number} pid @param {string} revisionFile @param {number} durationMs */
const sample = async (state, pid, revisionFile, durationMs) => {
  const fs = await statfs(cgroupMount, { bigint: true });
  if (fs.type !== 0x63677270n)
    throw Error('Expected cgroup v2 at /sys/fs/cgroup');
  const identity = await readIdentity(state, pid, revisionFile);
  const verifyIdentity = async () => {
    const current = await readIdentity(state, pid, revisionFile);
    if (!isDeepStrictEqual(identity, current))
      throw Error('Service identity changed during sampling');
  };
  const readCounters = async () => {
    const serviceBytes = parseServiceBytes(
      await readText(`${cgroupMount}${identity.cgroup}/io.stat`),
    );
    const block = await readText(`/sys/dev/block/${identity.device}/stat`);
    // Linux block stat field 7 is completed written sectors (in 512B units).
    const sectors = decimal(block.trim().split(/\s+/)[6]);
    const monotonicNs = process.hrtime.bigint().toString();
    return { serviceBytes, sectors, at: new Date().toISOString(), monotonicNs };
  };
  return withStatusClient(state, async read => {
    // Status brackets the sequential kernel samples so its counts cover the window.
    const beforeStatus = await readStatusWithHeapBytes(state, 'before', read);
    await verifyIdentity();
    const before = {
      identity,
      status: beforeStatus,
      ...(await readCounters()),
    };
    await verifyIdentity();

    const deadline = BigInt(before.monotonicNs) + BigInt(durationMs) * nsPerMs;
    for (
      let remaining = deadline - process.hrtime.bigint();
      remaining > 0n;
      remaining = deadline - process.hrtime.bigint()
    ) {
      await delay(Number((remaining + nsPerMs - 1n) / nsPerMs));
    }

    await verifyIdentity();
    const afterCounters = await readCounters();
    await verifyIdentity();
    const after = {
      identity,
      status: await readStatusWithHeapBytes(state, 'after', read),
      ...afterCounters,
    };
    await verifyIdentity();
    return { durationMs, before, after };
  });
};

/** @param {string[]} args */
const main = async args => {
  const [state, pid, revisionFile, durationMs] = args;
  const processId = Number(pid);
  const duration = Number(durationMs);
  if (
    args.length !== 4 ||
    !state ||
    !revisionFile ||
    !/^\d+$/.test(pid) ||
    processId < 1 ||
    processId > 0x7fffffff ||
    !/^\d+$/.test(durationMs) ||
    duration < 1 ||
    duration > 0x7fffffff // Maximum delay supported by Node timers.
  ) {
    throw Error(
      'Usage: node sample-ironhorse-service.mjs STATE PID REVISION_FILE DURATION_MS',
    );
  }
  if (process.platform !== 'linux')
    throw Error('Service sampling requires Linux');
  const result = await sample(
    resolve(state),
    processId,
    resolve(revisionFile),
    duration,
  );
  process.stdout.write(`${JSON.stringify(result)}\n`);
};

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(resolve(process.argv[1])).href
) {
  try {
    await main(process.argv.slice(2));
  } catch (error) {
    process.stderr.write(`${/** @type {Error} */ (error).message}\n`);
    process.exitCode = 1;
  }
}

export default Object.freeze({
  belongsToSupervisor,
  deviceNumber,
  parseCgroup,
  parseListener,
  parseServiceBytes,
  parseProcess,
  projectStatus,
  readStatusWithHeapBytes,
  withStatusClient,
});
