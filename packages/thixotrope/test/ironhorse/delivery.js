// @ts-check
import harden from '@endo/harden';
import test from '@endo/ses-ava/test.js';
import { mkdtemp, rm, stat, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { makeDurableWorkerTransport } from '../../src/core/durable-worker-transport.js';
import { makeIronhorseEngine } from '../../src/ironhorse/ironhorse-engine.js';
import { makeNodePowers } from '../../src/platform/node/powers.js';
import { makeMemoryStore } from '../../src/store/store-memory.js';

/** @import { WorkerIncarnation } from '../../src/core/worker-engine.js' */

const powers = makeNodePowers();
const packagePath = fileURLToPath(new URL('../../', import.meta.url));
const binary =
  process.env.THIXOTROPE_IRONHORSE_WORKER ??
  join(packagePath, '../../target/release/thixotrope-ironhorse-worker');
const boot = `
(() => {
  let count = 0;
  let outbound = [];
  globalThis.thixotropeSend = frame => outbound.push(JSON.parse(frame));
  globalThis.thixotropeTakeOutbound = () => {
    const result = outbound; outbound = []; return result;
  };
  const send = kind => thixotropeSend(JSON.stringify({ kind }));
  const registry = new FinalizationRegistry(() => {
    send('finalizer');
    Promise.resolve().then(() => send('cleanup-job'));
  });
  globalThis.thixotropeDispatch = text => {
    const message = JSON.parse(text);
    if (message.t === 'read') {
      send('count:' + count);
      return;
    }
    count += 1;
    send(message.t);
    if (message.t === 'go') Promise.resolve().then(() => {
      send('job'); registry.register({}, 0);
    });
  };
})();
`;

for (const combined of [true, false]) {
  test.serial(
    `native delivery includes cleanup frames and restores (${combined ? 'combined' : 'legacy handshake'})`,
    async t => {
      t.timeout(30_000);
      const root = await mkdtemp('/tmp/thix-delivery-');
      /** @type {(() => Promise<void>) | undefined} */
      let release;
      /** @type {WorkerIncarnation | undefined} */
      let worker;
      t.teardown(async () => {
        try {
          await worker?.terminate();
          await release?.();
        } finally {
          await rm(root, { recursive: true, force: true });
        }
      });
      const bootPath = join(root, 'boot.js');
      await writeFile(bootPath, boot);
      /** @type {any[]} */
      const requests = [];
      /** @type {Array<{ pid: number, heap: string }>} */
      const launches = [];
      /** @type {string[]} */
      const copies = [];
      /** @type {string[]} */
      const fileHashes = [];
      const files = harden({
        ...powers.files,
        copyFile: (from, to) => {
          copies.push(from);
          return powers.files.copyFile(from, to);
        },
      });
      const hashes = harden({
        ...powers.hashes,
        sha256File: path => {
          fileHashes.push(path);
          return powers.hashes.sha256File(path);
        },
      });
      const processes = harden({
        ...powers.processes,
        spawn: (executable, args, options) => {
          const child = powers.processes.spawn(executable, args, options);
          if (!args[0]?.endsWith('.sqlite')) return child;
          launches.push({ pid: child.pid, heap: args[0] });
          let closesOnReply = false;
          return harden({
            ...child,
            input: fd => {
              const stream = child.input(fd);
              if (!stream || fd !== 0) return stream;
              return harden({
                write: text => {
                  const request = JSON.parse(text);
                  requests.push(request);
                  closesOnReply =
                    request.op === 'checkpoint' && request.close === true;
                  stream.write(text);
                },
                end: text => stream.end(text),
              });
            },
            lines: fd =>
              fd !== 1 || combined
                ? child.lines(fd)
                : {
                    async *[Symbol.asyncIterator]() {
                      for await (const line of child.lines(fd)) {
                        const reply = JSON.parse(line);
                        if (reply.op === 'ready') delete reply.features;
                        if (closesOnReply && reply.op === 'result') {
                          // Node can report the child exit before its stdout
                          // consumer receives the terminal checkpoint reply.
                          await child.exited;
                        }
                        yield JSON.stringify(reply);
                      }
                    },
                  },
          });
        },
      });
      const engine = makeIronhorseEngine(
        { ...powers, processes, files, hashes },
        {
          workerBinary: binary,
          bootPaths: [bootPath],
          storePath: join(root, 'heaps'),
        },
      );
      if (!engine.acquireStore)
        throw Error('Ironhorse requires store ownership');
      release = await engine.acquireStore(root);
      // Runtime pinning copies and hashes executables and boot sources.
      copies.length = 0;
      fileHashes.length = 0;
      const frames = [];
      const start = snapshot =>
        engine.start({
          debugName: 'delivery',
          snapshot,
          onOutbound: frame => frames.push(frame),
        });
      worker = await start(null);
      requests.length = 0;
      await worker.deliver({ t: 'go' });
      t.deepEqual(
        frames.map(frame => frame.kind),
        ['go', 'job', 'finalizer', 'cleanup-job'],
      );
      t.deepEqual(
        requests.map(request => request.op),
        combined ? ['deliver'] : ['eval', 'eval'],
      );
      if (combined) t.is(requests[0].drainBudget, '10000000');
      requests.length = 0;
      const ref = await worker.snapshot();
      t.like(requests[0], { op: 'checkpoint', close: true });
      t.is(launches.length, 2);
      const published = launches[1];
      t.is(published.heap, join(root, 'heaps', 'snapshots', `${ref}.sqlite`));
      const { ino } = await stat(published.heap, { bigint: true });
      requests.length = 0;
      frames.length = 0;
      await worker.deliver({ t: 'after' });
      t.deepEqual(
        frames,
        [{ kind: 'after' }],
        'no duplicated finalizer frames after restore',
      );
      t.deepEqual(
        requests.map(request => request.op),
        combined ? ['deliver'] : ['eval', 'eval'],
      );

      requests.length = 0;
      t.is(await worker.snapshot(), ref);
      t.is(requests.length, 1);
      t.like(requests[0], { op: 'checkpoint', close: false });
      t.is(launches.length, 2, 'the checkpoint did not launch another process');
      t.notThrows(() => process.kill(published.pid, 0));
      t.is((await stat(published.heap, { bigint: true })).ino, ino);

      await worker.deliver({ t: 'discarded' });
      await worker.terminate();
      frames.length = 0;
      worker = await start(ref);
      t.is(launches.length, 3);
      t.not(launches[2].pid, published.pid);
      t.is(launches[2].heap, published.heap);
      await worker.deliver({ t: 'read' });
      t.deepEqual(frames, [{ kind: 'count:2' }]);
      t.deepEqual(copies, []);
      t.deepEqual(fileHashes, []);
    },
  );
}

test.serial(
  'native first sleep publishes without relaunch and restores the published heap directly',
  async t => {
    t.timeout(30_000);
    const root = await mkdtemp('/tmp/thix-sleep-');
    /** @type {(() => Promise<void>) | undefined} */
    let release;
    t.teardown(async () => {
      await null;
      try {
        await release?.();
      } finally {
        await rm(root, { recursive: true, force: true });
      }
    });
    const bootPath = join(root, 'boot.js');
    await writeFile(
      bootPath,
      `let count = 0;
let outbound = [];
globalThis.thixotropeDispatch = text => {
  if (JSON.parse(text).t === 'f') {
    count += 1;
    outbound.push({t:'f', b64: count === 1 ? 'AQ==' : 'Ag=='});
  }
};
globalThis.thixotropeTakeOutbound = () => {
  const result = outbound; outbound = []; return result;
};`,
    );
    /** @type {string[]} */
    const heapLaunches = [];
    /** @type {string[]} */
    const temporaryDirectories = [];
    /** @type {string[]} */
    const removedDirectories = [];
    const processes = harden({
      ...powers.processes,
      spawn: (executable, args, options) => {
        const [heap] = args;
        if (heap?.endsWith('.sqlite')) heapLaunches.push(heap);
        return powers.processes.spawn(executable, args, options);
      },
    });
    const files = harden({
      ...powers.files,
      makeTempDirectory: async prefix => {
        const directory = await powers.files.makeTempDirectory(prefix);
        temporaryDirectories.push(directory);
        return directory;
      },
      remove: (path, options) => {
        if (temporaryDirectories.includes(path)) removedDirectories.push(path);
        return powers.files.remove(path, options);
      },
    });
    const engine = makeIronhorseEngine(
      { ...powers, processes, files },
      {
        workerBinary: binary,
        bootPaths: [bootPath],
        storePath: join(root, 'heaps'),
      },
    );
    if (!engine.acquireStore) throw Error('Ironhorse requires store ownership');
    release = await engine.acquireStore(root);
    const workerId = 'c'.repeat(32);
    const store = makeMemoryStore().provideWorkerStore(workerId);
    /** @type {number[]} */
    const frames = [];
    const worker = makeDurableWorkerTransport(powers, {
      engine,
      store,
      workerId,
      onFrame: bytes => frames.push(bytes[0]),
    });

    await worker.wake();
    await worker.sleep();
    const initial = store.getMeta();
    t.is(initial.snapshot?.cut, 0);
    t.regex(initial.snapshot?.token ?? '', /^[a-f0-9]{32}$/);
    t.is(temporaryDirectories.length, 1);
    t.deepEqual(removedDirectories, temporaryDirectories);
    const bootstrap = join(temporaryDirectories[0], 'heap.sqlite');
    const published = join(
      root,
      'heaps',
      'snapshots',
      `${initial.snapshot?.ref}.sqlite`,
    );
    t.deepEqual(heapLaunches, [bootstrap]);

    await worker.wake();
    await worker.sleep();
    t.deepEqual(heapLaunches, [bootstrap, published]);
    t.deepEqual(store.getMeta(), initial);

    t.true(worker.write(Uint8Array.of(0), '1'));
    await worker.sleep();
    t.deepEqual(frames, [1]);
    t.is(store.getMeta().snapshot?.ref, initial.snapshot?.ref);
    t.is(store.getMeta().snapshot?.cut, 1);
    t.not(store.getMeta().snapshot?.token, initial.snapshot?.token);
    t.deepEqual(heapLaunches, [bootstrap, published, published]);
    t.is(temporaryDirectories.length, 1);
    t.deepEqual(removedDirectories, temporaryDirectories);
  },
);
