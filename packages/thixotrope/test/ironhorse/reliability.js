// @ts-check
import { decodeBase64 } from '@endo/base64';
import { E } from '@endo/eventual-send';
import { decodeHex } from '@endo/hex';
import test from '@endo/ses-ava/test.js';
import { fork } from 'node:child_process';
import { once } from 'node:events';
import {
  appendFile,
  copyFile,
  cp,
  mkdir,
  mkdtemp,
  readFile,
  readdir,
  rm,
  writeFile,
} from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { makeIronhorseEngine } from '../../src/ironhorse/ironhorse-engine.js';
import { inspectIronhorseStore } from '../../src/ironhorse/inspect-ironhorse.js';
import { makeFixture } from './_fixture.js';

import { makeNodePowers } from '../../src/platform/node/powers.js';
import { readDelivery, readMarker } from './effect-replay.js';

const nodePowers = makeNodePowers();

/** @import {ExecutionContext} from 'ava' */
/** @import { WorkerMeta } from '../../src/store/store.js' */

/**
 * @param {ExecutionContext} t
 * @param {string} statePath
 * @param {Record<string, string>} [env]
 * @param {string} [startupPhase]
 */
const launch = async (t, statePath, env, startupPhase) => {
  const child = fork(
    fileURLToPath(new URL('./process-daemon.mjs', import.meta.url)),
    startupPhase === undefined ? [statePath] : [statePath, startupPhase],
    {
      env: { ...process.env, ...env },
      execArgv: [],
      serialization: 'advanced',
      stdio: ['ignore', 'ignore', 'pipe', 'ipc'],
    },
  );
  const exited = once(child, 'exit');
  let diagnostic = '';
  child.stderr?.on('data', chunk => {
    diagnostic += String(chunk);
  });
  t.teardown(async () => {
    child.kill('SIGKILL');
    await exited;
  });
  /** @type {any[]} */
  const messages = [];
  /** @type {((message: any) => void) | undefined} */
  let pending;
  child.on('message', message => {
    if (pending) {
      const resolve = pending;
      pending = undefined;
      resolve(message);
    } else messages.push(message);
  });
  const receive = async () => {
    const message = await Promise.race([
      messages.length
        ? Promise.resolve(messages.shift())
        : new Promise(resolve => {
            pending = resolve;
          }),
      exited.then(() => {
        throw Error(`daemon exited before reply: ${diagnostic}`);
      }),
    ]);
    if (message.event === 'error') throw Error(message.message);
    return message;
  };
  const announcement = await receive();
  t.deepEqual(
    announcement,
    startupPhase === undefined
      ? { event: 'ready' }
      : { event: 'boundary', phase: startupPhase },
  );
  const kill = async () => {
    child.kill('SIGKILL');
    const [, signal] = await exited;
    t.is(signal, 'SIGKILL');
  };
  return { child, exited, kill, receive };
};

/**
 * @param {string} path
 * @param {string} workerId
 */
const readWorker = async (path, workerId) => {
  const workerPath = join(path, 'workers', workerId);
  const [metaText, journal] = await Promise.all([
    readFile(join(workerPath, 'meta.json'), 'utf8'),
    readFile(join(workerPath, 'journal.jsonl'), 'utf8'),
  ]);
  return {
    meta: /** @type {WorkerMeta} */ (JSON.parse(metaText)),
    journal,
  };
};

/**
 * @typedef {object} HubSession
 * @property {string} processedUpTo
 * @property {string} nextDelivery
 * @property {string[]} queue
 * @property {string[]} queueSequences
 */

/** @param {string} path */
const readCheckpointState = async path => {
  const config = await readFile(join(path, 'process.json'), 'utf8');
  const { ownerId, recorderId } =
    /** @type {{ ownerId: string, recorderId?: string }} */ (
      JSON.parse(config)
    );
  const [owner, hubText, recorder] = await Promise.all([
    readWorker(path, ownerId),
    readFile(join(path, 'hub.json'), 'utf8'),
    recorderId === undefined ? undefined : readWorker(path, recorderId),
  ]);
  const { sessions } = /** @type {{ sessions: Record<string, HubSession> }} */ (
    JSON.parse(hubText)
  );
  return {
    ...owner,
    ownerId,
    watermark: sessions[ownerId].processedUpTo,
    recorder:
      recorder === undefined || recorderId === undefined
        ? undefined
        : { ...recorder, hub: sessions[recorderId] },
  };
};

/**
 * @typedef {object} InputRecord
 * @property {string} b64
 * @property {string} [hubSequence]
 */

/** @param {string} journal */
const journalEntries = journal => {
  const [header, ...lines] = journal.trimEnd().split('\n');
  const { base } = /** @type {{ base: number }} */ (JSON.parse(header));
  return {
    base,
    entries: lines.map((line, offset) => ({
      index: base + offset,
      .../** @type {InputRecord} */ (JSON.parse(line)),
    })),
  };
};

/** @param {string} path */
const readEffectState = async path => {
  const state = await readCheckpointState(path);
  const { recorder } = state;
  if (recorder === undefined) throw Error('missing recorder state');
  const { base, entries } = journalEntries(recorder.journal);
  const markers = entries
    .map(({ b64, index, hubSequence }) => {
      const bytes = decodeBase64(b64);
      return { index, hubSequence, bytes, marker: readMarker(bytes) };
    })
    .filter(row => row.marker !== undefined);
  const queue = recorder.hub.queue
    .map((hex, index) => ({
      bytes: decodeHex(hex),
      hubSequence: recorder.hub.queueSequences[index],
    }))
    .filter(row => readMarker(row.bytes) !== undefined);
  const ownerJournal = journalEntries(state.journal);
  return {
    ...state,
    recorder,
    markers,
    queue,
    ownerJournal,
    recorderJournalLength: base + entries.length,
  };
};

/** @param {string} path */
const readEffectObservations = async path => {
  const text = await readFile(path, 'utf8');
  return text
    .trimEnd()
    .split('\n')
    .filter(Boolean)
    .map(line => JSON.parse(line));
};

for (const phase of ['journal', 'heap', 'output', 'snapshot']) {
  test.serial(
    `SIGKILL recovery at ${phase} preserves exactly one increment`,
    async t => {
      t.timeout(120_000);
      const path = await mkdtemp(join(tmpdir(), 'thixotrope-kill-'));
      t.teardown(() => rm(path, { recursive: true, force: true }));
      const first = await launch(t, path);
      const before =
        phase === 'snapshot' ? await readCheckpointState(path) : undefined;
      first.child.send({ command: 'kill-at', phase });
      t.deepEqual(await first.receive(), { event: 'boundary', phase });
      if (before) {
        const { meta, journal } = await readCheckpointState(path);
        t.is(meta.pendingSnapshot, undefined);
        t.not(meta.snapshot?.token, before.meta.snapshot?.token);
        const { base } = /** @type {{base: number}} */ (
          JSON.parse(journal.split('\n', 1)[0])
        );
        t.true(base < (meta.snapshot?.cut ?? 0));
      }
      const abandoned = await readdir(join(path, 'heaps', 'incarnations'));
      await first.kill();
      const second = await launch(t, path);
      // The ownership helper reclaims any abandoned bootstrap directories
      // before recovery opens the published databases.
      const recovered = await readdir(join(path, 'heaps', 'incarnations'));
      t.deepEqual(
        recovered.filter(name => abandoned.includes(name)),
        [],
      );
      second.child.send({ command: 'read' });
      t.deepEqual(await second.receive(), { event: 'result', count: '1' });
      second.child.send({ command: 'stop' });
      await second.exited;
    },
  );
}

test.serial(
  'multi-frame worker effects replay across SIGKILL boundaries',
  async t => {
    t.timeout(120_000);
    const root = await mkdtemp(join(tmpdir(), 'thixotrope-replay-'));
    t.teardown(() => rm(root, { recursive: true, force: true }));
    const seedPath = join(root, 'seed');

    /**
     * @param {string} path
     * @param {string} name
     * @param {string} [phase]
     */
    const start = async (path, name, phase) => {
      const observations = join(root, `${name}.jsonl`);
      await writeFile(observations, '');
      const run = await launch(
        t,
        path,
        { THIXOTROPE_EFFECT_OBSERVATIONS: observations },
        phase,
      );
      return {
        ...run,
        observations: () => readEffectObservations(observations),
        stop: async () => {
          run.child.send({ command: 'stop' });
          const exit = await run.exited;
          t.deepEqual(exit, [0, null]);
        },
      };
    };

    const seed = await start(seedPath, 'seed');
    await seed.stop();
    const baseline = await readEffectState(seedPath);
    const { outboundBase, snapshot: ownerSnapshot } = baseline.meta;
    const { snapshot: recorderSnapshot } = baseline.recorder.meta;
    if (
      outboundBase === undefined ||
      ownerSnapshot?.token === undefined ||
      ownerSnapshot.cut === undefined ||
      recorderSnapshot?.token === undefined ||
      recorderSnapshot.cut === undefined
    ) {
      throw Error('missing seed checkpoints');
    }
    t.is(String(outboundBase), baseline.watermark);
    t.is(
      baseline.recorder.meta.hubDelivery,
      baseline.recorder.hub.nextDelivery,
    );
    t.is(baseline.ownerJournal.base, ownerSnapshot.cut);
    t.is(baseline.recorderJournalLength, recorderSnapshot.cut);
    t.deepEqual(baseline.ownerJournal.entries, []);
    t.deepEqual(journalEntries(baseline.recorder.journal).entries, []);
    t.deepEqual(baseline.queue, []);

    const expectedMarkers = ['sync', 'job', 'nested'].map(name => ({
      name,
      count: 1n,
    }));
    /** @param {Awaited<ReturnType<typeof start>>} run */
    const assertGuestState = async run => {
      run.child.send({ command: 'effect-read' });
      const result = await run.receive();
      t.deepEqual(result, {
        event: 'result',
        count: 1n,
        markers: expectedMarkers.map(({ name, count }) => [name, count]),
      });
    };

    const uninterruptedPath = join(root, 'uninterrupted');
    await cp(seedPath, uninterruptedPath, { recursive: true });
    const uninterrupted = await start(uninterruptedPath, 'uninterrupted');
    uninterrupted.child.send({ command: 'effect-trigger' });
    t.deepEqual(await uninterrupted.receive(), { event: 'effect-delivered' });
    const expected = await readEffectState(uninterruptedPath);
    const observed = await uninterrupted.observations();
    const [expectedBatch] = observed.filter(event => event.event === 'batch');
    const [expectedDispatch] = observed.filter(
      event => event.event === 'dispatch',
    );
    t.is(observed.filter(event => event.event === 'batch').length, 1);
    t.is(observed.filter(event => event.event === 'dispatch').length, 1);
    t.deepEqual(
      observed.find(event => event.event === 'marker-append'),
      {
        event: 'marker-append',
        name: 'sync',
        awake: false,
      },
    );
    const frames = /** @type {{ b64: string, sequenceNumber: number }[]} */ (
      expectedBatch.frames
    );
    t.is(expectedBatch.workerId, baseline.ownerId);
    t.deepEqual(
      frames.map(({ sequenceNumber }) => sequenceNumber),
      frames.map((_, index) => outboundBase + index + 1),
    );
    t.deepEqual(
      frames.map(({ b64 }) => readMarker(decodeBase64(b64))).filter(Boolean),
      expectedMarkers,
    );
    const lastSequence = String(frames.at(-1)?.sequenceNumber);
    t.is(expected.watermark, lastSequence);
    t.deepEqual(
      expected.markers.map(row => row.marker),
      expectedMarkers,
    );
    t.deepEqual(
      expected.markers.map(row => row.hubSequence),
      expectedMarkers.map((_, index) =>
        String(BigInt(baseline.recorder.hub.nextDelivery) + BigInt(index) + 1n),
      ),
    );
    const input = expected.ownerJournal.entries.find(
      ({ b64 }) => readDelivery(decodeBase64(b64))?.method === 'incrAndFanOut',
    );
    if (input === undefined) throw Error('missing qualifying counter input');
    t.is(input.index, ownerSnapshot.cut);
    t.is(input.b64, expectedDispatch.b64);
    await assertGuestState(uninterrupted);
    await uninterrupted.stop();

    /**
     * @param {Awaited<ReturnType<typeof readEffectState>>} state
     * @param {string} label
     */
    const assertPredecessor = (state, label) => {
      t.deepEqual(state.meta.snapshot, ownerSnapshot, label);
      t.is(state.meta.pendingSnapshot, undefined, label);
      t.is(state.meta.outboundBase, outboundBase, label);
      t.deepEqual(state.ownerJournal.entries[0], input, label);
    };
    /**
     * @param {Awaited<ReturnType<typeof start>>} run
     * @param {string} label
     */
    const assertReplay = async (run, label) => {
      const events = await run.observations();
      t.deepEqual(
        events.filter(
          event => event.event === 'dispatch' || event.event === 'batch',
        ),
        [expectedDispatch, expectedBatch],
        label,
      );
    };

    /** @param {string} phase */
    const verifyInterruption = async phase => {
      const path = join(root, phase);
      await cp(seedPath, path, { recursive: true });
      const live = await start(path, `${phase}-live`);
      live.child.send({ command: 'effect-trigger', phase });
      t.deepEqual(await live.receive(), { event: 'boundary', phase });
      await live.kill();
      await assertReplay(live, phase);

      const stopped = await readEffectState(path);
      assertPredecessor(stopped, phase);
      if (phase === 'before-hub-commit') {
        t.is(stopped.watermark, baseline.watermark, phase);
        t.deepEqual(stopped.queue, [], phase);
        t.deepEqual(stopped.markers, [], phase);
      } else {
        t.is(stopped.watermark, lastSequence, phase);
        t.deepEqual(
          stopped.queue.map(row => row.bytes),
          expected.markers.map(row => row.bytes),
          phase,
        );
        if (phase === 'after-hub-commit') {
          t.deepEqual(stopped.markers, [], phase);
        } else {
          t.deepEqual(stopped.markers, expected.markers.slice(0, 1), phase);
          t.deepEqual(
            stopped.queue[0],
            {
              bytes: expected.markers[0].bytes,
              hubSequence: expected.markers[0].hubSequence,
            },
            phase,
          );
        }
      }

      /** @param {number} attempt */
      const interruptStartup = async attempt => {
        const label = `${phase}-startup-${attempt}`;
        const replay = await start(path, label, 'before-replay-sink');
        await replay.kill();
        await assertReplay(replay, label);
        const interrupted = await readEffectState(path);
        assertPredecessor(interrupted, label);
        t.is(interrupted.watermark, stopped.watermark, label);
        t.deepEqual(
          interrupted.markers,
          expected.markers.slice(0, interrupted.markers.length),
          label,
        );
      };
      await interruptStartup(1);
      await interruptStartup(2);

      const resumed = await start(path, `${phase}-resumed`);
      await assertReplay(resumed, phase);
      const recovered = await readEffectState(path);
      t.is(recovered.watermark, lastSequence, phase);
      t.deepEqual(recovered.markers, expected.markers, phase);
      await assertGuestState(resumed);

      resumed.child.send({ command: 'effect-sleep' });
      t.deepEqual(await resumed.receive(), {
        event: 'slept',
        awake: [false, false],
      });
      const checkpointed = await readEffectState(path);
      if (
        checkpointed.meta.snapshot?.token === undefined ||
        checkpointed.meta.snapshot.cut === undefined ||
        checkpointed.recorder.meta.snapshot?.token === undefined ||
        checkpointed.recorder.meta.snapshot.cut === undefined
      ) {
        throw Error('missing checkpoints after sleep');
      }
      t.not(checkpointed.meta.snapshot.token, ownerSnapshot.token);
      t.not(checkpointed.recorder.meta.snapshot.token, recorderSnapshot.token);
      t.is(checkpointed.ownerJournal.base, checkpointed.meta.snapshot.cut);
      t.deepEqual(checkpointed.ownerJournal.entries, []);
      t.is(
        checkpointed.recorderJournalLength,
        checkpointed.recorder.meta.snapshot.cut,
      );
      t.deepEqual(journalEntries(checkpointed.recorder.journal).entries, []);
      await resumed.stop();

      const clean = await start(path, `${phase}-clean`);
      t.deepEqual(await clean.observations(), [], phase);
      const restarted = await readEffectState(path);
      t.deepEqual(restarted.meta, checkpointed.meta, phase);
      t.deepEqual(restarted.recorder.meta, checkpointed.recorder.meta, phase);
      t.deepEqual(restarted.ownerJournal, checkpointed.ownerJournal, phase);
      t.is(restarted.recorder.journal, checkpointed.recorder.journal, phase);
      await assertGuestState(clean);
      await clean.stop();
    };

    await verifyInterruption('before-hub-commit');
    await verifyInterruption('after-hub-commit');
    await verifyInterruption('after-first-destination-append');
    await verifyInterruption('failed-destination-append');
  },
);

for (const phase of ['checkpoint-intent', 'checkpoint-commit']) {
  test.serial(
    `repeated SIGKILL recovery at ${phase} selects the matching heap token`,
    async t => {
      t.timeout(120_000);
      const path = await mkdtemp(join(tmpdir(), 'thixotrope-checkpoint-kill-'));
      t.teardown(() => rm(path, { recursive: true, force: true }));
      const first = await launch(t, path);
      const before = await readCheckpointState(path);
      first.child.send({ command: 'kill-at', phase });
      t.deepEqual(await first.receive(), { event: 'boundary', phase });
      const interrupted = await readCheckpointState(path);
      const { pendingSnapshot: intent } = interrupted.meta;
      const baseline = before.meta.snapshot;
      if (typeof baseline?.ref !== 'string' || !baseline.token || !intent) {
        throw Error('Expected both a committed heap token and an intent');
      }
      t.deepEqual(interrupted.meta.snapshot, baseline);
      t.is(intent.ref, baseline.ref);
      t.not(intent.token, baseline.token);
      t.true(intent.cut > (baseline.cut ?? 0));
      t.true(interrupted.journal.startsWith(before.journal));
      t.not(interrupted.journal, before.journal);
      t.is(interrupted.watermark, String(intent.outboundBase));
      await first.kill();

      // Interrupt the restart immediately after it records the resolved
      // intent. The journal still contains the entries from the first crash.
      const second = await launch(t, path, undefined, 'checkpoint-recovery');
      const recovered = await readCheckpointState(path);
      t.is(recovered.meta.pendingSnapshot, undefined);
      t.is(recovered.journal, interrupted.journal);
      t.is(recovered.watermark, interrupted.watermark);
      const selected =
        phase === 'checkpoint-commit'
          ? intent
          : {
              ...baseline,
              outboundBase: before.meta.outboundBase,
              hubDelivery: before.meta.hubDelivery,
            };
      const { outboundBase, hubDelivery, ...snapshot } = selected;
      t.deepEqual(recovered.meta.snapshot, snapshot);
      t.is(recovered.meta.outboundBase, outboundBase);
      t.is(recovered.meta.hubDelivery, hubDelivery);
      await second.kill();

      const third = await launch(t, path);
      const resumed = await readCheckpointState(path);
      t.deepEqual(resumed.meta.snapshot, snapshot);
      t.is(resumed.meta.pendingSnapshot, undefined);
      t.is(resumed.watermark, interrupted.watermark);
      third.child.send({ command: 'read' });
      t.deepEqual(await third.receive(), { event: 'result', count: '1' });
      third.child.send({ command: 'stop' });
      await third.exited;
    },
  );
}

test.serial('a failed intent write leaves the journal recoverable', async t => {
  t.timeout(120_000);
  const path = await mkdtemp(join(tmpdir(), 'thixotrope-checkpoint-write-'));
  t.teardown(() => rm(path, { recursive: true, force: true }));
  const first = await launch(t, path);
  const before = await readCheckpointState(path);
  first.child.send({ command: 'kill-at', phase: 'fail-intent-write' });
  await t.throwsAsync(first.receive, {
    message: /injected checkpoint intent write failure/,
  });
  const interrupted = await readCheckpointState(path);
  t.deepEqual(interrupted.meta.snapshot, before.meta.snapshot);
  t.is(interrupted.meta.pendingSnapshot, undefined);
  t.true(interrupted.journal.startsWith(before.journal));
  t.not(interrupted.journal, before.journal);
  await first.kill();

  const recovered = await launch(t, path);
  t.is((await readCheckpointState(path)).watermark, interrupted.watermark);
  recovered.child.send({ command: 'read' });
  t.deepEqual(await recovered.receive(), { event: 'result', count: '1' });
  recovered.child.send({ command: 'stop' });
  await recovered.exited;
});

test.serial(
  'quarantined workers can be inspected without waking or modifying state',
  async t => {
    t.timeout(120_000);
    const f = await makeFixture(t);
    const burner = /** @type {any} */ (
      await f.daemon
        .getWorker(f.guestId)
        .evaluate(`Far('Burner', { spin: () => { while(true) {} } })`)
    );
    await f.daemon.getWorker(f.guestId).sleep();
    await t.throwsAsync(() => E(burner).spin(), { message: /retired/ });
    const before = await readFile(
      join(f.statePath, 'workers', f.guestId, 'meta.json'),
      'utf8',
    );
    const online = f.daemon
      .inspectWorkers()
      .find(row => row.workerId === f.guestId);
    t.regex(online?.failure ?? '', /MeterAbort/);
    t.false(online?.awake);
    const offline = await inspectIronhorseStore(nodePowers, f.statePath);
    t.regex(
      offline.workers.find(row => row.workerId === f.guestId)?.metadata.failure,
      /MeterAbort/,
    );
    t.is(
      await readFile(
        join(f.statePath, 'workers', f.guestId, 'meta.json'),
        'utf8',
      ),
      before,
    );
  },
);

test.serial(
  'another supervisor is refused while the directory is owned',
  async t => {
    t.timeout(120_000);
    const path = await mkdtemp(join(tmpdir(), 'thixotrope-owner-'));
    t.teardown(() => rm(path, { recursive: true, force: true }));
    const first = await launch(t, path);
    await t.throwsAsync(() => launch(t, path), {
      message: /state directory is busy/,
    });
    first.child.send({ command: 'read' });
    t.deepEqual(await first.receive(), { event: 'result', count: '0' });
    first.child.send({ command: 'stop' });
    await first.exited;
    const next = await launch(t, path);
    next.child.send({ command: 'stop' });
    await next.exited;
  },
);

test.serial(
  'runtime is pinned during use and incompatible restart preserves stored state',
  async t => {
    t.timeout(120_000);
    const path = await mkdtemp(join(tmpdir(), 'thixotrope-profile-'));
    t.teardown(() => rm(path, { recursive: true, force: true }));
    const boot = join(path, 'boot');
    await mkdir(boot);
    for (const name of ['boot.js', 'worker-peer.js']) {
      // eslint-disable-next-line no-await-in-loop
      await copyFile(
        fileURLToPath(new URL(`../../dist-ironhorse/${name}`, import.meta.url)),
        join(boot, name),
      );
    }
    const state = join(path, 'state');
    const env = { THIXOTROPE_BOOT_DIR: boot };
    const first = await launch(t, state, env);
    await appendFile(
      join(boot, 'worker-peer.js'),
      "\nthrow Error('modified source must not execute');\n",
    );
    first.child.send({ command: 'probe' });
    t.deepEqual(await first.receive(), { event: 'result', value: 42 });
    first.child.send({ command: 'stop' });
    await first.exited;
    const before = await inspectIronhorseStore(nodePowers, state);
    await t.throwsAsync(() => launch(t, state, env), {
      message: /Incompatible Ironhorse runtime/,
    });
    t.deepEqual(await inspectIronhorseStore(nodePowers, state), before);
    await copyFile(
      fileURLToPath(
        new URL('../../dist-ironhorse/worker-peer.js', import.meta.url),
      ),
      join(boot, 'worker-peer.js'),
    );
    await t.throwsAsync(
      () => launch(t, state, { ...env, THIXOTROPE_SLOT_CEILING: '999999' }),
      { message: /Incompatible Ironhorse runtime/ },
    );
    const recovered = await launch(t, state, env);
    recovered.child.send({ command: 'read' });
    t.deepEqual(await recovered.receive(), { event: 'result', count: '0' });
    recovered.child.send({ command: 'stop' });
    await recovered.exited;
  },
);

test.serial('ownership rejects an alternative heap directory', async t => {
  const path = await mkdtemp(join(tmpdir(), 'thixotrope-heap-path-'));
  t.teardown(() => rm(path, { recursive: true, force: true }));
  const engine = makeIronhorseEngine(nodePowers, {
    workerBinary: '/unused',
    bootPaths: [],
    storePath: join(path, 'custom'),
  });
  const { acquireStore } = engine;
  if (!acquireStore) throw Error('missing ownership support');
  await t.throwsAsync(() => acquireStore(path), {
    message: /heaps must belong to the daemon state directory/,
  });
});

test.serial(
  'ownership helper loss kills a worker still booting and retains the parent lease',
  async t => {
    t.timeout(30_000);
    const path = await mkdtemp(join(tmpdir(), 'thixotrope-boot-lease-'));
    let release;
    t.teardown(async () => {
      await release?.();
      await rm(path, { recursive: true, force: true });
    });
    const binary =
      process.env.THIXOTROPE_IRONHORSE_WORKER ??
      fileURLToPath(
        new URL(
          '../../../../target/release/thixotrope-ironhorse-worker',
          import.meta.url,
        ),
      );
    // The wrapper only records PIDs; the real Rust processes acquire both locks.
    const wrapper = join(path, 'worker');
    const quote = value => `'${value.replaceAll("'", "'\\''")}'`;
    await writeFile(
      wrapper,
      `#!/bin/sh
if [ "$1" = "--lock-state" ]; then
  echo $$ > ${quote(join(path, 'helper.pid'))}
else
  echo $$ > ${quote(join(path, 'worker.pid'))}
fi
exec ${quote(binary)} "$@"
`,
      { mode: 0o700 },
    );
    const boot = join(path, 'boot.js');
    await writeFile(boot, 'while (true) {}');
    const options = {
      workerBinary: wrapper,
      bootPaths: [boot],
      storePath: join(path, 'heaps'),
    };
    const engine = makeIronhorseEngine(nodePowers, options);
    const { acquireStore } = engine;
    if (!acquireStore) throw Error('missing ownership support');
    release = await acquireStore(path);
    const starting = engine.start({
      snapshot: undefined,
      onOutbound: () => {},
      debugName: 'booting',
    });
    const rejected = t.throwsAsync(() => starting, {
      message: /ownership|exited|terminated|closed/i,
    });
    let workerPid;
    while (!workerPid) {
      try {
        // eslint-disable-next-line no-await-in-loop
        workerPid = Number(await readFile(join(path, 'worker.pid'), 'utf8'));
      } catch (error) {
        if (/** @type {NodeJS.ErrnoException} */ (error).code !== 'ENOENT')
          throw error;
        // Wait only until the wrapper confirms startup is in progress.
        // eslint-disable-next-line no-await-in-loop
        await new Promise(resolve => setTimeout(resolve, 10));
      }
    }
    const helperPid = Number(await readFile(join(path, 'helper.pid'), 'utf8'));
    process.kill(helperPid, 'SIGKILL');
    await rejected;
    t.throws(() => process.kill(workerPid, 0), { code: 'ESRCH' });
    const competitor = makeIronhorseEngine(nodePowers, options);
    const { acquireStore: acquireCompetitor } = competitor;
    if (!acquireCompetitor) throw Error('missing ownership support');
    await t.throwsAsync(() => acquireCompetitor(path), {
      message: /busy/,
    });
    await release();
    release = await acquireCompetitor(path);
  },
);

test.serial(
  'the ownership helper ignores a termination request and exits on release',
  async t => {
    t.timeout(30_000);
    const path = await mkdtemp(join(tmpdir(), 'thixotrope-term-lease-'));
    let release;
    t.teardown(async () => {
      await release?.();
      await rm(path, { recursive: true, force: true });
    });
    const binary =
      process.env.THIXOTROPE_IRONHORSE_WORKER ??
      fileURLToPath(
        new URL(
          '../../../../target/release/thixotrope-ironhorse-worker',
          import.meta.url,
        ),
      );
    // The wrapper only records the helper's PID; `exec` keeps it the same.
    const wrapper = join(path, 'worker');
    const quote = value => `'${value.replaceAll("'", "'\\''")}'`;
    await writeFile(
      wrapper,
      `#!/bin/sh
if [ "$1" = "--lock-state" ]; then
  echo $$ > ${quote(join(path, 'helper.pid'))}
fi
exec ${quote(binary)} "$@"
`,
      { mode: 0o700 },
    );
    const boot = join(path, 'boot.js');
    await writeFile(boot, 'globalThis.booted = true;');
    const options = {
      workerBinary: wrapper,
      bootPaths: [boot],
      storePath: join(path, 'heaps'),
    };
    const engine = makeIronhorseEngine(nodePowers, options);
    const { acquireStore } = engine;
    if (!acquireStore) throw Error('missing ownership support');
    release = await acquireStore(path);
    const helperPid = Number(await readFile(join(path, 'helper.pid'), 'utf8'));

    // What a service manager's stop sends to every process in the group.
    process.kill(helperPid, 'SIGTERM');
    process.kill(helperPid, 'SIGINT');
    process.kill(helperPid, 'SIGHUP');
    // Long enough for a signal that was honored to have taken effect.
    await new Promise(resolve => setTimeout(resolve, 250));
    t.notThrows(
      () => process.kill(helperPid, 0),
      'the helper is still running',
    );
    // And the lease is intact: another supervisor is still refused.
    const competitor = makeIronhorseEngine(nodePowers, options);
    const { acquireStore: acquireCompetitor } = competitor;
    if (!acquireCompetitor) throw Error('missing ownership support');
    await t.throwsAsync(() => acquireCompetitor(path), { message: /busy/ });

    // Release ends the helper's stdin, which it does honor.
    await release();
    release = undefined;
    t.throws(() => process.kill(helperPid, 0), { code: 'ESRCH' });
    release = await acquireCompetitor(path);
  },
);

test.serial(
  "an incarnation directory carries its worker's debug name",
  async t => {
    t.timeout(60_000);
    const path = await mkdtemp(join(tmpdir(), 'thixotrope-vat-name-'));
    let release;
    t.teardown(async () => {
      await release?.();
      await rm(path, { recursive: true, force: true });
    });
    const boot = join(path, 'boot.js');
    await writeFile(boot, 'globalThis.booted = true;');
    const engine = makeIronhorseEngine(nodePowers, {
      workerBinary:
        process.env.THIXOTROPE_IRONHORSE_WORKER ??
        fileURLToPath(
          new URL(
            '../../../../target/release/thixotrope-ironhorse-worker',
            import.meta.url,
          ),
        ),
      bootPaths: [boot],
      storePath: join(path, 'heaps'),
    });
    const { acquireStore } = engine;
    if (!acquireStore) throw Error('missing ownership support');
    release = await acquireStore(path);
    const incarnation = await engine.start({
      debugName: 'app:chat(deadbeef)',
      snapshot: undefined,
      onOutbound: () => {},
    });
    try {
      const names = await readdir(join(path, 'heaps', 'incarnations'));
      t.is(names.length, 1);
      // An operator maps a chat to its vat from `ls` or the heap path in `ps`.
      t.regex(names[0], /^vat-app-chat-deadbeef-/);
    } finally {
      await incarnation.terminate();
    }
  },
);
