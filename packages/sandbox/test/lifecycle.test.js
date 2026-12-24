// @ts-check

import test from '@endo/ses-ava/prepare-endo.js';
import { makeCancelKit } from '@endo/cancel';
import { E } from '@endo/eventual-send';
import { iterateBytesReader } from '@endo/exo-stream/iterate-bytes-reader.js';
import { iterateBytesWriter } from '@endo/exo-stream/iterate-bytes-writer.js';
import { makePromiseKit } from '@endo/promise-kit';

import { clearTimeout, setTimeout } from 'node:timers';

import { makeSandboxFactory } from '../src/factory.js';

const lifecycleDetails = harden({
  lifecycle: harden({ available: true }),
});

const scratchProvider = harden({
  provideScratchMount: async () => {
    throw new Error('scratch not needed by lifecycle fixtures');
  },
  provideHostPath: async () => {
    throw new Error('mount resolution not needed by lifecycle fixtures');
  },
});

// Every test here guards the kill-and-reap state machine against a hang, so
// each carries this per-test timeout and fails with a readable error long
// before AVA's two-minute file timeout would abandon the worker. It is a hang
// guard, not a speed bound: the grace fixture below keeps every test off the
// production grace timers, yet a loaded CI runner (the macOS matrix cells
// most of all) has stretched tests that take a tenth of a second here past
// six seconds.
const HANG_GUARD_MS = 20_000;

// The factory's grace periods, mirrored from factory.js so a test can assert
// which grace an escalation waited out.
const KILL_GRACE_MS = 1000;
const DRAIN_GRACE_MS = 250;

const makeByteSource = () => {
  /** @type {Uint8Array[]} */
  const queue = [];
  let ended = false;
  /** @type {Error | undefined} */
  let failure;
  /** @type {(() => void) | undefined} */
  let wake;

  const notify = () => {
    const waiter = wake;
    wake = undefined;
    waiter?.();
  };

  /** @type {AsyncIterableIterator<Uint8Array>} */
  const source = {
    async next() {
      await null;
      for (;;) {
        const value = queue.shift();
        if (value !== undefined) return harden({ done: false, value });
        if (failure !== undefined) throw failure;
        if (ended) return harden({ done: true, value: undefined });
        // eslint-disable-next-line no-await-in-loop
        await new Promise(resolve => {
          wake = () => resolve(undefined);
        });
      }
    },
    [Symbol.asyncIterator]() {
      return source;
    },
  };

  return harden({
    source,
    push: bytes => {
      queue.push(new Uint8Array(bytes));
      notify();
    },
    end: () => {
      ended = true;
      notify();
    },
    fail: error => {
      failure = error;
      notify();
    },
  });
};

/**
 * @typedef {(ms: number) => { promise: Promise<void>, cancel: () => void }} MakeDelay
 */

/**
 * Stand in for the factory's grace timers.
 *
 * The production delay sleeps for the real kill and drain grace on an
 * unreferenced timer. Here a grace elapses on the next macrotask turn, so an
 * escalation past a refused soft kill or a never-ending stream costs a test
 * no wall-clock time, and the timer is referenced. That reference matters
 * when AVA's own timeout fires mid-escalation: it clears the one referenced
 * timer the test still holds and runs the teardown, and a worker whose only
 * remaining work is unreferenced timers exits before the teardown's kill
 * path settles, which AVA reports as a test remaining rather than as a
 * failure with a reason. Each requested grace is recorded so a test can
 * assert which one an escalation waited out.
 */
const makeGraceFixture = () => {
  /** @type {number[]} */
  const requested = [];
  /** @type {MakeDelay} */
  const makeDelay = ms => {
    requested.push(ms);
    /** @type {ReturnType<typeof setTimeout>} */
    let timer;
    /** @type {Promise<void>} */
    const promise = new Promise(resolve => {
      timer = setTimeout(resolve, 0);
    });
    return harden({ promise, cancel: () => clearTimeout(timer) });
  };
  return harden({ makeDelay, requested: () => harden([...requested]) });
};

/**
 * @param {{ spawnGate?: Promise<unknown>, afterAdmission?: () => void, softRefuse?: boolean, brokenSignals?: boolean, ignoreSignals?: boolean, teardown?: () => Promise<void>, lifecycle?: boolean, context?: any, scratchProvider?: any, makeDelay?: MakeDelay, stdin?: { write: (chunk: Uint8Array) => Promise<void>, close: () => Promise<void> } }} [options]
 */
const makeDriverFixture = (options = {}) => {
  const grace = makeGraceFixture();
  const stdout = makeByteSource();
  const stderr = makeByteSource();
  const exit = makePromiseKit();
  /** @type {(string | number)[]} */
  const signals = [];
  let spawnCalls = 0;
  let prepareCalls = 0;
  let teardownCalls = 0;
  let admissionAborts = 0;
  let exited = false;
  let stopping = false;

  const driver = harden({
    name: /** @type {const} */ ('bwrap'),
    probe: async () =>
      harden({
        available: true,
        ...(options.lifecycle === false ? {} : { details: lifecycleDetails }),
      }),
    prepareSlice: async () => {
      prepareCalls += 1;
      return harden({});
    },
    /**
     * @param {unknown} _slice
     * @param {string[]} _argv
     * @param {object} _opts
     * @param {import('../src/types.js').DriverSpawnControls} [controls]
     */
    spawn: async (_slice, _argv, _opts, controls) => {
      await null;
      spawnCalls += 1;
      controls?.cancelled?.catch(() => {
        admissionAborts += 1;
      });
      if (options.spawnGate !== undefined) await options.spawnGate;
      if (stopping) throw Error('driver is stopping');
      if (options.afterAdmission !== undefined)
        queueMicrotask(options.afterAdmission);
      return harden({
        pid: 1234,
        stdin: null,
        // The real drivers expose stdin as closures rather than a stream,
        // and only when the spawn kept it open.
        ...(options.stdin
          ? { writeStdin: options.stdin.write, closeStdin: options.stdin.close }
          : {}),
        stdout: stdout.source,
        stderr: stderr.source,
        wait: () => exit.promise,
        kill: async signal => {
          const actual = signal ?? 'SIGTERM';
          signals.push(actual);
          if (options.brokenSignals === true) {
            throw new Error(`synthetic backend signal failure (${actual})`);
          }
          if (
            !exited &&
            !options.ignoreSignals &&
            (actual === 'SIGKILL' ||
              actual === 9 ||
              options.softRefuse !== true)
          ) {
            exited = true;
            exit.resolve(harden({ code: null, signal: String(actual) }));
          }
        },
      });
    },
    teardown: async () => {
      stopping = true;
      teardownCalls += 1;
      if (options.teardown) await options.teardown();
      else if (options.brokenSignals) throw Error('synthetic teardown failure');
      exited = true;
      exit.resolve(harden({ code: null, signal: 'SIGKILL' }));
    },
  });

  const factory = makeSandboxFactory(
    {
      drivers: harden([driver]),
      scratchProvider: options.scratchProvider ?? scratchProvider,
      context: options.context,
    },
    { makeDelay: options.makeDelay ?? grace.makeDelay },
  );

  return harden({
    factory,
    stdout,
    stderr,
    signals: () => harden([...signals]),
    finish: (status = harden({ code: 0, signal: null })) => {
      if (!exited) {
        exited = true;
        exit.resolve(status);
      }
    },
    counts: () => harden({ spawnCalls, prepareCalls, teardownCalls }),
    admissionAborts: () => admissionAborts,
    exitStatus: () => exit.promise,
    graces: grace.requested,
    failWait: error => exit.reject(error),
  });
};

const makeHandle = fixture =>
  E(fixture.factory).make(
    harden({ rootfs: { kind: 'host-bind' }, network: 'none' }),
  );

const collectReader = async reader => {
  await null;
  /** @type {Uint8Array[]} */
  const chunks = [];
  let error;
  try {
    for await (const chunk of iterateBytesReader(reader)) chunks.push(chunk);
  } catch (e) {
    error = /** @type {Error} */ (e);
  }
  return harden({ chunks: harden(chunks), error });
};

test('timeout cancels pending admission and reaps a late arrival', async t => {
  t.timeout(HANG_GUARD_MS);
  const gate = makePromiseKit();
  const fixture = makeDriverFixture({ spawnGate: gate.promise });
  const handle = await makeHandle(fixture);
  t.teardown(() => E(handle).dispose());
  await t.throwsAsync(
    E(handle).spawn(harden(['/bin/true']), harden({ timeoutMs: 10 })),
    {
      message: /timed out/,
    },
  );
  t.is(fixture.admissionAborts(), 1);
  gate.resolve(undefined);
  t.deepEqual(await fixture.exitStatus(), { code: null, signal: 'SIGKILL' });
  t.deepEqual(fixture.signals(), ['SIGKILL']);
});

test('stdin is an exo-stream writer driven with iterateBytesWriter', async t => {
  t.timeout(HANG_GUARD_MS);
  /** @type {string[]} */
  const written = [];
  let closes = 0;
  const fixture = makeDriverFixture({
    stdin: {
      write: async chunk => {
        written.push(new TextDecoder().decode(chunk));
      },
      close: async () => {
        closes += 1;
      },
    },
  });
  const handle = await makeHandle(fixture);
  const proc = await E(handle).spawn(harden(['/bin/cat']));
  // The bytes cross as base64 over the exo-stream protocol, so a caller in
  // another vat can feed the process; a raw Uint8Array is not passable.
  const writer = iterateBytesWriter(E(proc).stdin(), { buffer: 0 });
  t.deepEqual(await writer.next(new TextEncoder().encode('ping-')), {
    done: false,
    value: undefined,
  });
  await writer.next(new TextEncoder().encode('pong'));
  await writer.return();
  t.deepEqual(written, ['ping-', 'pong']);
  t.is(closes, 1);
  fixture.stdout.end();
  fixture.stderr.end();
  fixture.finish();
  t.deepEqual(await E(proc).wait(), { code: 0, signal: null });
});

test('a process spawned without a writable stdin rejects every write', async t => {
  t.timeout(HANG_GUARD_MS);
  const fixture = makeDriverFixture();
  const handle = await makeHandle(fixture);
  const proc = await E(handle).spawn(harden(['/bin/true']));
  const writer = iterateBytesWriter(E(proc).stdin(), { buffer: 0 });
  // Rejected, not silently dropped: the caller must learn its bytes went
  // nowhere.
  await t.throwsAsync(() => writer.next(new TextEncoder().encode('x')), {
    message: /stdin is not writable/,
  });
  fixture.stdout.end();
  fixture.stderr.end();
  fixture.finish();
  t.deepEqual(await E(proc).wait(), { code: 0, signal: null });
});

test('termination after admission resolves still rejects unsettled spawn', async t => {
  t.timeout(HANG_GUARD_MS);
  const gate = makePromiseKit();
  /** @type {import('../src/types.js').SandboxHandle} */
  let handle;
  const fixture = makeDriverFixture({
    spawnGate: gate.promise,
    // This local Exo call starts disposal synchronously in the stub's
    // post-admission microtask, before the driver's promise reactions run.
    afterAdmission: () => void (/** @type {any} */ (handle).dispose()),
  });
  handle = await makeHandle(fixture);

  const spawned = E(handle).spawn(harden(['/bin/true']));
  await null;
  // Resolve admission and initiate disposal in the same turn, before the
  // spawn() continuation can settle its promise.
  gate.resolve(undefined);
  await t.throwsAsync(() => spawned, { message: /disposed/ });
  // The spawn rejects as soon as termination is observed; the reap, and
  // with it the group SIGKILL that follows the honored SIGTERM, runs on
  // in the background under the disposal that started it.
  await E(handle).dispose();
  t.deepEqual(fixture.signals(), ['SIGTERM', 'SIGKILL']);
  t.deepEqual(await fixture.exitStatus(), { code: null, signal: 'SIGTERM' });
});

test('a never-resolving driver admission cannot hold up disposal', async t => {
  t.timeout(HANG_GUARD_MS);
  const never = new Promise(() => undefined);
  const fixture = makeDriverFixture({ spawnGate: never });
  const handle = await makeHandle(fixture);

  const spawned = E(handle).spawn(harden(['/bin/true']));
  spawned.catch(() => undefined);
  await null;
  await E(handle).dispose();
  t.is(fixture.admissionAborts(), 1);
  await t.throwsAsync(() => spawned, { message: /disposed/ });
  t.deepEqual(fixture.signals(), []);
});

test('a never-resolving driver admission still honours the timeout', async t => {
  t.timeout(HANG_GUARD_MS);
  const never = new Promise(() => undefined);
  const fixture = makeDriverFixture({ spawnGate: never });
  const handle = await makeHandle(fixture);
  t.teardown(() => E(handle).dispose());

  await t.throwsAsync(
    () => E(handle).spawn(harden(['/bin/true']), harden({ timeoutMs: 25 })),
    { message: /timed out/ },
  );
  t.is(fixture.admissionAborts(), 1);
});

test('dispose admitted before spawn prevents the driver call', async t => {
  t.timeout(HANG_GUARD_MS);
  const fixture = makeDriverFixture();
  const handle = await makeHandle(fixture);
  await E(handle).dispose();
  await t.throwsAsync(() => E(handle).spawn(harden(['/bin/true'])), {
    message: /disposed/,
  });
  t.is(fixture.counts().spawnCalls, 0);
  t.is(fixture.counts().teardownCalls, 1);
});

test('disposal and cancellation are idempotent', async t => {
  t.timeout(HANG_GUARD_MS);
  const fixture = makeDriverFixture();
  const handle = await makeHandle(fixture);
  const proc = await E(handle).spawn(harden(['/bin/sleep', 'forever']));
  await Promise.all([
    E(proc).kill(),
    E(proc).kill(),
    E(handle).dispose(),
    E(handle).dispose(),
  ]);
  t.deepEqual(fixture.signals(), ['SIGTERM', 'SIGKILL']);
  t.is(fixture.counts().teardownCalls, 1);
});

test('owner cancellation disposes children and stops new handles', async t => {
  t.timeout(HANG_GUARD_MS);
  const { cancelled, cancel } = makeCancelKit();
  const fixture = makeDriverFixture({
    context: harden({ whenCancelled: () => cancelled }),
  });
  const handle = await makeHandle(fixture);
  const proc = await E(handle).spawn(harden(['/bin/sleep', 'forever']));
  cancel(new Error('owner died'));
  await t.throwsAsync(() => E(proc).wait(), { message: /disposed/ });
  await t.throwsAsync(() => makeHandle(fixture), {
    message: /owner has been cancelled/,
  });
  t.deepEqual(fixture.signals(), ['SIGTERM', 'SIGKILL']);
  t.is(fixture.counts().teardownCalls, 1);
});

test('stdout and stderr stay separate and preserve split UTF-8', async t => {
  t.timeout(HANG_GUARD_MS);
  const fixture = makeDriverFixture();
  const handle = await makeHandle(fixture);
  t.teardown(() => E(handle).dispose());
  const proc = await E(handle).spawn(
    harden(['/bin/fake']),
    harden({ stdoutByteLimit: 8n, stderrByteLimit: 8n }),
  );
  const euro = new TextEncoder().encode('€');
  fixture.stdout.push(euro.subarray(0, 1));
  fixture.stdout.push(euro.subarray(1));
  fixture.stderr.push(new TextEncoder().encode('err'));
  fixture.stdout.end();
  fixture.stderr.end();
  fixture.finish();

  const [stdout, stderr, status] = await Promise.all([
    collectReader(await E(proc).stdout()),
    collectReader(await E(proc).stderr()),
    E(proc).wait(),
  ]);
  const decoder = new TextDecoder();
  const stdoutText = stdout.chunks
    .map((chunk, index) =>
      decoder.decode(chunk, { stream: index < stdout.chunks.length - 1 }),
    )
    .join('');
  t.is(stdoutText, '€');
  t.is(new TextDecoder().decode(stderr.chunks[0]), 'err');
  t.deepEqual(status, { code: 0, signal: null });
});

test('unconsumed tiny-chunk output coalesces into bounded blocks', async t => {
  t.timeout(HANG_GUARD_MS);
  const fixture = makeDriverFixture();
  const handle = await makeHandle(fixture);
  t.teardown(() => E(handle).dispose());
  const proc = await E(handle).spawn(harden(['/bin/fake']));

  // Adversarial source: one byte per chunk, nobody consuming. The eager
  // pump must coalesce rather than retain one queue entry per chunk.
  const total = 10_000;
  for (let i = 0; i < total; i += 1) {
    fixture.stdout.push(new Uint8Array([i % 256]));
  }
  fixture.stdout.end();
  fixture.stderr.end();
  fixture.finish();

  // Waiting first lets the pump drain the source before any consumer
  // attaches, so the chunk count below observes the retained queue.
  t.deepEqual(await E(proc).wait(), { code: 0, signal: null });
  const stdout = await collectReader(await E(proc).stdout());
  const blockSize = 64 * 1024;
  t.is(
    stdout.chunks.reduce((sum, chunk) => sum + chunk.length, 0),
    total,
  );
  t.true(
    stdout.chunks.length <= Math.ceil(total / blockSize) + 1,
    `retained structure must stay bounded; got ${stdout.chunks.length} chunks`,
  );
  const bytes = new Uint8Array(total);
  let offset = 0;
  for (const chunk of stdout.chunks) {
    bytes.set(chunk, offset);
    offset += chunk.length;
  }
  t.is(bytes[0], 0);
  t.is(bytes[total - 1], (total - 1) % 256);
});

test('reaching one output cap kills and reaps before settlement', async t => {
  t.timeout(HANG_GUARD_MS);
  const fixture = makeDriverFixture({ softRefuse: true });
  const handle = await makeHandle(fixture);
  t.teardown(() => E(handle).dispose());
  const proc = await E(handle).spawn(
    harden(['/bin/fake']),
    harden({ stdoutByteLimit: 4n, stderrByteLimit: 100n }),
  );
  const stdoutResult = collectReader(await E(proc).stdout());
  const stderrResult = collectReader(await E(proc).stderr());
  fixture.stderr.push(new TextEncoder().encode('independent'));
  fixture.stderr.end();
  fixture.stdout.push(new TextEncoder().encode('1234'));

  await t.throwsAsync(() => E(proc).wait(), {
    message: /stdout.*byte limit/,
  });
  const [stdout, stderr] = await Promise.all([stdoutResult, stderrResult]);
  t.is(
    stdout.chunks.reduce((sum, chunk) => sum + chunk.length, 0),
    4,
  );
  t.is(new TextDecoder().decode(stderr.chunks[0]), 'independent');
  t.deepEqual(fixture.signals(), ['SIGTERM', 'SIGKILL']);
});

test('reader rejection uses the same kill-and-reap path', async t => {
  t.timeout(HANG_GUARD_MS);
  const fixture = makeDriverFixture();
  const handle = await makeHandle(fixture);
  t.teardown(() => E(handle).dispose());
  const proc = await E(handle).spawn(harden(['/bin/fake']));
  fixture.stdout.fail(new Error('synthetic pipe failure'));
  fixture.stderr.end();
  await t.throwsAsync(() => E(proc).wait(), {
    message: /synthetic pipe failure/,
  });
  t.deepEqual(fixture.signals(), ['SIGTERM', 'SIGKILL']);
});

test('kill rejects nonterminating signals without touching the process', async t => {
  t.timeout(HANG_GUARD_MS);
  const fixture = makeDriverFixture();
  const handle = await makeHandle(fixture);
  t.teardown(() => E(handle).dispose());
  const proc = await E(handle).spawn(harden(['/bin/fake']));

  // kill() is terminal cancellation, so a liveness probe or a
  // user-defined signal must be rejected at the guard rather than
  // silently escalated to SIGKILL against a live process.
  await t.throwsAsync(() => E(proc).kill(/** @type {any} */ (0)), {
    message: /kill/,
  });
  await t.throwsAsync(() => E(proc).kill(/** @type {any} */ ('SIGUSR1')), {
    message: /kill/,
  });
  t.deepEqual(fixture.signals(), []);

  // A supported termination signal still drives the terminal path.
  await E(proc).kill('SIGINT');
  t.deepEqual(fixture.signals(), ['SIGINT', 'SIGKILL']);
});

test('persistent signal failure surfaces a bounded cleanup error', async t => {
  t.timeout(HANG_GUARD_MS);
  // Both signal attempts reject and wait() never settles: cleanup must
  // invoke the backend force-teardown path and surface a containment
  // error within a bounded time instead of waiting forever.
  const fixture = makeDriverFixture({ brokenSignals: true });
  const handle = await makeHandle(fixture);
  const proc = await E(handle).spawn(harden(['/bin/fake']));

  await t.throwsAsync(() => E(proc).kill(), {
    message: /could not prove containment.*synthetic backend signal failure/,
  });
  t.deepEqual(fixture.signals(), ['SIGTERM', 'SIGKILL']);
  t.true(
    fixture.counts().teardownCalls >= 1,
    'backend force-teardown must have been invoked',
  );
  await t.throwsAsync(() => E(proc).wait(), {
    message: /could not prove containment/,
  });
  await t.throwsAsync(() => E(handle).dispose(), {
    message: /dispose could not prove containment/,
  });
});

test('timeout escalates a soft-kill refusal and reaps', async t => {
  t.timeout(HANG_GUARD_MS);
  const fixture = makeDriverFixture({ softRefuse: true });
  const handle = await makeHandle(fixture);
  t.teardown(() => E(handle).dispose());
  const proc = await E(handle).spawn(
    harden(['/bin/fake']),
    harden({ timeoutMs: 25 }),
  );
  await t.throwsAsync(() => E(proc).wait(), { message: /timed out/ });
  t.deepEqual(fixture.signals(), ['SIGTERM', 'SIGKILL']);
  // Wait for the soft signal, independently bound the hard-kill reap proof,
  // then drain stdio. A delivered signal alone does not prove process exit.
  t.deepEqual(fixture.graces(), [KILL_GRACE_MS, KILL_GRACE_MS, DRAIN_GRACE_MS]);
});

/**
 * Driver stub whose process is a group of two: a leader, whose exit is all
 * that `wait()` reports, and a member the leader leaves behind when it
 * honors a soft signal. Only a SIGKILL of the group takes the member with
 * it. This is the shape of a bwrap slice whose outer bwrap died on SIGTERM
 * during startup while the namespace init, which a host SIGTERM cannot
 * reach, lived on in the group.
 */
const makeOrphanGroupFixture = () => {
  const grace = makeGraceFixture();
  /** @type {Array<{ signals: () => string[], memberAlive: () => boolean, settledAtHardKill: () => boolean | undefined, observeSettlement: (settled: Promise<unknown>) => void }>} */
  const groups = [];

  const driver = harden({
    name: /** @type {const} */ ('bwrap'),
    probe: async () => harden({ available: true, details: lifecycleDetails }),
    prepareSlice: async () => harden({}),
    spawn: async () => {
      await null;
      const exit = makePromiseKit();
      /** @type {string[]} */
      const signals = [];
      let memberAlive = true;
      let settled = false;
      /** @type {boolean | undefined} */
      let settledAtHardKill;
      groups.push(
        harden({
          signals: () => harden([...signals]),
          memberAlive: () => memberAlive,
          settledAtHardKill: () => settledAtHardKill,
          observeSettlement: outcome => {
            const note = () => {
              settled = true;
            };
            outcome.then(note, note);
          },
        }),
      );
      return harden({
        pid: 1234,
        stdin: null,
        stdout: null,
        stderr: null,
        wait: () => exit.promise,
        kill: async signal => {
          const actual = String(signal ?? 'SIGTERM');
          signals.push(actual);
          if (actual === 'SIGKILL') {
            settledAtHardKill = settled;
            memberAlive = false;
          }
          // The leader exits on the first signal, whatever it is; the
          // member only on a SIGKILL of the group.
          exit.resolve(harden({ code: null, signal: actual }));
        },
      });
    },
    teardown: async () => undefined,
  });

  const factory = makeSandboxFactory(
    { drivers: harden([driver]), scratchProvider },
    { makeDelay: grace.makeDelay },
  );

  return harden({ factory, groups: () => harden([...groups]) });
};

test('a soft signal the leader honors still SIGKILLs the group it left behind', async t => {
  t.timeout(HANG_GUARD_MS);
  const fixture = makeOrphanGroupFixture();
  const handle = await makeHandle(fixture);
  t.teardown(() => E(handle).dispose());

  // Explicit cancellation. The driver reports the leader reaped as soon as
  // SIGTERM lands, which must not stand in for the group being gone.
  const canceled = await E(handle).spawn(harden(['/bin/sleep', '300']));
  const [canceledGroup] = fixture.groups();
  const killed = E(canceled).kill();
  canceledGroup.observeSettlement(killed);
  await killed;
  t.deepEqual(canceledGroup.signals(), ['SIGTERM', 'SIGKILL']);
  t.false(canceledGroup.memberAlive(), 'the orphaned member must be gone');
  t.false(
    canceledGroup.settledAtHardKill(),
    'kill() must not settle before the group SIGKILL has been delivered',
  );
  await t.throwsAsync(() => E(canceled).wait(), { message: /cancel/ });

  // The timeout path takes the same ladder.
  const timed = await E(handle).spawn(
    harden(['/bin/sleep', '300']),
    harden({ timeoutMs: 25 }),
  );
  const [, timedGroup] = fixture.groups();
  const timedWait = E(timed).wait();
  timedGroup.observeSettlement(timedWait);
  await t.throwsAsync(() => timedWait, { message: /timed out/ });
  t.deepEqual(timedGroup.signals(), ['SIGTERM', 'SIGKILL']);
  t.false(timedGroup.memberAlive(), 'the orphaned member must be gone');
  t.false(timedGroup.settledAtHardKill());
});

test('a descendant-held pipe cannot hold wait past bounded drain', async t => {
  t.timeout(HANG_GUARD_MS);
  const drain = makePromiseKit();
  const drainStarted = makePromiseKit();
  /** @type {MakeDelay} */
  const makeDelay = ms => {
    t.is(ms, DRAIN_GRACE_MS);
    drainStarted.resolve(undefined);
    return harden({ promise: drain.promise, cancel: () => undefined });
  };
  const fixture = makeDriverFixture({ makeDelay });
  const handle = await makeHandle(fixture);
  t.teardown(() => E(handle).dispose());
  const proc = await E(handle).spawn(harden(['/bin/fake']));
  fixture.stderr.end();
  fixture.finish();
  const wait = E(proc).wait();
  t.is(
    await Promise.race([
      wait.then(() => 'wait'),
      drainStarted.promise.then(() => 'drain'),
    ]),
    'drain',
    'wait must remain pending until the bounded drain starts',
  );
  drain.resolve(undefined);
  t.deepEqual(await wait, { code: 0, signal: null });
});

test('driver availability fails closed without lifecycle proof', async t => {
  t.timeout(HANG_GUARD_MS);
  const fixture = makeDriverFixture({ lifecycle: false });
  const [probe] = await E(fixture.factory).listBackends();
  t.false(probe.available);
  t.regex(probe.reason ?? '', /did not prove process-group/);
  await t.throwsAsync(() => makeHandle(fixture), {
    message: /no backend available.*process-group/,
  });
  t.deepEqual(fixture.counts(), {
    spawnCalls: 0,
    prepareCalls: 0,
    teardownCalls: 0,
  });
});

test('rejected wait requires driver release and fences admission before teardown', async t => {
  t.timeout(3000);
  let handle;
  const fixture = makeDriverFixture({
    teardown: async () => {
      await t.throwsAsync(E(handle).spawn(harden(['/bin/late'])), {
        message: /disposed/,
      });
    },
  });
  handle = await makeHandle(fixture);
  const proc = await E(handle).spawn(harden(['/bin/fake']));
  fixture.failWait(Error('historical reap failure'));
  await t.throwsAsync(E(proc).wait(), {
    message: /could not prove containment.*historical reap failure/,
  });
  await E(handle).dispose();
  t.is(fixture.counts().teardownCalls, 1);
  await t.throwsAsync(E(proc).wait(), { message: /historical reap failure/ });
});

test('accepted SIGKILL with no reap settles process failure and starts disposal', async t => {
  t.timeout(5000);
  const fixture = makeDriverFixture({ ignoreSignals: true });
  const handle = await makeHandle(fixture);
  const proc = await E(handle).spawn(harden(['/bin/fake']));
  await t.throwsAsync(E(proc).kill('SIGKILL'), {
    message: /could not prove containment/,
  });
  await E(handle).dispose();
  t.deepEqual(fixture.signals(), ['SIGKILL']);
  t.is(fixture.counts().teardownCalls, 1);
  await t.throwsAsync(E(proc).wait(), {
    message: /could not prove containment/,
  });
});

test('failed disposal coalesces and retries while admission remains closed', async t => {
  t.timeout(3000);
  const entered = makePromiseKit();
  const release = makePromiseKit();
  let busy = true;
  t.teardown(() => release.resolve(undefined));
  const fixture = makeDriverFixture({
    teardown: async () => {
      entered.resolve(undefined);
      await release.promise;
      if (busy) throw Error('removal failed');
    },
  });
  const handle = await makeHandle(fixture);
  const first = t.throwsAsync(E(handle).dispose(), {
    message: /removal failed/,
  });
  const second = t.throwsAsync(E(handle).dispose(), {
    message: /removal failed/,
  });
  await entered.promise;
  t.is(fixture.counts().teardownCalls, 1);
  release.resolve(undefined);
  await Promise.all([first, second]);
  await t.throwsAsync(E(handle).spawn(harden(['/bin/late'])), {
    message: /disposed/,
  });
  busy = false;
  await E(handle).dispose();
  await E(handle).dispose();
  t.is(fixture.counts().teardownCalls, 2);
});

test('failed disposal retains the handle for a later owner cancellation sweep', async t => {
  t.timeout(3000);
  const { cancelled, cancel } = makeCancelKit();
  const retried = makePromiseKit();
  let busy = true;
  const fixture = makeDriverFixture({
    context: harden({ whenCancelled: () => cancelled }),
    teardown: async () => {
      if (busy) throw Error('removal failed');
      retried.resolve(undefined);
    },
  });
  const handle = await makeHandle(fixture);
  await t.throwsAsync(E(handle).dispose(), { message: /removal failed/ });
  busy = false;
  cancel(Error('owner died'));
  await retried.promise;
  await E(handle).dispose();
  t.is(fixture.counts().teardownCalls, 2);
});
