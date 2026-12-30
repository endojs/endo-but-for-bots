// @ts-check

/* global Buffer, clearTimeout, process, setTimeout */

import { makeError, q, X } from '@endo/errors';
import { makePromiseKit } from '@endo/promise-kit';

/**
 * Child-process helpers shared by the backend drivers.
 *
 * Both drivers shell out to short-lived control commands (`--version`
 * probes, `podman create`, `pasta`, `nft -f`) and both adapt the Node
 * streams of a long-lived child onto the `DriverProcess` contract. The
 * helpers live here rather than in each driver so the deadline policy
 * that the lifecycle depends on cannot be applied to one backend and
 * forgotten on the other, as it was when each driver carried its own
 * copy.
 */

/**
 * Start a control command with separate outcome and native lifetime evidence.
 * Timeout, cancellation, and error can reject result before closed settles.
 * The host owner must retain the command until closed; neither a rejected
 * result nor accepted SIGKILL proves the child has been reaped.
 *
 * closed covers this direct child and its stdio, not arbitrary descendants or
 * remote engine work. wasInterrupted records a requested termination, not proof
 * of its effect; drivers must preserve uncertain effects for reconciliation.
 * hasChild records whether spawn returned a child handle. False proves that
 * this attempt acquired none; true does not prove that native startup succeeded.
 *
 * @param {typeof import('child_process')} cpModule
 * @param {string} command
 * @param {string[]} args
 * @param {{ timeoutMs?: number, cancelled?: import('@endo/cancel').Cancelled, isCancelled?: import('@endo/cancel').IsCancelled, env?: Readonly<Record<string,string>> }} [options]
 */
export const startControlCommand = (cpModule, command, args, options = {}) => {
  const { timeoutMs, cancelled, isCancelled, env } = options;
  /** @type {ReturnType<typeof makePromiseKit<{ code: number | null; signal: string | null; stdout: string; stderr: string }>>} */
  const outcome = makePromiseKit();
  /** @type {ReturnType<typeof makePromiseKit<void>>} */
  const closure = makePromiseKit();
  /** @type {import('child_process').ChildProcess | undefined} */
  let child;
  let settled = false;
  let exited = false;
  let closed = false;
  let interrupted = false;
  /** @type {Buffer[]} */
  const stdoutChunks = [];
  /** @type {Buffer[]} */
  const stderrChunks = [];
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let deadline;
  const release = () => {
    settled = true;
    if (deadline !== undefined) clearTimeout(deadline);
    stdoutChunks.length = 0;
    stderrChunks.length = 0;
  };
  /** @param {Error} error */
  const fail = error => {
    if (settled) return;
    release();
    outcome.reject(error);
  };
  /** @param {Error} [reason] */
  const abort = (
    reason = makeError(X`${q(command)} control command aborted`),
  ) => {
    if (closed) return;
    fail(reason);
    // Node can retain pid after exit while inherited pipes remain open. Never
    // signal that stale identity; closure still waits for the pipes to settle.
    if (child !== undefined && !exited) {
      interrupted = true;
      try {
        child.kill('SIGKILL');
      } catch {
        // Failure is not a release. The owner still has the unresolved closure.
      }
    }
  };
  const control = harden({
    result: outcome.promise,
    closed: closure.promise,
    abort,
    wasInterrupted: () => interrupted,
    hasChild: () => child !== undefined,
  });
  if (isCancelled?.()) {
    fail(makeError(X`${q(command)} control command aborted`));
    closed = true;
    closure.resolve(undefined);
    return control;
  }
  try {
    child = cpModule.spawn(command, args, {
      stdio: 'pipe',
      ...(env ? { env } : {}),
    });
  } catch (error) {
    fail(/** @type {Error} */ (error));
    closed = true; // No child was acquired.
    closure.resolve(undefined);
    return control;
  }
  child.stdout?.on('data', chunk => {
    if (!settled) stdoutChunks.push(chunk);
  });
  child.stderr?.on('data', chunk => {
    if (!settled) stderrChunks.push(chunk);
  });
  child.once('error', fail);
  child.once('exit', () => {
    exited = true;
  });
  child.once('close', (code, signal) => {
    closed = true;
    if (!settled) {
      outcome.resolve({
        code,
        signal,
        stdout: Buffer.concat(stdoutChunks).toString('utf8'),
        stderr: Buffer.concat(stderrChunks).toString('utf8'),
      });
      release();
    }
    closure.resolve(undefined);
  });
  if (timeoutMs !== undefined) {
    deadline = setTimeout(
      () =>
        abort(
          makeError(
            X`${q(command)} control command timed out after ${q(timeoutMs)}ms`,
          ),
        ),
      timeoutMs,
    );
    if (typeof deadline.unref === 'function') deadline.unref();
  }
  if (cancelled !== undefined) {
    void cancelled.catch(() => abort());
  }
  return control;
};
harden(startControlCommand);

/**
 * Collect a command outcome. Callers that own resources the command can create
 * must use startControlCommand and retain its separate closure evidence.
 * A deadline bounds result settlement, not child or descendant lifetime.
 *
 * @param {typeof import('child_process')} cpModule
 * @param {string} command
 * @param {string[]} args
 * @param {Parameters<typeof startControlCommand>[3]} [options]
 */
export const spawnAndCollect = (cpModule, command, args, options = {}) =>
  startControlCommand(cpModule, command, args, options).result;
harden(spawnAndCollect);

/**
 * Wrap a Node `Readable` stream as a single-use async iterable of
 * `Uint8Array` chunks.  Each `[Symbol.asyncIterator]()` call returns
 * the SAME underlying stream iterator — Node streams are not
 * re-iterable.  The factory's reader-ref adapter consumes the
 * iterator exactly once.
 *
 * @param {NodeJS.ReadableStream | null} stream
 * @returns {AsyncIterable<Uint8Array> | null}
 */
export const readableToAsyncIterable = stream => {
  if (stream === null || stream === undefined) return null;
  /** @type {AsyncIterableIterator<Uint8Array> | null} */
  let cached = null;
  return {
    [Symbol.asyncIterator]() {
      if (cached === null) {
        cached = /** @type {any} */ (stream)[Symbol.asyncIterator]();
      }
      return /** @type {AsyncIterableIterator<Uint8Array>} */ (cached);
    },
  };
};
harden(readableToAsyncIterable);

/**
 * Terminate a detached child's whole process group.
 *
 * Drivers that spawn with `detached: true` own a distinct host process
 * group, so one negative-pid signal reaches the launcher, the sandbox
 * binary, and every descendant. `ESRCH` means the group is already
 * gone, which is the success case for a termination path; anything else
 * is a live failure the supervisor must see.
 *
 * The group is signaled whether or not its leader is still alive. A
 * process group outlives its leader: it exists until its last member
 * exits, and the kernel keeps the pgid reserved for exactly that long, so
 * a signal aimed at the group of a reaped leader reaches the members the
 * leader left behind and nothing else. Those orphans are what this
 * function is for. bwrap leaves one when its outer process dies on
 * SIGTERM before the namespace init has bound its lifetime to it with
 * `--die-with-parent`: a pid namespace's init takes no signal from the
 * host but SIGKILL and SIGSTOP, so the init sleeps on, reparented to pid
 * 1, with the leader's pid as its pgid, until the group is killed.
 *
 * An earlier version declined to signal once Node had reaped the leader,
 * so that a pgid the kernel had since handed to an unrelated group could
 * not be hit. That made every escalation past a dead leader a no-op,
 * which is how the orphans above survived. The reuse it guarded against
 * needs the group to be empty already, the pid space to wrap around
 * within the one grace period the supervisor allows after the leader's
 * exit, and the new holder of the pid to have made itself a group leader
 * (a pid that leads no group answers `ESRCH`). The supervisor's bounded
 * reap wait is what keeps that window short.
 *
 * `child.pid` is `undefined` when the spawn itself failed; there is no
 * group to signal then, and returning normally matches `ESRCH`: the
 * caller's desired end state already holds.
 *
 * @param {import('child_process').ChildProcess} child
 * @param {NodeJS.Signals | number} signal
 * @returns {void}
 */
export const killProcessGroup = (child, signal) => {
  const { pid } = child;
  if (pid === undefined) return;
  try {
    process.kill(-pid, signal);
  } catch (e) {
    const err = /** @type {Error & { code?: string }} */ (e);
    if (err.code !== 'ESRCH') throw err;
  }
};
harden(killProcessGroup);
