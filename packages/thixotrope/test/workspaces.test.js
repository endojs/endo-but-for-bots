// @ts-check
import harden from '@endo/harden';
import test from '@endo/ses-ava/test.js';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { connectLocalControl } from '../src/control/local-control.js';
import { serveThixotrope } from '../src/control/supervisor.js';
import { makeWorkspaceClient } from '../src/control/workspace-client.js';
import { splitInventorySource } from '../src/control/workspaces.js';
import { makePeerJournalReplayEngine } from '../src/core/peer-replay-engine.js';
import { makeNodePowers } from '../src/platform/node/powers.js';
import { makeFsStore } from '../src/store/store-fs.js';

const powers = makeNodePowers();

/**
 * @param {import('ava').ExecutionContext} t
 * @param {string} path
 * @param {{mailboxPlacement?: 'workspace' | 'separate'}} [options]
 */
const serve = async (t, path, options = {}) => {
  const supervisor = await serveThixotrope(powers, path, {
    ...options,
    engine: harden({
      ...makePeerJournalReplayEngine(powers),
      acquireStore: async () => async () => {},
    }),
  });
  t.teardown(() => supervisor.close());
  /** @param {string} [workspace] */
  const connect = async workspace => {
    const client = await connectLocalControl(
      powers,
      join(path, 'control.sock'),
      { workspace },
    );
    t.teardown(() => client.close());
    return client;
  };
  return { supervisor, connect };
};

test('inventory source chunks preserve UTF-16 boundaries', t => {
  const boundary = 'a'.repeat(256);
  const beforePair = 'a'.repeat(255);
  /** @type {Array<[string, string[]]>} */
  const cases = [
    ['', []],
    [boundary, [boundary]],
    [`${boundary}b`, [boundary, 'b']],
    [`${beforePair}😀b`, [beforePair, '😀b']],
  ];
  for (const [source, expected] of cases) {
    const chunks = splitInventorySource(source);
    t.deepEqual(chunks, expected);
    t.is(chunks.join(''), source);
    t.true(chunks.every(chunk => chunk.length <= 256));
  }
});

test.serial(
  'workspace inventory bootstrap preserves identity and entries across restart',
  async t => {
    t.timeout(120_000);
    const path = await mkdtemp('/tmp/thix-workspace-inventory-');
    t.teardown(() => rm(path, { recursive: true, force: true }));
    const host = await serve(t, path);
    const admin = await host.connect();
    t.is(
      await admin.call(
        'evaluate',
        "inventory.has('clock') && inventory.has('mailbox')",
      ),
      'true',
    );
    t.is(
      await admin.call(
        'evaluate',
        `(() => {
          globalThis.originalInventory = inventory;
          inventory.set('retained', 91);
          const evaluate = globalThis.eval;
          globalThis.eval = source => {
            if (source.includes('ObservableMapI')) {
              throw Error('Inventory factory evaluated again');
            }
            return evaluate(source);
          };
          return true;
        })()`,
      ),
      'true',
    );

    const reset = async (
      /** @type {string} */ name,
      /** @type {string} */ value,
    ) => {
      await admin.call('createWorkspace', name);
      const client = await host.connect(name);
      // Reset the access object too so it cannot name the old inventory.
      await client.call(
        'evaluate',
        `(globalThis.inventory = ${value}, globalThis.workspaceAccess = undefined, true)`,
      );
      client.close();
    };
    await reset('null-inventory', 'null');
    await reset('missing-inventory', 'undefined');
    admin.close();
    await host.supervisor.close();

    const restarted = await serve(t, path);
    const restored = await restarted.connect();
    t.is(
      await restored.call('evaluate', 'inventory === originalInventory'),
      'true',
    );
    t.is(await restored.call('evaluate', "inventory.get('retained')"), '91');

    for (const name of ['null-inventory', 'missing-inventory']) {
      // eslint-disable-next-line no-await-in-loop
      const client = await restarted.connect(name);
      t.is(
        // eslint-disable-next-line no-await-in-loop
        await client.call(
          'evaluate',
          "inventory.has('clock') && inventory.has('mailbox')",
        ),
        'true',
      );
    }
  },
);

test.serial(
  'workspace mailbox placement and history survive an ordinary restart',
  async t => {
    t.timeout(120_000);
    const path = await mkdtemp('/tmp/thix-workspace-mail-');
    t.teardown(() => rm(path, { recursive: true, force: true }));
    let host = await serve(t, path, { mailboxPlacement: 'workspace' });
    let admin = await host.connect();
    await admin.call('createWorkspace', 'alice');
    const alice = await host.connect('alice');
    const setup = `(() => {
    const mailbox = inventory.get('mailbox');
    if (mailbox !== globalThis.workspaceMailbox) throw Error('Mailbox is outside workspace');
    const sender = Far('Sender', {});
    return E(mailbox).receive(sender, 1n, ['kept through restart']);
  })()`;
    t.is(await alice.call('evaluate', setup), 'true');
    t.is(
      await admin.call(
        'evaluate',
        "E(inventory.get('mailbox')).inbox().then(messages => messages.length)",
      ),
      '0',
    );
    const before = await admin.call('status');
    t.false(before.workers.some(worker => worker.debugLabel === 'app:mailbox'));
    t.false(
      (await admin.call('installations')).some(
        entry => entry.name === 'mailbox',
      ),
    );
    const token = await alice.call('getMailUiToken');
    await host.supervisor.close();
    // No placement option on restart: the durable profile selects it.
    host = await serve(t, path);
    admin = await host.connect();
    const restored = await host.connect('alice');
    t.is(await restored.call('getMailUiToken'), token);
    t.is(
      await restored.call(
        'evaluate',
        "inventory.get('mailbox') === globalThis.workspaceMailbox",
      ),
      'true',
    );
    t.is(
      await restored.call(
        'evaluate',
        "E(inventory.get('mailbox')).inbox().then(messages => messages[0].content[0])",
      ),
      "'kept through restart'",
    );
    t.is(
      await admin.call(
        'evaluate',
        "E(inventory.get('mailbox')).inbox().then(messages => messages.length)",
      ),
      '0',
    );
    t.false(
      (await admin.call('status')).workers.some(
        worker => worker.debugLabel === 'app:mailbox',
      ),
    );
    await host.supervisor.close();
    await t.throwsAsync(
      () => serve(t, path, { mailboxPlacement: 'separate' }),
      {
        message: /requires a fresh state directory/,
      },
    );
  },
);

test.serial(
  'a daemon serves many workspaces, each with its own inventory and mailbox and the one clock',
  async t => {
    t.timeout(120_000);
    const path = await mkdtemp('/tmp/thix-workspaces-');
    t.teardown(() => rm(path, { recursive: true, force: true }));
    let host = await serve(t, path);
    const admin = await host.connect();
    t.deepEqual(
      (await admin.call('workspaces')).map(
        (/** @type {{name: string}} */ entry) => entry.name,
      ),
      ['default'],
    );
    await t.throwsAsync(() => admin.call('selectWorkspace', 'alice'), {
      message: /Unknown workspace/,
    });
    await t.throwsAsync(() => admin.call('createWorkspace', 'no/slash'), {
      message: /Expected a workspace name/,
    });
    const created = await admin.call('createWorkspace', 'alice');
    t.is(created.name, 'alice');
    t.like(await admin.call('createWorkspace', 'alice'), created);
    const status = await admin.call('status');
    t.deepEqual(Object.keys(status.workspaces).sort(), ['alice', 'default']);
    t.is(status.workspaces.alice, created.workerId);
    t.is(status.workspace, status.workspaces.default);

    // A connection speaks for one workspace: `default` until it selects
    // another, and the CLI's `--workspace` selects on connecting.
    const alice = await host.connect('alice');
    const [webToken, sameWebToken] = await Promise.all([
      admin.call('getMailUiToken'),
      admin.call('getMailUiToken'),
    ]);
    t.regex(webToken, /^[0-9a-f]{64}$/);
    t.is(sameWebToken, webToken);
    const aliceWebToken = await alice.call('getMailUiToken');
    t.not(aliceWebToken, webToken);
    t.is(
      await admin.call('evaluate', "inventory.has('thixotrope.mailUiToken')"),
      'false',
    );
    t.is((await alice.call('status')).workspace, created.workerId);
    t.is(await alice.call('evaluate', 'globalThis.who = "alice"'), "'alice'");
    t.is(await admin.call('evaluate', 'globalThis.who'), 'undefined');
    t.is(await admin.call('evaluate', "inventory.set('mine', 1), 1"), '1');
    t.is(await alice.call('evaluate', "inventory.has('mine')"), 'false');

    // Each workspace is handed the daemon's one clock, and provided a
    // mailbox of its own, in a vat of its own.
    t.is(await alice.call('evaluate', "inventory.has('clock')"), 'true');
    t.is(
      await alice.call(
        'evaluate',
        "E(inventory.get('clock')).after(0n).then(() => 'fired')",
      ),
      "'fired'",
    );
    t.like(await makeWorkspaceClient(alice).alarms(), { pending: 0 });
    const mailboxes = (await admin.call('installations')).filter(
      (/** @type {{name: string}} */ entry) => entry.name === 'mailbox',
    );
    t.deepEqual(
      mailboxes
        .map((/** @type {{workspace: string}} */ entry) => entry.workspace)
        .sort(),
      ['alice', 'default'],
    );
    const clocks = (await admin.call('installations')).filter(
      (/** @type {{name: string}} */ entry) => entry.name === 'clock',
    );
    t.is(clocks.length, 1);
    t.is(clocks[0].workspace, undefined, 'the clock belongs to the daemon');
    t.deepEqual(await makeWorkspaceClient(alice).contacts(), []);
    t.deepEqual(await makeWorkspaceClient(alice).inbox(), []);
    const aliceMailbox = await alice.call(
      'evaluate',
      "E(inventory.get('mailbox')).__getMethodNames__().then(() => 'own')",
    );
    t.is(aliceMailbox, "'own'");

    // An installation belongs to the workspace that asked for it: the same
    // name in two workspaces is two installations, listed with their
    // workspace, and removed from the workspace a connection speaks for.
    const directory = fileURLToPath(
      new URL('./fixtures/native-resource/', import.meta.url),
    );
    await admin.call('installNative', 'resource', directory);
    await alice.call('installNative', 'resource', directory);
    const resources = (await admin.call('installations')).filter(
      (/** @type {{name: string}} */ entry) => entry.name === 'resource',
    );
    t.deepEqual(
      resources
        .map((/** @type {{workspace: string}} */ entry) => entry.workspace)
        .sort(),
      ['alice', 'default'],
    );
    t.is(
      await alice.call(
        'evaluate',
        "E(inventory.get('resource')).initializations()",
      ),
      '1',
    );
    t.true(await alice.call('remove', 'resource'));
    t.is(await alice.call('evaluate', "inventory.has('resource')"), 'false');
    t.is(await admin.call('evaluate', "inventory.has('resource')"), 'true');
    t.false(await alice.call('remove', 'resource'));

    // Both survive a restart, found under the keys derived from their
    // names; the table names them for the host. A provided installation
    // taken out of the inventory is put there again at the next start.
    t.is(await alice.call('evaluate', "inventory.delete('mailbox')"), 'true');
    const table = JSON.parse(
      await readFile(join(path, 'workspace.json'), 'utf8'),
    );
    t.deepEqual(Object.keys(table.workspaces).sort(), ['alice', 'default']);
    admin.close();
    alice.close();
    await host.supervisor.close();
    host = await serve(t, path);
    const restored = await host.connect('alice');
    t.is(await restored.call('getMailUiToken'), aliceWebToken);
    t.is((await restored.call('status')).workspace, created.workerId);
    t.is(await restored.call('evaluate', 'who'), "'alice'");
    t.is(await restored.call('evaluate', "inventory.has('clock')"), 'true');
    t.is(await restored.call('evaluate', "inventory.has('mailbox')"), 'true');
    const again = await host.connect();
    t.is(await again.call('getMailUiToken'), webToken);
    t.is(await again.call('evaluate', "inventory.get('mine')"), '1');
    t.is(await again.call('evaluate', "inventory.has('resource')"), 'true');
    // The clock each workspace holds is the one the registry holds, across
    // the restart: taking it back finds it by identity in every workspace.
    t.true(await again.call('remove', 'clock'));
    t.is(await again.call('evaluate', "inventory.has('clock')"), 'false');
    t.is(await restored.call('evaluate', "inventory.has('clock')"), 'false');
  },
);

test.serial(
  'a workspace made after the clock was removed is handed the clock the next start provides',
  async t => {
    t.timeout(120_000);
    const path = await mkdtemp('/tmp/thix-workspaces-late-');
    t.teardown(() => rm(path, { recursive: true, force: true }));
    let host = await serve(t, path);
    const admin = await host.connect();
    t.true(await admin.call('remove', 'clock'));
    await admin.call('createWorkspace', 'late');
    const late = await host.connect('late');
    t.is(
      await late.call('evaluate', "inventory.has('clock')"),
      'false',
      'nothing stale is handed out',
    );
    t.is(await late.call('evaluate', "inventory.has('mailbox')"), 'true');
    admin.close();
    late.close();
    await host.supervisor.close();
    host = await serve(t, path);
    const lateAgain = await host.connect('late');
    t.like(await makeWorkspaceClient(lateAgain).alarms(), { pending: 0 });
    const defaultAgain = await host.connect();
    t.like(await makeWorkspaceClient(defaultAgain).alarms(), { pending: 0 });
  },
);

test.serial(
  'a workspace whose vat is gone is made afresh at the next start',
  async t => {
    t.timeout(120_000);
    const path = await mkdtemp('/tmp/thix-workspaces-gone-');
    t.teardown(() => rm(path, { recursive: true, force: true }));
    let host = await serve(t, path);
    let admin = await host.connect();
    const { workerId } = await admin.call('createWorkspace', 'carol');
    const carol = await host.connect('carol');
    t.is(await carol.call('evaluate', "inventory.set('kept', 1), 1"), '1');
    admin.close();
    carol.close();
    await host.supervisor.close();
    // The vat halted: quarantined, it is served without an inventory, and
    // nothing roots it, so a collection sweeps it.
    const store = makeFsStore(powers, path);
    const workerStore = store.provideWorkerStore(workerId);
    workerStore.setMeta({
      ...workerStore.getMeta(),
      failure: 'halted for the test',
    });
    host = await serve(t, path);
    admin = await host.connect();
    const quarantined = await host.connect('carol');
    await t.throwsAsync(() => quarantined.call('install', 'x', '({})', []), {
      message: /quarantined/,
    });
    await t.throwsAsync(() => quarantined.call('watchInventory', harden({})), {
      message: /quarantined/,
    });
    await t.throwsAsync(() => makeWorkspaceClient(quarantined).alarms(), {
      message: /quarantined/,
    });
    await t.throwsAsync(() => makeWorkspaceClient(quarantined).inbox(), {
      message: /quarantined/,
    });
    t.true((await admin.call('collect')).includes(workerId));
    admin.close();
    quarantined.close();
    await host.supervisor.close();
    // The table named a vat that is gone: the name is served by a fresh
    // vat under its key, provided like any other.
    host = await serve(t, path);
    const fresh = await host.connect('carol');
    const status = await fresh.call('status');
    t.not(status.workspace, workerId);
    t.is(status.workspaces.carol, status.workspace);
    t.is(await fresh.call('evaluate', "inventory.has('kept')"), 'false');
    t.is(await fresh.call('evaluate', "inventory.has('clock')"), 'true');
    t.is(await fresh.call('evaluate', "inventory.has('mailbox')"), 'true');
    // The installations of the vat that is gone went with it: one mailbox
    // per workspace, in a vat of its own, as before.
    const mailboxes = (await fresh.call('installations')).filter(
      (/** @type {{name: string}} */ entry) => entry.name === 'mailbox',
    );
    t.deepEqual(
      mailboxes
        .map((/** @type {{workspace: string}} */ entry) => entry.workspace)
        .sort(),
      ['carol', 'default'],
    );
    t.is((await fresh.call('status')).workers.length, 7);
    const table = JSON.parse(
      await readFile(join(path, 'workspace.json'), 'utf8'),
    );
    t.is(table.workspaces.carol.workerId, status.workspace);
  },
);

test.serial(
  "removing the daemon's clock takes its facet back from every workspace; the next start hands out a new one",
  async t => {
    t.timeout(120_000);
    const path = await mkdtemp('/tmp/thix-workspaces-clock-');
    t.teardown(() => rm(path, { recursive: true, force: true }));
    let host = await serve(t, path);
    const admin = await host.connect();
    await admin.call('createWorkspace', 'bob');
    const bob = await host.connect('bob');
    // A name the user holds is theirs: the clock is not put over it.
    t.is(
      await bob.call('evaluate', "inventory.set('clock', 'mine'), 'mine'"),
      "'mine'",
    );
    t.true(await admin.call('remove', 'clock'));
    t.is(await admin.call('evaluate', "inventory.has('clock')"), 'false');
    t.is(await bob.call('evaluate', "inventory.get('clock')"), "'mine'");
    await t.throwsAsync(() => makeWorkspaceClient(admin).alarms(), {
      message: /not installed/,
    });
    admin.close();
    bob.close();
    await host.supervisor.close();
    host = await serve(t, path);
    const restored = await host.connect();
    t.like(await makeWorkspaceClient(restored).alarms(), { pending: 0 });
    const bobAgain = await host.connect('bob');
    t.is(await bobAgain.call('evaluate', "inventory.get('clock')"), "'mine'");
  },
);
