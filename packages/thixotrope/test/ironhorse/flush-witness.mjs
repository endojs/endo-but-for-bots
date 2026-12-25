// @ts-check
import { ok, strictEqual } from 'node:assert';
import {
  readdirSync,
  readFileSync,
  readlinkSync,
  statSync,
  writeFileSync,
  writeSync,
} from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';

const tracing = '/sys/kernel/tracing';
const traceEvents = harden([
  'syscalls/sys_enter_fsync',
  'syscalls/sys_exit_fsync',
  'syscalls/sys_enter_fdatasync',
  'syscalls/sys_exit_fdatasync',
  'ext4/ext4_sync_file_enter',
  'ext4/ext4_sync_file_exit',
  'block/block_bio_queue',
  'block/block_rq_issue',
  'block/block_rq_complete',
  'jbd2/jbd2_start_commit',
  'jbd2/jbd2_end_commit',
  'kprobes/ih_jbd2_wait',
]);

/**
 * @param {string} path
 * @param {string} value
 */
const setTrace = (path, value) => writeFileSync(join(tracing, path), value);

const enableTrace = () => {
  setTrace('tracing_on', '0');
  setTrace('current_tracer', 'nop');
  setTrace('trace_clock', 'mono');
  setTrace('events/enable', '0');
  setTrace(
    'kprobe_events',
    'p:ih_jbd2_wait jbd2_log_wait_commit transaction=$arg2:u32\n',
  );
  for (const event of traceEvents) setTrace(`events/${event}/enable`, '1');
  setTrace('trace', '');
  setTrace('tracing_on', '1');
};

/**
 * @param {number} pid
 * @param {number} [tid]
 */
const taskState = (pid, tid = pid) =>
  /^State:\s+([A-Z])\b/m.exec(
    readFileSync(`/proc/${pid}/task/${tid}/status`, 'utf8'),
  )?.[1];

/** @param {number} pid */
const waitForStop = async pid => {
  await null;
  const deadline = performance.now() + 1000;
  while (taskState(pid) !== 'T') {
    ok(performance.now() < deadline, `Task ${pid} did not stop`);
    // eslint-disable-next-line no-await-in-loop
    await delay(5);
  }
};

const readTrace = () => {
  const text = readFileSync(join(tracing, 'trace'), 'utf8');
  const count = /entries-in-buffer\/entries-written:\s*(\d+)\/(\d+)/.exec(text);
  ok(count && count[1] === count[2], 'Linux trace lost events');
  return text.split('\n').filter(line => line && !line.startsWith('#'));
};

/**
 * @param {number} pid
 * @param {string} wal
 */
const blockedWalTask = (pid, wal) => {
  const taskRoot = `/proc/${pid}/task`;
  const tasks = readdirSync(taskRoot).map(name => {
    const tid = Number(name);
    const task = join(taskRoot, name);
    const state = taskState(pid, tid);
    const syscallRaw = readFileSync(`${task}/syscall`, 'utf8').trim();
    const [number, fdArg] = syscallRaw.split(/\s+/);
    // ARM64 syscall numbers. SQLite may build fdatasync as an alias for fsync.
    const syscall =
      number === '82' ? 'fsync' : number === '83' ? 'fdatasync' : undefined;
    const fd = Number(fdArg);
    const file =
      syscall && Number.isInteger(fd) && fd >= 0
        ? readlinkSync(`${task}/fd/${fd}`)
        : undefined;
    return { tid, task, state, syscallRaw, syscall, fd, file };
  });
  const matching = tasks.filter(task => task.file === wal);
  const diagnostics = JSON.stringify(tasks);
  strictEqual(matching.length, 1, `Expected one WAL sync task: ${diagnostics}`);
  const { tid, task, state, syscallRaw, syscall, fd } = matching[0];
  ok(
    syscall && state === 'D',
    `WAL sync task is not sleeping in the kernel: ${diagnostics}`,
  );
  const wchan = readFileSync(`${task}/wchan`, 'utf8').trim();
  const stack = readFileSync(`${task}/stack`, 'utf8').trim().split('\n');
  ok(
    stack.some(frame => frame.includes('ext4_sync_file')),
    `WAL sync missing from kernel stack: ${stack.join('\n')}`,
  );
  return { tid, fd, syscall, syscallRaw, state, wchan, stack };
};

/**
 * @param {object} options
 * @param {number} options.pid
 * @param {number} options.daemonPid
 * @param {string} options.wal
 * @param {string} options.sqliteTracePath
 * @param {number} options.flags
 * @param {boolean} options.release
 */
export const observeWalFlush = async ({
  pid,
  daemonPid,
  wal,
  sqliteTracePath,
  flags,
  release,
}) => {
  await waitForStop(daemonPid);
  strictEqual(taskState(pid), 'T', 'SQLite writer is not stopped before sync');
  const device = readFileSync('/sys/block/vda/dev', 'utf8').trim();
  const disk = statSync('/dev/vda', { bigint: true });
  const file = statSync(wal, { bigint: true });
  ok(
    file.isFile() && file.dev === disk.rdev && /^\d+:\d+$/.test(device),
    'WAL is not on /dev/vda',
  );
  const inode = String(file.ino);
  const before = readFileSync(sqliteTracePath, 'utf8');
  strictEqual(readlinkSync('/proc/self/fd/0'), '/dev/console');
  const lines = createInterface({
    input: process.stdin,
    terminal: false,
    crlfDelay: Infinity,
  });
  const commands = lines[Symbol.asyncIterator]();
  try {
    writeSync(1, 'IH-FLUSH ready\n');
    const go = await commands.next();
    const tag = /^GO ([0-9a-f]{16})$/.exec(go.value ?? '')?.[1];
    ok(tag, 'Missing flush control tag');
    enableTrace();
    process.kill(pid, 'SIGCONT');
    // Wait for guest submission before entering the monitor's blocking wait.
    const deadline = performance.now() + 3000;
    const issue = `block_rq_issue: ${device.replace(':', ',')} FF `;
    while (!readTrace().some(line => line.includes(issue))) {
      ok(performance.now() < deadline, 'Missing guest flush request');
      // eslint-disable-next-line no-await-in-loop
      await delay(5);
    }
    writeSync(1, 'IH-FLUSH entering\n');
    strictEqual((await commands.next()).value, `HELD ${tag}`);
    setTrace('tracing_on', '0');
    const trace = readTrace();
    let syncing;
    try {
      syncing = blockedWalTask(pid, wal);
      strictEqual(
        taskState(daemonPid),
        'T',
        'Daemon resumed before the flush observation',
      );
      strictEqual(
        readFileSync(sqliteTracePath, 'utf8'),
        before,
        'Native WAL sync already returned',
      );
    } catch (cause) {
      throw Error(`Could not attribute WAL flush:\n${trace.join('\n')}`, {
        cause,
      });
    }
    const pending = {
      tag,
      pid,
      ...syncing,
      wal,
      device,
      inode,
      trace,
    };
    writeSync(1, `IH-PENDING ${JSON.stringify(pending)}\n`);
    if (!release) return undefined;

    strictEqual((await commands.next()).value, `RESUME ${tag}`);
    await waitForStop(pid);
    strictEqual(taskState(daemonPid), 'T', 'Daemon resumed after the flush');
    const after = readFileSync(sqliteTracePath, 'utf8');
    ok(after.startsWith(before), 'SQLite trace was overwritten');
    const additional = after.slice(before.length).trim().split('\n');
    strictEqual(additional.length, 1, 'Expected one native WAL sync result');
    const result = JSON.parse(additional[0]);
    ok(
      result.role === 'wal' &&
        result.op === 'sync' &&
        result.commit === true &&
        result.armed === true &&
        result.rc === 0 &&
        result.flags === flags,
      'The native WAL sync did not complete successfully',
    );
    return result;
  } finally {
    lines.close();
  }
};
harden(observeWalFlush);
