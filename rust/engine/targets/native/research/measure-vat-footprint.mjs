// @ts-check
// Research only. Run from a scratch directory linked to thixotrope's node_modules.
import '@endo/init';
import { E } from '@endo/eventual-send';
import { encodeHex } from '@endo/hex';
import { syrupCodec } from '@endo/ocapn/syrup';

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import {
  lstatSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';

const [, , repoArg, runArg, name, phase] = process.argv;
assert(repoArg && runArg && ['empty', 'noop', 'attenuator'].includes(name));
assert(['create', 'restart'].includes(phase));
const repo = resolve(repoArg);
const requestedRun = resolve(runArg);
const scratchRoot = realpathSync('/tmp');
assert.equal(
  realpathSync(dirname(requestedRun)),
  scratchRoot,
  'Use the documented /tmp scratch directory',
);
assert.match(basename(requestedRun), /^ironhorse-vat-footprint\.[a-z0-9]{6}$/i);
const run = join(scratchRoot, basename(requestedRun));
const runInfo = lstatSync(run);
assert(
  runInfo.isDirectory() &&
    runInfo.uid === process.getuid() &&
    (runInfo.mode & 0o077) === 0,
  'The scratch directory must be private and owned by this user',
);
const state = join(run, name);
const receiptPath = join(run, `${name}.json`);
const receiptFormat = 'ironhorse-vat-footprint-v1';
const endpoint = 'e'.repeat(32);
const thix = join(repo, 'packages/thixotrope');
const { makeThixotropeDaemon } = await import(join(thix, 'src/core/daemon.js'));
const { makeIronhorseEngine } = await import(
  join(thix, 'src/ironhorse/ironhorse-engine.js')
);
const { makeNodePowers } = await import(
  join(thix, 'src/platform/node/powers.js')
);
const { makeFsStore } = await import(join(thix, 'src/store/store-fs.js'));
const artifacts = [
  join(repo, 'target/release/thixotrope-ironhorse-worker'),
  ...['boot.js', 'worker-peer.js'].map(file =>
    join(thix, 'dist-ironhorse', file),
  ),
];
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const artifactIdentity = () =>
  Promise.all(
    artifacts.map(async path => {
      const bytes = await readFile(path);
      return { path, bytes: bytes.length, sha256: hash(bytes) };
    }),
  );
const identity = await artifactIdentity();
const report = (event, details) =>
  console.log(JSON.stringify({ name, phase, event, ...details }));
report('artifacts', {
  identity,
  node: process.version,
  platform: process.platform,
  arch: process.arch,
  gitHead: execFileSync('git', ['-C', repo, 'rev-parse', 'HEAD'], {
    encoding: 'utf8',
  }).trim(),
});
const walk = directory =>
  readdirSync(join(state, directory), { withFileTypes: true })
    .flatMap(entry => {
      const path = join(directory, entry.name);
      if (entry.isDirectory()) return walk(path);
      assert(entry.isFile(), `Expected a regular fixture file at ${path}`);
      return [{ path, bytes: statSync(join(state, path)).size }];
    })
    .sort((a, b) => a.path.localeCompare(b.path));
const readJson = path => JSON.parse(readFileSync(path, 'utf8'));
const stateKey = () => {
  const info = lstatSync(state, { bigint: true });
  assert(info.isDirectory(), 'Expected a standalone fixture state directory');
  return `${info.dev}:${info.ino}`;
};
const hex128 = /^[0-9a-f]{32}$/;
const hex256 = /^[0-9a-f]{64}$/;
const validateReceipt = () => {
  assert(
    lstatSync(receiptPath, { throwIfNoEntry: false })?.isFile(),
    'Run create first in this scratch directory',
  );
  const receipt = readJson(receiptPath);
  assert.equal(receipt.format, receiptFormat, 'Invalid fixture receipt');
  assert.equal(receipt.name, name, 'Receipt belongs to a different scenario');
  assert.deepEqual(
    receipt.identity,
    identity,
    'Receipt has a different runtime',
  );
  assert.equal(
    receipt.stateKey,
    stateKey(),
    'Receipt belongs to a different state directory',
  );
  const { vats, snapshots, publications } = receipt;
  const roles = {
    empty: ['a', 'b'],
    noop: ['noop'],
    attenuator: ['attenuator', 'control', 'provider'],
  }[name];
  assert.deepEqual(Object.keys(vats).sort(), roles);
  assert.deepEqual(Object.keys(snapshots).sort(), roles);
  const ids = Object.values(vats);
  assert.equal(new Set(ids).size, roles.length);
  for (const id of ids)
    assert(typeof id === 'string' && hex128.test(id) && id !== endpoint);
  const publicationRoles = name === 'attenuator' ? ['client', 'provider'] : [];
  assert.deepEqual(Object.keys(publications).sort(), publicationRoles);
  const files = new Set(walk('').map(entry => entry.path));
  assert.deepEqual(
    readdirSync(join(state, 'workers')).sort(),
    [...ids, endpoint].sort(),
  );
  for (const role of roles) {
    const { ref, token, cut } = snapshots[role];
    assert(typeof ref === 'string' && hex256.test(ref));
    assert(
      typeof token === 'string' &&
        hex128.test(token) &&
        Number.isInteger(cut) &&
        cut >= 0,
    );
    assert(files.has(`heaps/snapshots/${ref}.sqlite`));
    const metadata = readJson(join(state, 'workers', vats[role], 'meta.json'));
    assert.equal(metadata.snapshot?.ref, ref);
    assert(metadata.snapshot.cut >= cut);
    if (metadata.snapshot.cut === cut)
      assert.equal(metadata.snapshot.token, token);
  }
  const hub = readJson(join(state, 'hub.json'));
  for (const secret of Object.values(publications)) {
    assert(
      typeof secret === 'string' &&
        hex128.test(secret) &&
        Object.hasOwn(
          hub.publications,
          encodeHex(new TextEncoder().encode(secret)),
        ),
    );
  }
  return receipt;
};
let receipt;
if (phase === 'create') {
  assert.equal(
    lstatSync(receiptPath, { throwIfNoEntry: false }),
    undefined,
    'Use a fresh scratch directory',
  );
  await mkdir(state, { mode: 0o700 });
} else {
  receipt = validateReceipt();
}
const powers = makeNodePowers();
const store = makeFsStore(powers, state);
const nativeEngine = makeIronhorseEngine(
  {
    ...powers,
    processes: {
      ...powers.processes,
      spawn(binary, args, options) {
        if (args[0]?.endsWith('.sqlite')) {
          report('worker-spawn', {
            heap: args[0].slice(state.length + 1),
            profile: args[1],
            limits: JSON.parse(args[3]),
            bootstrap: args.slice(4).map(path => path.slice(state.length + 1)),
          });
        }
        return powers.processes.spawn(binary, args, options);
      },
    },
  },
  {
    workerBinary: artifacts[0],
    bootPaths: artifacts.slice(1),
    storePath: join(state, 'heaps'),
  },
);
const starts = [];
const delivers = [];
const engine = harden({
  ...nativeEngine,
  async start(options) {
    const { debugName, snapshot } = options;
    starts.push(snapshot);
    report('engine-start', { debugName, snapshot });
    const worker = await nativeEngine.start(options);
    return harden({
      ...worker,
      async deliver(message) {
        delivers.push(message.t);
        if (message.t === 'init')
          report('worker-init', { workerId: message.workerId });
        return worker.deliver(message);
      },
    });
  },
});
const daemon = await makeThixotropeDaemon(powers, {
  store,
  engine,
  codec: syrupCodec,
  makeNetlayer: () => ({
    shutdown() {},
    location: { network: 'unused-local', address: 'local' },
  }),
  idleSleepMs: undefined,
  snapshotEveryDeliveries: undefined,
});
let stopped = false;
const stop = async () => {
  await daemon.shutdown();
  stopped = true;
};
const counts = record =>
  Object.fromEntries(
    Object.entries(record ?? {}).map(([key, value]) => [
      key,
      value != null && typeof value === 'object'
        ? Object.keys(value).length
        : value,
    ]),
  );
const sqlite = path => {
  const db = new DatabaseSync(path, { readOnly: true });
  try {
    const tables = {};
    const first = sql => Object.values(db.prepare(sql).get())[0];
    const schema = db
      .prepare(
        "SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name",
      )
      .all();
    for (const { name: table } of schema) {
      assert.match(table, /^[a-z_]+$/);
      const columns = db.prepare(`PRAGMA table_info(${table})`).all();
      const keys = columns
        .filter(col => col.pk)
        .sort((a, b) => a.pk - b.pk)
        .map(col => col.name);
      assert(keys.length > 0);
      const rows = db
        .prepare(`SELECT * FROM ${table} ORDER BY ${keys.join(', ')}`)
        .all();
      tables[table] = new Map(
        rows.map(row => {
          const rowKey = JSON.stringify(
            keys.map(key => row[key]),
            encodeBlob,
          );
          const blobBytes = Object.values(row).reduce(
            (sum, value) =>
              sum + (value instanceof Uint8Array ? value.byteLength : 0),
            0,
          );
          return [
            rowKey,
            { blobBytes, digest: hash(JSON.stringify(row, encodeBlob)) },
          ];
        }),
      );
    }
    return {
      pageSize: first('PRAGMA page_size'),
      pageCount: first('PRAGMA page_count'),
      freelist: first('PRAGMA freelist_count'),
      tables,
    };
  } finally {
    db.close();
  }
};
function encodeBlob(_key, value) {
  return value instanceof Uint8Array
    ? Buffer.from(value).toString('hex')
    : value;
}
const summarize = ({ tables, ...info }) => ({
  ...info,
  tables: Object.fromEntries(
    Object.entries(tables).map(([name, rows]) => [
      name,
      {
        rows: rows.size,
        blobBytes: [...rows.values()].reduce(
          (sum, row) => sum + row.blobBytes,
          0,
        ),
      },
    ]),
  ),
});
const previous = new Map();
const compare = (from, to) =>
  Object.fromEntries(
    Object.entries(to.tables).map(([name, rows]) => {
      const before = from.tables[name] ?? new Map();
      const diff = {
        identical: 0,
        changed: 0,
        added: 0,
        removed: 0,
        changedOrAddedBlobBytes: 0,
        changedOrRemovedBlobBytes: 0,
        examples: [],
      };
      for (const [key, row] of rows) {
        const prior = before.get(key);
        if (prior?.digest === row.digest) {
          diff.identical += 1;
        } else {
          diff[prior ? 'changed' : 'added'] += 1;
          diff.changedOrAddedBlobBytes += row.blobBytes;
          diff.changedOrRemovedBlobBytes += prior?.blobBytes ?? 0;
          if (diff.examples.length < 6) diff.examples.push(JSON.parse(key));
        }
      }
      for (const [key, prior] of before) {
        if (!rows.has(key)) {
          diff.removed += 1;
          diff.changedOrRemovedBlobBytes += prior.blobBytes;
          if (diff.examples.length < 6) diff.examples.push(JSON.parse(key));
        }
      }
      return [name, diff];
    }),
  );
const capture = (step, vats, { inspect = true, exact = [] } = {}) => {
  const entries = walk('');
  const hub = store.getHubState();
  const sessionKey = id => (id === endpoint ? 'endpoint' : id);
  const workerView = id => {
    const workerStore = store.provideWorkerStore(id);
    const session = hub?.sessions?.[sessionKey(id)];
    const refs = Object.values(hub?.refs ?? {});
    const facingImports = Object.values(session?.ourExports ?? {}).map(ref => {
      const row = hub?.refs?.[ref];
      return row
        ? {
            origin: row.origin,
            position: row.position,
            flavor: row.flavor,
            dead: row.dead,
          }
        : null;
    });
    const originating = Object.fromEntries(
      ['object', 'promise'].map(flavor => [
        flavor,
        refs.filter(
          row =>
            row.origin === sessionKey(id) && row.flavor === flavor && !row.dead,
        ).length,
      ]),
    );
    const { snapshot, ...otherMeta } = workerStore.getMeta();
    const sizes = Object.fromEntries(
      entries
        .filter(({ path }) => path.startsWith(`workers/${id}/`))
        .map(({ path, bytes }) => [path.split('/').at(-1), bytes]),
    );
    let journalSuffixFrames = 0;
    if (Object.hasOwn(sizes, 'journal.jsonl')) {
      const journal = readFileSync(
        join(state, 'workers', id, 'journal.jsonl'),
        'utf8',
      );
      assert(journal.endsWith('\n'));
      const [header, ...frames] = journal.trimEnd().split('\n');
      assert(Number.isInteger(JSON.parse(header).base));
      journalSuffixFrames = frames.length;
    }
    const tables = workerStore.getTablesRecord();
    return {
      id,
      facingImports,
      ...(!stopped && id !== endpoint
        ? { awake: daemon.getWorker(id).isAwake() }
        : {}),
      snapshot,
      otherMeta,
      journalSuffixFrames,
      sizes,
      tables: counts(tables),
      originating,
      hubSession: counts(session),
      hubSessionJsonBytes: session
        ? Buffer.byteLength(JSON.stringify(session))
        : 0,
    };
  };
  const workers = Object.fromEntries(
    Object.entries(vats).map(([role, id]) => [role, workerView(id)]),
  );
  const databases = {};
  for (const [role, worker] of Object.entries(workers)) {
    if (!inspect || worker.snapshot === undefined) continue;
    if (!stopped) assert.equal(worker.awake, false);
    const path = `heaps/snapshots/${worker.snapshot.ref}.sqlite`;
    assert(
      !entries.some(
        entry => entry.path === `${path}-wal` || entry.path === `${path}-shm`,
      ),
    );
    const native = join(state, path);
    const contents = readFileSync(native);
    const copyDirectory = mkdtempSync(join(run, 'sqlite-inspection.'));
    try {
      const copy = join(copyDirectory, 'copy.sqlite');
      writeFileSync(copy, contents);
      const db = sqlite(copy);
      databases[role] = db;
      worker.sqlite = { path, ...summarize(db), sha256: hash(contents) };
      const prior = previous.get(role);
      if (prior) worker.changesFromPrevious = compare(prior, db);
      previous.set(role, db);
    } finally {
      rmSync(copyDirectory, { recursive: true, force: true });
    }
  }
  const comparisons = exact.map(([from, to]) => ({
    from,
    to,
    changes: compare(databases[from], databases[to]),
  }));
  report('capture', {
    step,
    workers,
    endpoint: workerView(endpoint),
    hub: counts(hub),
    entries,
    comparisons,
  });
};
const sleep = async vat => {
  await vat.sleep();
  assert.equal(vat.isAwake(), false);
};
const wake = async vat => {
  await vat.wake();
  assert.equal(vat.isAwake(), true);
};
const cycle = async vats => {
  for (const vat of vats) {
    await wake(vat);
    await sleep(vat);
  }
};
const park = async vats => {
  for (let attempt = 0; attempt < 10; attempt += 1) {
    for (const vat of Object.values(vats)) await sleep(vat);
    if (Object.values(vats).every(vat => !vat.isAwake())) return;
  }
  throw Error('local peer traffic kept workers awake');
};
const idsOf = vats =>
  Object.fromEntries(
    Object.entries(vats).map(([role, vat]) => [role, vat.workerId]),
  );
const snapshotOf = vat =>
  store.provideWorkerStore(vat.workerId).getMeta().snapshot;
const providerSource = `(() => {
  let calls = 0;
  return Far('Source', {
    next: value => { calls += 1; return value + 1; },
    calls: () => calls,
  });
})()`;
const attenuatorSource = `(() => {
  let revoked = false;
  return harden({
    client: Far('Attenuator', {
      next: value => {
        if (revoked) throw Error('attenuator revoked');
        if (typeof value !== 'number' || value !== (value | 0) || value < 0 || value > 9) {
          throw Error('attenuator bounds');
        }
        return E(source).next(value);
      },
    }),
    revoker: Far('Revoker', { revoke: () => { revoked = true; return 'revoked'; } }),
  });
})()`;
try {
  if (receipt !== undefined) {
    const { vats, publications, snapshots } = receipt;
    assert.deepEqual(daemon.listWorkerIds(), Object.values(vats).sort());
    const admins = Object.fromEntries(
      Object.entries(vats).map(([role, id]) => [role, daemon.getWorker(id)]),
    );
    for (const [role, vat] of Object.entries(admins)) {
      assert.equal(snapshotOf(vat)?.ref, snapshots[role].ref);
      if (name === 'empty') {
        assert.equal(vat.isAwake(), false);
        assert.deepEqual(snapshotOf(vat), snapshots[role]);
      }
    }
    if (name === 'empty') {
      assert.deepEqual(starts, []);
      capture('restart-asleep', vats);
      await cycle(Object.values(admins));
      for (const [role, vat] of Object.entries(admins))
        assert.deepEqual(snapshotOf(vat), snapshots[role]);
      assert.deepEqual(starts, [snapshots.a.ref, snapshots.b.ref]);
      assert.deepEqual(delivers, []);
      capture('restart-wake-sleep', vats, { exact: [['a', 'b']] });
    } else if (name === 'attenuator') {
      capture('restart-startup', vats, { inspect: false });
      const client = await daemon.lookup(publications.client);
      const provider = await daemon.lookup(publications.provider);
      await assert.rejects(E(client).next(5), /attenuator revoked/);
      assert.equal(await E(provider).calls(), 1);
      await cycle([admins.control]);
      await park(admins);
      capture('restart-rejected-and-reslept', vats, {
        exact: [['control', 'attenuator']],
      });
      report('checked', { rejectedAfterRestart: true, providerCalls: 1 });
    }
  } else {
    assert.equal(daemon.listWorkerIds().length, 0);
    capture('daemon-without-vats', {});
    const publications = {};
    let admins;
    if (name === 'empty') {
      const a = await daemon.createWorker();
      const b = await daemon.createWorker();
      assert.notEqual(a.workerId, b.workerId);
      admins = { a, b };
      assert.equal(a.isAwake(), false);
      assert.equal(b.isAwake(), false);
      await sleep(a);
      await sleep(b);
      const vats = idsOf(admins);
      capture('allocated-only', vats);
      await wake(a);
      await wake(b);
      capture('booted-before-first-sleep', vats, { inspect: false });
      await sleep(a);
      await sleep(b);
      assert.equal(snapshotOf(a)?.cut, 0);
      assert.equal(snapshotOf(b)?.cut, 0);
      assert.notEqual(snapshotOf(a)?.ref, snapshotOf(b)?.ref);
      capture('booted-first-sleep', vats, { exact: [['a', 'b']] });
      const snapshots = Object.values(admins).map(snapshotOf);
      await cycle(Object.values(admins));
      assert.deepEqual(Object.values(admins).map(snapshotOf), snapshots);
      assert.deepEqual(starts, [
        null,
        null,
        snapshots[0].ref,
        snapshots[1].ref,
      ]);
      assert.deepEqual(delivers, ['init', 'init']);
      capture('same-daemon-wake-sleep', vats, { exact: [['a', 'b']] });
    } else if (name === 'noop') {
      const noop = await daemon.createWorker();
      admins = { noop };
      const vats = idsOf(admins);
      await cycle([noop]);
      capture('pristine', vats);
      assert.equal(await noop.evaluate('undefined'), undefined);
      capture('evaluated-before-sleep', vats, { inspect: false });
      await sleep(noop);
      assert.deepEqual(delivers, ['init', 'f', 'f']);
      assert.equal(snapshotOf(noop)?.cut, 2);
      capture('evaluated-and-slept', vats);
    } else {
      const provider = await daemon.createWorker();
      const control = await daemon.createWorker();
      const attenuator = await daemon.createWorker();
      admins = { provider, control, attenuator };
      const vats = idsOf(admins);
      const source = await provider.evaluate(providerSource);
      publications.provider = daemon.publish(source);
      await sleep(provider);
      await cycle([control, attenuator]);
      await park(admins);
      capture('pristine-attenuator-and-control', vats, {
        exact: [['control', 'attenuator']],
      });
      const { client, revoker } = await attenuator.evaluate(attenuatorSource, {
        source,
      });
      publications.client = daemon.publish(client);
      capture('installed-before-sleep', vats, { inspect: false });
      await cycle([control]);
      await park(admins);
      capture('installed-first-sleep', vats, {
        exact: [['control', 'attenuator']],
      });
      await assert.rejects(E(client).next(10), /attenuator bounds/);
      assert.equal(await E(client).next(5), 6);
      assert.equal(await E(source).calls(), 1);
      await cycle([control]);
      await park(admins);
      capture('forwarded-and-slept', vats, {
        exact: [['control', 'attenuator']],
      });
      assert.equal(await E(revoker).revoke(), 'revoked');
      await cycle([control]);
      await park(admins);
      capture('revoked-and-slept', vats, {
        exact: [['control', 'attenuator']],
      });
      await assert.rejects(E(client).next(5), /attenuator revoked/);
      assert.equal(await E(source).calls(), 1);
      await cycle([control]);
      await park(admins);
      capture('rejected-after-sleep-and-reslept', vats, {
        exact: [['control', 'attenuator']],
      });
      report('checked', {
        boundsRejected: true,
        forwardedValue: 6,
        providerCalls: 1,
        rejectedAfterSleep: true,
      });
    }
    const vats = idsOf(admins);
    await stop();
    const snapshots = Object.fromEntries(
      Object.entries(admins).map(([role, vat]) => [role, snapshotOf(vat)]),
    );
    capture('after-shutdown', vats);
    await writeFile(
      receiptPath,
      JSON.stringify({
        format: receiptFormat,
        name,
        stateKey: stateKey(),
        identity,
        vats,
        snapshots,
        publications,
      }),
      { flag: 'wx', mode: 0o600 },
    );
  }
} finally {
  if (!stopped) await stop();
}
assert.deepEqual(await artifactIdentity(), identity);
