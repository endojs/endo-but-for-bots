// @ts-check

import { deepEqual, equal, match, ok, throws } from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';

import { readReviews, reviewState } from '../.specgraph/workflow/tools/reviews.ts';
import { loadSpec } from '../.specgraph/workflow/tools/specgraph.ts';

/** @import { Link } from '../.specgraph/workflow/tools/reviews.ts' */

const spec = import.meta.dirname;
const engine = join(spec, '..');
const repo = join(engine, '../..');
const cli = join(spec, 'specgraph');
const heap = 'IH-RECOVERY-HEAP-1';
const inventory = 'IH-RECOVERY-INVENTORY-1';
const nativeCheckpoint = 'IH-NATIVE-CHECKPOINT-1';
const nativeRollback = 'IH-NATIVE-ROLLBACK-1';
const crashConsistency = 'worker-crash-consistency';
const worker = 'rust/thixotrope-ironhorse-worker/src/main.rs';
const vm = 'rust/engine/ironhorse-snapshot/src/machine.rs';
const vmValue = 'rust/engine/ironhorse-vm/src/value.rs';
const bufferTest = 'rust/engine/ironhorse-vm/src/interp/tests/buffer_checkpoint.rs';
const sqlite = 'rust/endo/ironhorse-store-sqlite/src/lib.rs';
const supervisor = 'packages/thixotrope/src/ironhorse/ironhorse-engine.js';
const workerTest = 'rust/thixotrope-ironhorse-worker/tests/checkpoint.rs';
const deliveryTest = 'packages/thixotrope/test/ironhorse/delivery.js';
const boot = 'packages/thixotrope/dist-ironhorse/boot.js';
const workerPeerBundle = 'packages/thixotrope/dist-ironhorse/worker-peer.js';

/** @typedef {{ file: string; line: number; name: string; origin: string; ids?: string[] }} TraceHit */

/** @param {string[]} args */
function run(...args) {
  const result = spawnSync(cli, args, { cwd: repo, encoding: 'utf8' });
  if (result.error) throw result.error;
  return result;
}

/**
 * @param {TraceHit[]} hits
 * @param {string} file
 */
function anchored(hits, file) {
  const hit = hits.find(entry => entry.file === file);
  ok(hit, file);
  equal(hit.origin, 'retained');
  ok(hit.line > 0, file);
  const line = readFileSync(join(repo, file), 'utf8').split('\n')[hit.line - 1];
  ok(line?.includes(hit.name), `${file}:${hit.line} should contain ${hit.name}`);
}

/**
 * @param {string} root
 */
function assertRecoveryReviews(root) {
  const graph = loadSpec(root);
  deepEqual(graph.errors, [], 'SpecGraph must parse before checking recovery reviews');
  const recipe = JSON.parse(readFileSync(
    join(root, 'targets/native/recipes/worker-recovery.json'), 'utf8',
  ));
  const recoveryNode = 'worker-checkpoint-recovery';
  const policyNode = 'checkpoint-policy';
  equal(recipe.node, recoveryNode);
  /** @type {Set<string>} */
  const requirements = new Set();
  for (const [node, mappings] of [
    [recoveryNode, recipe.requirements],
    [policyNode, recipe.callers],
  ]) {
    ok(graph.nodes.has(node), `missing SpecGraph node ${node}`);
    const ids = [...graph.requirements.values()]
      .filter(requirement => requirement.owner === node)
      .map(requirement => requirement.id)
      .sort();
    ok(ids.length > 0, `${node} declares no requirements`);
    deepEqual(Object.keys(mappings).sort(), ids, `${node} recovery recipe inventory`);
    for (const id of ids) requirements.add(id);
  }

  const reviews = readReviews(root);
  if ('error' in reviews) throw new Error(reviews.error);
  const state = reviewState(graph, reviews);
  const targets = new Set([...requirements, recoveryNode, policyNode]);
  const nativeTargets = [nativeCheckpoint, nativeRollback];
  /** @param {Link} link */
  const isNativeCrashLink = link =>
    link.kind === 'decision' && link.record === crashConsistency &&
    link.field === 'affects' && nativeTargets.includes(link.target);
  const nativeLinks = state.links.filter(isNativeCrashLink);
  const standing = new Set(state.links.map(link => link.target));
  const problems = [...requirements]
    .filter(id => !standing.has(id))
    .map(id => `${id} has no standing decision, upstream or hole link`);
  for (const id of nativeTargets) {
    if (!nativeLinks.some(link => link.target === id)) {
      problems.push(`${crashConsistency} needs a standing affects link to ${id}`);
    }
  }
  for (const link of state.suspect) {
    if (targets.has(link.target) || isNativeCrashLink(link)) {
      problems.push(`${link.record} has a stale review of ${link.target}`);
    }
  }
  for (const link of state.links) {
    if (!targets.has(link.target) && !isNativeCrashLink(link)) continue;
    const entry = reviews.records[link.record];
    const baselineAt = entry?.baseline ? Date.parse(entry.baseline.at) : -Infinity;
    if (
      !entry?.review || !Object.hasOwn(entry.links, link.target) ||
      !(Date.parse(entry.review.at) > baselineAt)
    ) {
      problems.push(`${link.record} needs an explicit review of ${link.target}`);
    }
  }
  ok(
    problems.length === 0,
    `Review the worker recovery links and use specgraph review <record-id>:\n${problems.join('\n')}`,
  );
}

test('worker recovery, checkpoint policy and native crash links have current reviews', () => {
  assertRecoveryReviews(engine);
});

test('editing a recovery requirement invalidates its existing reviews', t => {
  const root = mkdtempSync(join(tmpdir(), 'ironhorse-recovery-review-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  cpSync(spec, join(root, 'spec'), { recursive: true });
  symlinkSync(join(engine, 'targets'), join(root, 'targets'), 'dir');
  assertRecoveryReviews(root);
  const node = join(root, 'spec/nodes/worker-checkpoint-recovery.md');
  const original = readFileSync(node, 'utf8');
  const edited = original.replace(
    /^- \*\*IH-RECOVERY-CUT-1\*\*[^\r\n]*/m,
    '$& [changed requirement]',
  );
  ok(edited !== original, 'the mutation must change the requirement');
  writeFileSync(node, edited);
  throws(
    () => assertRecoveryReviews(root),
    /worker-crash-consistency has a stale review of IH-RECOVERY-CUT-1/,
  );
});

test('status separates generated-unit work from existing-source checks', () => {
  const text = run('status');
  equal(text.status, 0, text.stderr);
  match(text.stdout, /^  worker-checkpoint-recovery +missing +no gen\/worker-checkpoint-recovery\/$/m);
  match(text.stdout, /^Generation order if building new units: .*worker-checkpoint-recovery$/m);
  match(text.stdout, /Run the integration check with rust\/engine\/spec\/specgraph worker-check/);
  match(text.stdout, /Find mapped code and checks with python3 .*workflow\.py impact IH-NATIVE-CHECKPOINT-1/);

  const json = run('status', '--json');
  equal(json.status, 0, json.stderr);
  /** @type {{ nodes: { id: string; status: string; reasons: string[]; retained?: { command: string } }[] }} */
  const report = JSON.parse(json.stdout);
  const workerRecovery = report.nodes.find(node => node.id === 'worker-checkpoint-recovery');
  equal(workerRecovery?.status, 'missing');
  deepEqual(workerRecovery?.reasons, ['no gen/worker-checkpoint-recovery/']);
  equal(workerRecovery?.retained?.command, 'rust/engine/spec/specgraph worker-check');
  ok(!json.stdout.includes('Run the integration check with'));
});

test('missing recovery check retains its failure and shows three ways to check existing source', () => {
  const id = 'worker-checkpoint-recovery';
  const text = run('check', id);
  equal(text.status, 1, text.stderr);
  match(text.stdout, /^error: gen\/worker-checkpoint-recovery\/ does not exist$/m);
  match(text.stdout, /Run the integration check with rust\/engine\/spec\/specgraph worker-check/);
  ok(text.stdout.includes(
    "python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_writeback_evidence.py'",
  ));
  ok(text.stdout.includes(
    "python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_flush_witness.py'",
  ));
  match(text.stdout, /For a fresh VM run see rust\/engine\/targets\/native\/virtual-power\.md/);

  const json = run('check', id, '--json');
  equal(json.status, 1, json.stderr);
  deepEqual(JSON.parse(json.stdout), { ok: false, graphErrors: [], unknown: [id], units: [] });
});

test('missing native checks show their inventory and unrelated check errors stay unchanged', () => {
  const native = run('check', 'native-checkpoint-primitives');
  equal(native.status, 1, native.stderr);
  match(native.stdout, /Find mapped code and checks with python3 .*workflow\.py impact IH-NATIVE-CHECKPOINT-1/);

  const unknown = run('check', 'unrecognized-unit');
  equal(unknown.status, 1, unknown.stderr);
  equal(unknown.stdout, "error: no behaviour node 'unrecognized-unit'\ncheck: 0 unit(s), 0 failed\n");

  const invalid = run('check', '--bogus', 'worker-checkpoint-recovery');
  equal(invalid.status, 2);
  equal(invalid.stdout, '');
  match(invalid.stderr, /unknown option --bogus for 'check'/);
});

test('retained recovery impact ties the requirement to production sources and checks', () => {
  const text = run('impact', heap);
  equal(text.status, 0, text.stderr);
  for (const file of [worker, vm, sqlite, supervisor, workerTest, deliveryTest]) {
    ok(text.stdout.includes(file + ':'), file);
  }
  match(text.stdout, /worker sources/);
  match(text.stdout, /worker checks/);

  const json = run('impact', heap, '--json');
  equal(json.status, 0, json.stderr);
  const report = JSON.parse(json.stdout);
  const [unit] = report.units;
  equal(unit.id, 'worker-checkpoint-recovery');
  for (const file of [
    worker, vm, sqlite, supervisor,
    'packages/thixotrope/src/ironhorse/ironhorse-runtime.js',
    'packages/thixotrope/src/platform/node/files.js',
    'packages/thixotrope/src/platform/node/hashes.js',
  ]) anchored(unit.code, file);
  for (const file of [
    workerTest, deliveryTest,
    'packages/thixotrope/scripts/measure-ironhorse-checkpoints.mjs',
    'rust/engine/targets/native/recovery.py',
    'rust/engine/targets/native/test_workflow.py',
    'rust/engine/targets/native/virtual_power.py',
    'rust/engine/targets/native/power_oracle.py',
    'rust/engine/targets/native/device_writes.py',
    'rust/thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c',
  ]) anchored(unit.tests, file);
  equal(report.totals.code, unit.code.length);
  equal(report.totals.tests, unit.tests.length);

  const traceText = run('trace', heap);
  equal(traceText.status, 0, traceText.stderr);
  match(traceText.stdout, new RegExp(`implementation \\(${unit.code.length}\\):`, 'm'));
  match(traceText.stdout, new RegExp(`tests \\(${unit.tests.length}\\):`, 'm'));
  match(traceText.stdout, /integration check: rust\/engine\/spec\/specgraph worker-check/);

  match(traceText.stdout, /separate VM write measurement: .*device-writes\.md#logical-heap-copy-bytes/);
  const legacy = run('trace', 'IH-RECOVERY-COPY-1');
  equal(legacy.status, 0, legacy.stderr);
  match(legacy.stdout, /separate VM write measurement: .*device-writes\.md#logical-heap-copy-bytes/);
  const traced = run('--json', 'trace', heap);
  equal(traced.status, 0, traced.stderr);
  const trace = JSON.parse(traced.stdout);
  deepEqual(trace.impl, unit.code);
  deepEqual(trace.tests, unit.tests);
});

test('first publication traces connect both contracts to the experiment and its checks', () => {
  const native = 'rust/engine/targets/native/';
  const file = native + 'measure_first_publication.py';
  const reverse = run('--json', 'trace', file);
  equal(reverse.status, 0, reverse.stderr);
  /** @type {{ id: string; lines: number[] }[]} */
  const ids = JSON.parse(reverse.stdout).ids;
  for (const id of [heap, 'IH-RECOVERY-STORAGE-1']) {
    const result = run('trace', id);
    equal(result.status, 0, result.stderr);
    match(result.stdout, /first publication experiment: .*device-writes\.md#first-publication-with-the-release-worker/);
    ok(result.stdout.includes('separate publication fault test: python3 -B ' + native + 'publication_recovery.py'));
    const impact = run('impact', id, '--json');
    equal(impact.status, 0, impact.stderr);
    /** @type {{ code: TraceHit[], tests: TraceHit[] }} */
    const unit = JSON.parse(impact.stdout).units[0];
    anchored(unit.code.filter(hit => hit.name.includes('PRAGMA journal_mode=WAL')), sqlite);
    for (const path of [file, native + 'experiments/first-publication.patch',
      native + 'experiments/publication-io.c', native + 'test_first_publication.py',
      native + 'evidence/first-publication.json', native + 'publication_recovery.py',
      native + 'experiments/publication-cuts.patch', native + 'experiments/publication-token.patch',
      native + 'experiments/publication-fault.c']) anchored(unit.tests, path);
    anchored(unit.tests.filter(hit => hit.name.includes('retry.outputBytes')),
      'packages/thixotrope/test/ironhorse/storage-faults.js');
    const lines = unit.tests.filter(hit => hit.file === file).map(hit => hit.line);
    deepEqual(ids.find(entry => entry.id === id)?.lines, lines.sort((a, b) => a - b));
  }
});

test('the private journal interruption evidence traces to its worker and storage contracts', () => {
  const native = 'rust/engine/targets/native/';
  const requirements = [heap, 'IH-RECOVERY-STORAGE-1'];
  const report = native + 'evidence/virtual-power-publication.json';
  const reverse = run('trace', report, '--json');
  equal(reverse.status, 0, reverse.stderr);
  /** @type {{ id: string }[]} */
  const ids = JSON.parse(reverse.stdout).ids;
  deepEqual(ids.map(entry => entry.id).sort(), requirements);
  for (const id of requirements) {
    const text = run('trace', id);
    equal(text.status, 0, text.stderr);
    match(text.stdout, /journal transition interruptions: .*virtual-power\.md#private-journal-transitions/);
    const result = run('impact', id, '--json');
    equal(result.status, 0, result.stderr);
    /** @type {TraceHit[]} */
    const hits = JSON.parse(result.stdout).units[0].tests;
    for (const file of [report, native + 'experiments/publication-power.c']) anchored(hits, file);
    for (const name of ['const start = journalModeCut(phase)', 'def verify_publication_power(',
      'def test_journal_transition_interruptions(']) {
      const hit = hits.find(entry => entry.name === name);
      ok(hit, name);
      anchored([hit], hit.file);
    }
  }
});

test('journal operations and worker checks trace to distinct lines in a shared file', () => {
  for (const { id, file, group, names } of [
    {
      id: 'IH-RECOVERY-INPUT-1',
      file: 'packages/thixotrope/src/store/store-fs.js',
      group: 'code',
      names: ['const readJournalFile =', 'const reopenJournal =',
        'const repairAppend =', 'appendJournal: entry =>', 'inspectJournal: () =>',
        'syncFiles.writeTextAtomic(journalPath, text);', 'writeJournalFile(journal);'],
    },
    {
      id: 'IH-RECOVERY-CUT-1',
      file: 'packages/thixotrope/src/core/durable-worker-transport.js',
      group: 'code',
      names: ['const checkpointInternal =',
        'store.setMeta({ ...store.getMeta(), pendingSnapshot: prepared });',
        'running.snapshot(prepare, sleeping)'],
    },
    {
      id: 'IH-RECOVERY-CUT-1',
      file: supervisor,
      group: 'code',
      names: ['prepare?.(ref, nextToken)', "op: 'checkpoint',", 'token: nextToken,'],
    },
    {
      id: heap,
      file: workerTest,
      group: 'tests',
      names: ['reserved_token_selects_the_durable_heap_after_process_failure',
        'fn supervised_bootstrap_is_durable_only_after_an_explicit_checkpoint('],
    },
  ]) {
    const impact = run('impact', id, '--json');
    equal(impact.status, 0, impact.stderr);
    /** @type {TraceHit[]} */
    const hits = JSON.parse(impact.stdout).units[0][group];
    const locations = hits.filter(hit => hit.file === file);
    deepEqual(locations.map(hit => hit.name).sort(), [...names].sort());
    for (const hit of locations) anchored([hit], file);
    const lines = locations.map(hit => hit.line).sort((a, b) => a - b);
    equal(new Set(lines).size, names.length);
    const reverse = run('--json', 'trace', file);
    equal(reverse.status, 0, reverse.stderr);
    /** @type {{ id: string; lines: number[] }[]} */
    const ids = JSON.parse(reverse.stdout).ids;
    deepEqual(ids.find(entry => entry.id === id)?.lines, lines);
  }
});

test('daemon inspection has a separate measurement from VM interruptions', () => {
  const result = run('trace', 'IH-RECOVERY-IDLE-1');
  equal(result.status, 0, result.stderr);
  match(result.stdout, /separate VM write measurement: .*device-writes\.md#daemon-and-hub/);
  ok(!result.stdout.includes('separate VM interruption test'));
});

test('array capacity links to the paired disk measurement and its oracle', () => {
  const result = run('trace', 'IH-RECOVERY-RESERVE-1');
  equal(result.status, 0, result.stderr);
  match(result.stdout, /paired VM write measurement: .*device-writes\.md#array-writes-on-the-guest-disk/);
  match(result.stdout, /integration check: rust\/engine\/spec\/specgraph worker-check/);
  match(result.stdout, /first sleep array sizes: .*device-writes\.md#array-sizes-at-first-sleep/);
  const sections = run('trace', 'rust/engine/ironhorse-vm/src/side_tables.rs');
  equal(sections.status, 0, sections.stderr);
  for (const id of ['IH-RECOVERY-ARRAYS-1', 'IH-RECOVERY-RESERVE-1']) {
    ok(sections.stdout.includes(id));
  }
  const reverse = run('trace', 'rust/engine/targets/native/array_writes.py');
  equal(reverse.status, 0, reverse.stderr);
  match(reverse.stdout, /IH-RECOVERY-RESERVE-1/);
});

test('workspace movement traces from both requirements to the reader and back', () => {
  const ids = ['IH-RECOVERY-ARRAYS-1', 'IH-RECOVERY-RESERVE-1'];
  for (const id of ids) {
    const result = run('trace', id);
    equal(result.status, 0, result.stderr);
    match(result.stdout, /workspace array movement: .*device-writes\.md#array-rows-across-a-workspace-edit/);
    for (const name of ['fn encode_array_rows_into<', 'fn section_digest(',
      'const readArrays =', 'def compare_rows(', 'def test_recorded_inventory_edit(',
      'evidence/workspace-arrays.json']) {
      ok(result.stdout.includes(name), name);
    }
  }
  for (const path of ['packages/thixotrope/test/ironhorse/workspace-arrays.mjs',
    'rust/engine/targets/native/workspace_arrays.py',
    'rust/engine/targets/native/evidence/workspace-arrays.json']) {
    const reverse = run('trace', path);
    equal(reverse.status, 0, reverse.stderr);
    for (const id of ids) ok(reverse.stdout.includes(id), id);
  }
});

test('interruption evidence is separate from the ordinary worker check', () => {
  const id = 'IH-RECOVERY-REPLAY-1';
  const result = run('trace', id);
  equal(result.status, 0, result.stderr);
  match(result.stdout, /separate VM interruption test: .*virtual-power\.md/);
  const reverse = run('trace', 'rust/engine/targets/native/virtual_power.py');
  equal(reverse.status, 0, reverse.stderr);
  ok(reverse.stdout.includes(id));
  ok(reverse.stdout.includes(heap));
});

test('both sides of recovery lead to the surviving-file observations', () => {
  const file = 'rust/engine/targets/native/test_writeback_evidence.py';
  const reverse = run('trace', file);
  equal(reverse.status, 0, reverse.stderr);
  for (const id of [heap, 'IH-RECOVERY-INPUT-1', 'IH-RECOVERY-EFFECT-1']) {
    ok(reverse.stdout.includes(id));
    const result = run('trace', id);
    equal(result.status, 0, result.stderr);
    match(result.stdout, /pre-sync survivors: .*virtual-power\.md#background-writeback/);
    ok(result.stdout.includes(file));
    ok(result.stdout.includes('def test_recorded_writeback_survivors('));
    if (id !== heap) {
      match(result.stdout, /interrupted journal repair: .*virtual-power\.md#short-destination-appends/);
      match(result.stdout, /surviving repair rename: .*virtual-power\.md#survival-of-a-repaired-journal/);
      ok(result.stdout.includes('def test_recorded_repair_writeback('));
      ok(result.stdout.includes('def verify_repair_writeback('));
      ok(result.stdout.includes('def test_recorded_short_append_repair('));
      ok(result.stdout.includes('def verify_short_appends('));
      ok(result.stdout.includes("boundary('effect-repair-rename',"));
    } else {
      ok(!result.stdout.includes('interrupted journal repair:'));
    }
  }
});

test('passive service measurements trace to worker activity and back', () => {
  const id = 'IH-RECOVERY-IDLE-1';
  const result = run('trace', id);
  equal(result.status, 0, result.stderr);
  match(result.stdout, /passive service windows: .*device-writes\.md#passive-comparison-on-the-target-service/);
  match(result.stdout, /heap size and elapsed time: .*device-writes\.md#heap-size-and-elapsed-time/);
  match(result.stdout, /control socket writes: .*device-writes\.md#control-socket-writes/);
  for (const name of ['const facet = await E(spec.admin).connect();',
    'def verify_status_writes(', 'evidence/status-writes.json', 'const withStatusClient =',
    'evidence/service-size-shared.json', 'const readStatusWithHeapBytes =', 'def size_linked_timings(',
    'def verify_sizes(', 'evidence/service-size.json', 'const images = resolvePath(',
    'const startPhase = snapshotRef === null', 'isPending: () =>', 'pending: entry.transport.isPending() || journal?.pending === true,',
    'const readIdentity =', 'def classify_workers(', 'class ServiceWindowTest(',
    'inspectJournal: () =>', 'def compare_series(', 'evidence/service-windows.json']) {
    ok(result.stdout.includes(name), name);
  }
  for (const path of ['packages/thixotrope/scripts/sample-ironhorse-service.mjs',
    'rust/engine/targets/native/service_window.py',
    'rust/engine/targets/native/service_sizes.py',
    'rust/engine/targets/native/evidence/service-size.json',
    'rust/engine/targets/native/evidence/status-writes.json',
    'packages/thixotrope/resources/control/ephemeral.js']) {
    const reverse = run('trace', path);
    equal(reverse.status, 0, reverse.stderr);
    ok(reverse.stdout.includes(id));
  }
});

test('first sleep file evidence traces to publication and back', () => {
  const native = 'rust/engine/targets/native/';
  const requirements = [heap, 'IH-RECOVERY-IDLE-1'];
  const traces = requirements.map(id => {
    const text = run('trace', id);
    equal(text.status, 0, text.stderr);
    match(text.stdout, /file activity during first sleep: .*device-writes\.md#file-activity-during-first-sleep/);
    const json = run('trace', id, '--json');
    equal(json.status, 0, json.stderr);
    /** @type {{ impl: TraceHit[], tests: TraceHit[] }} */
    const trace = JSON.parse(json.stdout);
    return { id, ...trace };
  });

  for (const [group, file, name] of /** @type {['impl' | 'tests', string, string][]} */ ([
    ['impl', supervisor, 'await rename(heap, destination);'],
    ['impl', 'packages/thixotrope/src/core/durable-worker-transport.js', 'publishSnapshot(snapshot, base, hubDelivery);'],
    ['impl', worker, 'close_store(store)?;'],
    ['impl', sqlite, 'fn commit_verified('],
    ['impl', vmValue, 'pub fn compact_local('],
    ['tests', 'packages/thixotrope/test/ironhorse/service-files.mjs', 'const chunkSpace ='],
    ['tests', native + 'service_files.py', 'def verify_files('],
    ['tests', native + 'virtual-power-init.sh', 'echo 1 > "$service_cgroup/cgroup.freeze"'],
    ['tests', native + 'virtual-power-init.sh', 'node packages/thixotrope/test/ironhorse/service-files.mjs finish'],
    ['tests', native + 'virtual_power.py', 'report["checks"] = verify_files('],
    ['tests', native + 'test_virtual_power.py', 'def test_file_trace_requires_the_four_service_windows_and_clean_unmount('],
    ['tests', native + 'test_service_files.py', 'class ServiceFilesTest('],
    ['tests', native + 'evidence/service-files.json', '"suite": "service-files"'],
  ])) {
    const reverse = run('trace', file, '--json');
    equal(reverse.status, 0, reverse.stderr);
    /** @type {{ id: string, lines: number[] }[]} */
    const ids = JSON.parse(reverse.stdout).ids;
    for (const trace of traces) {
      const hits = trace[group].filter(hit => hit.file === file && hit.name === name);
      equal(hits.length, 1, `${trace.id}: ${file} ${name}`);
      anchored(hits, file);
      ok(ids.find(entry => entry.id === trace.id)?.lines.includes(hits[0].line), `${trace.id}: ${file}`);
    }
  }
});

test('workspace inventory impact and reverse traces include the source and paired evidence', () => {
  const native = 'rust/engine/targets/native/';
  const trace = run('trace', inventory);
  equal(trace.status, 0, trace.stderr);
  match(trace.stdout, /workspace inventory comparison: .*device-writes\.md#workspace-inventory/);
  const impact = run('impact', inventory, '--json');
  equal(impact.status, 0, impact.stderr);
  /** @type {{ code: TraceHit[], tests: TraceHit[] }} */
  const unit = JSON.parse(impact.stdout).units[0];

  for (const [group, file, name] of /** @type {['code' | 'tests', string, string][]} */ ([
    ['code', 'packages/thixotrope/src/control/workspaces.js', 'export const splitInventorySource = source => {'],
    ['code', 'packages/ocapn/src/syrup/encode.js', 'function writeString(bufferWriter, value)'],
    ['code', 'rust/endo/xsnap/src/polyfills.js', 'globalThis.TextDecoder = class TextDecoder'],
    ['code', 'rust/engine/ironhorse-vm/src/interp/natives/dispatch.rs', 'NativeMethod::ArrayJoin => {'],
    ['code', boot, 'globalThis.TextDecoder = class TextDecoder'],
    ['code', workerPeerBundle, '.thixotropeDispatch = dispatch'],
    ['tests', 'packages/thixotrope/test/workspaces.test.js', 'workspace inventory bootstrap preserves identity and entries across restart'],
    ['tests', native + 'recovery.py', '"test/workspaces.test.js"'],
    ['tests', native + 'test_service_files.py', 'def test_workspace_inventory_savings('],
    ['tests', native + 'evidence/service-files.json', '"suite": "service-files"'],
    ['tests', native + 'evidence/service-files-inventory.json', '"suite": "service-files"'],
  ])) {
    const hits = unit[group].filter(hit => hit.file === file && hit.name === name);
    equal(hits.length, 1, `${file} ${name}`);
    // The native CI job checks the graph before building the worker bundles.
    if ((file === boot || file === workerPeerBundle) && !existsSync(join(repo, file))) {
      equal(hits[0].origin, 'retained', file);
      equal(hits[0].line, null, file);
      ok(trace.stdout.includes(file + ':unresolved'), file);
      continue;
    }
    anchored(hits, file);
    const reverse = run('trace', file, '--json');
    equal(reverse.status, 0, reverse.stderr);
    /** @type {{ id: string, lines: number[] }[]} */
    const ids = JSON.parse(reverse.stdout).ids;
    ok(ids.find(entry => entry.id === inventory)?.lines.includes(hits[0].line), file);
  }
});

test('text decoding impact traces the worker path and both installed bundles', () => {
  const id = 'IH-RECOVERY-TEXT-1';
  const result = run('impact', id, '--json');
  equal(result.status, 0, result.stderr);
  /** @type {{ id: string, code: TraceHit[], tests: TraceHit[] }} */
  const [unit] = JSON.parse(result.stdout).units;
  equal(unit.id, 'worker-checkpoint-recovery');

  const joinDecoded = "return out.join('');";
  const decodeText = "type: 'string', value: textDecoder.decode(valueBytes)";
  const caseName =
    'native worker decodes repeated 23000-byte text arguments at default limits';
  for (const [group, file, name] of /** @type {['code' | 'tests', string, string][]} */ ([
    ['code', worker, 'fn deliver('],
    ['code', 'packages/thixotrope/src/core/worker-peer-xs.js', 'const frame = decodeBase64(message.b64);'],
    ['code', 'packages/ocapn/src/syrup/decode.js', decodeText],
    ['code', 'rust/endo/xsnap/src/polyfills.js', joinDecoded],
    ['code', 'rust/engine/ironhorse-vm/src/interp/natives/string.rs', 'NativeMethod::StringFromCharCode => {'],
    ['code', 'rust/engine/ironhorse-vm/src/interp/natives/dispatch.rs', 'NativeMethod::ArrayPush => {'],
    ['code', 'rust/engine/ironhorse-vm/src/interp/natives/dispatch.rs', 'NativeMethod::ArrayJoin => {'],
    ['code', boot, joinDecoded],
    ['code', workerPeerBundle, decodeText],
    ['tests', 'packages/thixotrope/test/ironhorse/scenarios.js', caseName],
    ['tests', 'rust/engine/targets/native/recovery.py', `"${caseName}",`],
  ])) {
    const hits = unit[group].filter(hit => hit.file === file && hit.name === name);
    equal(hits.length, 1, `${file} ${name}`);
    if ((file === boot || file === workerPeerBundle) && !existsSync(join(repo, file))) {
      equal(hits[0].origin, 'retained', file);
      equal(hits[0].line, null, file);
      continue;
    }
    anchored(hits, file);
    const reverse = run('trace', `${file}:${hits[0].line}`, '--json');
    equal(reverse.status, 0, reverse.stderr);
    /** @type {{ id: string }[]} */
    const ids = JSON.parse(reverse.stdout).ids;
    ok(ids.some(entry => entry.id === id), `${file}:${hits[0].line}`);
  }
});

test('recovery impact connects each failure mode to the code and its witnesses', () => {
  const fixture = 'packages/thixotrope/test/ironhorse/';
  const host = 'packages/thixotrope/src/';
  /** @type {[string, string[], string[]][]} */
  const cases = [
    [
      'IH-RECOVERY-ARRAYS-1',
      [worker, supervisor, host + 'core/worker-peer-xs.js', host + 'core/durable-worker-transport.js',
        'packages/thixotrope/scripts/bundle-ironhorse-worker.mjs',
        'rust/engine/ironhorse-vm/src/interp/persist.rs',
        'rust/engine/ironhorse-snapshot/src/snapshot_roster.rs',
        'rust/engine/ironhorse-snapshot/src/image.rs', vm, sqlite],
      ['packages/thixotrope/scripts/measure-ironhorse-arrays.mjs',
        'rust/engine/targets/native/worker_arrays.py', 'rust/engine/targets/native/array_results.py',
        'rust/engine/targets/native/recovery.py', sqlite],
    ],
    [
      'IH-RECOVERY-RESERVE-1',
      [vm, sqlite, 'rust/engine/ironhorse-snapshot/src/image.rs',
        worker, supervisor, host + 'core/durable-worker-transport.js'],
      [sqlite, 'rust/engine/targets/native/recovery.py', 'rust/engine/targets/native/worker_arrays.py',
        'rust/engine/targets/native/test_array_results.py', 'rust/engine/targets/native/array_writes.py',
        'rust/engine/targets/native/test_array_writes.py', 'rust/engine/targets/native/virtual_power.py',
        'rust/engine/targets/native/virtual-power-init.sh', 'rust/engine/targets/native/test_virtual_power.py',
        'packages/thixotrope/scripts/measure-ironhorse-arrays.mjs',
        'packages/thixotrope/scripts/device-sample.mjs'],
    ],
    [
      'IH-RECOVERY-EDGES-1',
      [worker, sqlite, 'rust/engine/ironhorse-snapshot/src/store.rs',
        'rust/engine/ironhorse-snapshot/src/machine.rs'],
      [sqlite, 'rust/endo/ironhorse-store-sqlite/tests/query_gc.rs',
        'rust/engine/targets/native/recovery.py', 'rust/engine/targets/native/device_writes.py'],
    ],
    [
      'IH-RECOVERY-OPEN-1',
      [worker, sqlite],
      ['rust/endo/ironhorse-store-sqlite/tests/writer_exclusion.rs',
        fixture + 'virtual-power.mjs', 'rust/engine/targets/native/device_writes.py'],
    ],
    [
      'IH-RECOVERY-IDLE-1',
      [worker, supervisor, host + 'control/supervisor.js', host + 'control/measured-engine.js',
        host + 'core/daemon.js', host + 'core/durable-worker-transport.js',
        host + 'store/store-fs.js', host + 'net/hub.js', host + 'net/hub-state.js'],
      ['packages/thixotrope/test/incremental-checkpoint-transport.test.js',
        fixture + 'supervisor.js', 'packages/thixotrope/test/start-notice.test.js',
        'packages/thixotrope/scripts/measure-ironhorse-daemon.mjs',
        'packages/thixotrope/scripts/device-sample.mjs',
        'rust/engine/targets/native/device_writes.py', 'rust/engine/targets/native/test_device_writes.py'],
    ],
    [
      'IH-RECOVERY-INPUT-1',
      [host + 'core/durable-worker-transport.js', host + 'store/store-fs.js',
        host + 'net/hub.js', host + 'platform/node/sync-files.js'],
      ['packages/thixotrope/test/daemon-journal-recovery.test.js',
        'packages/thixotrope/test/worker-journal-append.test.js',
        'packages/thixotrope/test/worker-store-journal.test.js'],
    ],
    [
      'IH-RECOVERY-EFFECT-1',
      [worker, host + 'core/daemon.js', host + 'net/hub.js', host + 'core/durable-worker-transport.js'],
      [fixture + 'observed-hub.mjs', fixture + 'reliability.js', fixture + 'virtual-power.mjs',
        'rust/engine/targets/native/virtual_power.py', 'rust/engine/targets/native/power_oracle.py'],
    ],
    [
      'IH-RECOVERY-STORAGE-1',
      [worker, sqlite, host + 'platform/node/sync-files.js', host + 'store/store-fs.js'],
      [workerTest, 'rust/engine/targets/native/test_worker_io.py', fixture + 'storage-faults.js',
        'rust/thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c'],
    ],
    [
      'IH-RECOVERY-WAKE-1',
      [worker, vm, vmValue, sqlite, supervisor, 'rust/engine/ironhorse-vm/src/interp/natives/buffer.rs'],
      [worker, bufferTest, 'rust/engine/targets/native/test_worker_reads.py'],
    ],
    [
      'IH-RECOVERY-OBJECTS-1',
      [worker, vm, sqlite, supervisor, 'rust/engine/ironhorse-vm/src/interp/persist.rs',
        'rust/engine/ironhorse-vm/src/interp/gc.rs', 'rust/engine/ironhorse-vm/src/gc.rs'],
      [sqlite, 'rust/engine/targets/native/test_worker_objects.py',
        'rust/engine/targets/native/measure_object_wake.py',
        'rust/engine/targets/native/test_object_wake.py',
        'rust/engine/targets/native/evidence/object-wake.json',
        'rust/engine/targets/native/evidence/object-wake-repeat.json',
        'rust/thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c'],
    ],
    [
      'IH-RECOVERY-FAULT-1',
      [worker, vm, sqlite, supervisor, host + 'core/durable-worker-transport.js'],
      [fixture + 'storage-faults.js', 'rust/engine/targets/native/test_worker_resume.py'],
    ],
    [
      'IH-RECOVERY-FOLD-1',
      [worker, vm, sqlite, supervisor, host + 'core/durable-worker-transport.js',
        host + 'store/store-fs.js'],
      [fixture + 'process-daemon.mjs', fixture + 'virtual-power.mjs',
        'rust/thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c',
        'rust/engine/targets/native/virtual_power.py', 'rust/engine/targets/native/power_oracle.py',
        'rust/engine/targets/native/test_virtual_power.py', 'rust/engine/targets/native/test_power_oracle.py',
        'rust/engine/targets/native/test_writeback_evidence.py',
        'rust/engine/targets/native/evidence/virtual-power-partial-fold.json'],
    ],
    [
      'IH-RECOVERY-COPY-1',
      [worker, supervisor, host + 'platform/node/files.js', host + 'ironhorse/ironhorse-runtime.js',
        host + 'core/durable-worker-transport.js', host + 'platform/node/hashes.js'],
      [fixture + 'storage-faults.js', 'rust/engine/targets/native/recovery.py',
        'packages/thixotrope/scripts/measure-ironhorse-checkpoints.mjs',
        'rust/engine/targets/native/device_writes.py', 'rust/engine/targets/native/test_workflow.py',
        'rust/thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c'],
    ],
    [
      'IH-RECOVERY-RESYNC-1',
      [worker, sqlite, host + 'ironhorse/ironhorse-engine.js', host + 'core/durable-worker-transport.js'],
      [worker, fixture + 'storage-faults.js'],
    ],
  ];
  for (const [id, sources, checks] of cases) {
    const result = run('impact', id, '--json');
    equal(result.status, 0, result.stderr);
    const [unit] = JSON.parse(result.stdout).units;
    for (const file of sources) anchored(unit.code, file);
    for (const file of checks) anchored(unit.tests, file);
  }
});

test('native checkpoint impact resolves owned implementation and test annotations', () => {
  const result = run('impact', nativeCheckpoint, '--json');
  equal(result.status, 0, result.stderr);
  /** @type {{ units: { id: string; code: TraceHit[]; tests: TraceHit[] }[] }} */
  const report = JSON.parse(result.stdout);
  const [unit] = report.units;
  equal(unit.id, 'native-checkpoint-primitives');
  for (const file of [vm, vmValue, sqlite]) {
    anchored(unit.code.filter(hit => hit.name === `req: ${nativeCheckpoint}`), file);
  }
  ok(unit.code.every(hit => hit.file !== bufferTest));

  for (const [file, names] of [
    [vm, [
      'eager_restore_reuses_the_owned_chunk_allocation',
      'eager_restore_rejects_an_invalid_free_entry',
    ]],
    [bufferTest, [
      'restored_buffer_native_writes_dirty_only_destination_extents',
      'buffer_forward_copy_keeps_overlap_order_and_dirties_only_its_destination',
      'lazy_buffer_checkpoint_preserves_bytes_beside_boundary_write',
      'lazy_view_reads_fault_only_intersecting_interior_extents',
    ]],
  ]) {
    const checks = unit.tests.filter(hit => hit.file === file);
    deepEqual(checks.map(hit => hit.name), names);
    for (const check of checks) anchored([check], check.file);
  }
});

test('worker crash-consistency impact connects checkpoint handoffs to their witnesses', () => {
  const result = run('impact', crashConsistency, '--json');
  equal(result.status, 0, result.stderr);
  /** @type {{
   *   inputs: { arg: string; kind: string }[];
   *   units: { id: string; code: TraceHit[]; tests: TraceHit[] }[];
   * }} */
  const report = JSON.parse(result.stdout);
  equal(report.inputs.find(input => input.arg === crashConsistency)?.kind, 'decision');

  const host = 'packages/thixotrope/src/';
  const native = 'rust/engine/targets/native/';
  const transport = host + 'core/durable-worker-transport.js';
  const store = host + 'store/store-fs.js';
  const witnesses = {
    'native-checkpoint-primitives': {
      code: [[nativeCheckpoint, sqlite, `req: ${nativeCheckpoint}`]],
      tests: [[nativeRollback, 'rust/endo/ironhorse-store-sqlite/tests/native_delivery_checkpoint.rs',
        'failed_delivery_requires_checkpoint_restore']],
    },
    'checkpoint-policy': {
      code: [
        ['IH-POLICY-BOOT-1', worker, 'Event::Boot,'],
        ['IH-POLICY-REQUEST-1', worker, 'let event = Event::Checkpoint {'],
        ['IH-POLICY-STOP-1', worker, 'Event::Close,'],
      ],
      tests: [['IH-POLICY-BOOT-1', workerTest,
        'fn supervised_bootstrap_is_durable_only_after_an_explicit_checkpoint(']],
    },
    'worker-checkpoint-recovery': {
      code: [
        ['IH-RECOVERY-BOOT-1', worker, 'fn supervise_lock('],
        ['IH-RECOVERY-RESYNC-1', worker, 'SqliteHeapStore::open_with_wal_fence('],
        [heap, sqlite, 'fn commit_verified('],
        ['IH-RECOVERY-INPUT-1', store, 'appendJournal: entry =>'],
        ['IH-RECOVERY-CUT-1', transport, 'store.setMeta({ ...store.getMeta(), pendingSnapshot: prepared });'],
        ['IH-RECOVERY-STORAGE-1', transport, 'publishSnapshot(snapshot, base, hubDelivery);'],
        ['IH-RECOVERY-REPLAY-1', store, 'truncateJournal: upTo =>'],
        ['IH-RECOVERY-REPLAY-1', transport, 'const entries = store.readJournal(cut);'],
        ['IH-RECOVERY-EFFECT-1', transport, 'sequenceNumber: outboundBase + seenOutbound,'],
        ['IH-RECOVERY-EFFECT-1', host + 'net/hub.js', 'deliverBatch: frames =>'],
      ],
      tests: [
        ['IH-RECOVERY-REPLAY-1', workerTest,
          'fn lost_torn_and_complete_successor_wal_select_the_matching_checkpoint('],
        ['IH-RECOVERY-EFFECT-1', 'packages/thixotrope/test/ironhorse/reliability.js',
          'multi-frame worker effects replay across SIGKILL boundaries'],
        ['IH-RECOVERY-STORAGE-1', native + 'test_first_publication.py',
          'def test_journal_transition_interruptions('],
        ['IH-RECOVERY-FOLD-1', native + 'virtual_power.py',
          'observations["interrupted"] = start(PARTIAL_FOLD)'],
        ['IH-RECOVERY-FOLD-1', native + 'test_writeback_evidence.py', 'def test_recorded_partial_fold('],
      ],
    },
  };
  for (const [unitId, groups] of Object.entries(witnesses)) {
    const unit = report.units.find(entry => entry.id === unitId);
    ok(unit, unitId);
    for (const group of /** @type {const} */ (['code', 'tests'])) {
      for (const [id, file, name] of groups[group]) {
        const hit = unit[group].find(entry =>
          entry.file === file && entry.name === name && entry.ids?.includes(id));
        ok(hit, `${unitId} needs a ${id} ${group} anchor in ${file} for ${name}`);
        anchored([hit], file);
      }
    }
  }
});

test('impact expands decisions, holes, nodes and multiple inputs with generated policy citations', () => {
  const result = run(
    '--json', 'impact', 'worker-publication', 'worker-recovery-power-loss',
    'worker-checkpoint-recovery', 'checkpoint-policy', heap,
  );
  equal(result.status, 0, result.stderr);
  const report = JSON.parse(result.stdout);
  deepEqual(report.inputs.map(/** @param {{ kind: string }} input */ input => input.kind), [
    'decision', 'hole', 'node', 'node', 'requirement',
  ]);
  const [policy, recovery] = report.units;
  equal(policy.id, 'checkpoint-policy');
  ok(policy.code.some(/** @param {{ file: string }} hit */ hit =>
    hit.file === 'gen/checkpoint-policy/src/lib.rs'));
  ok(policy.tests.some(/** @param {{ file: string }} hit */ hit =>
    hit.file === 'gen/checkpoint-policy/check/checks.rs'));
  const request = 'IH-POLICY-REQUEST-1';
  const caller = policy.code.find(/** @param {{ name: string }} hit */ hit =>
    hit.name === 'let event = Event::Checkpoint {');
  ok(caller);
  anchored([caller], worker);
  deepEqual(caller.ids, [request]);
  const check = policy.tests.find(/** @param {{ file: string; ids?: string[] }} hit */ hit =>
    hit.file === workerTest && hit.ids?.includes(request));
  ok(check);
  anchored([check], workerTest);

  const reverse = run('trace', worker, '--json');
  equal(reverse.status, 0, reverse.stderr);
  const citation = JSON.parse(reverse.stdout).ids.find(
    /** @param {{ id: string }} entry */ entry => entry.id === request,
  );
  ok(citation);
  deepEqual(citation.lines, [caller.line]);

  equal(recovery.id, 'worker-checkpoint-recovery');
  equal(recovery.code.filter(/** @param {{ file: string; name: string }} hit */ hit =>
    hit.file === worker && hit.name === 'fn serve_heap(').length, 1);

  const policyOnly = run('impact', 'checkpoint-policy');
  equal(policyOnly.status, 0, policyOnly.stderr);
  match(policyOnly.stdout, /worker-checkpoint-recovery  \(depends on checkpoint-policy\)/);
});

test('impact preserves usage errors and unknown IDs with or without a recognized input', () => {
  for (const args of [[], ['--bogus'], [heap, '--root']]) {
    const invalid = run('impact', ...args);
    equal(invalid.status, 2);
    equal(invalid.stdout, '');
    ok(invalid.stderr);
  }

  const unknown = 'IH-UNKNOWN-999';
  const text = run('impact', unknown, heap);
  equal(text.status, 1);
  match(text.stderr, /is not a decision, upstream record, hole, requirement ID or node id/);
  ok(text.stdout.includes(worker + ':'));

  const json = run('impact', unknown, '--json');
  equal(json.status, 1);
  equal(json.stderr, '');
  const impact = JSON.parse(json.stdout);
  deepEqual(impact.unknown, [unknown]);
  deepEqual(impact.units, []);

  const trace = run('trace', unknown, '--json');
  equal(trace.status, 1);
  equal(JSON.parse(trace.stdout).known, false);
});

test('Array encoding vectors identify the live rows, SQLite write and retry checks', () => {
  const path = 'spec/registries/worker-array-encoding-vectors.md';
  const result = run('impact', path, '--json');
  equal(result.status, 0, result.stderr);
  const report = JSON.parse(result.stdout);
  deepEqual(report.inputs, [
    { arg: path, kind: 'registry', requirements: [nativeCheckpoint, 'IH-RECOVERY-ARRAYS-1'] },
  ]);
  /** @type {{ id: string, code: TraceHit[], tests: TraceHit[] }[]} */
  const units = report.units;
  const unit = units.find(entry => entry.id === 'worker-checkpoint-recovery');
  ok(unit);
  anchored(unit.code.filter(hit => hit.name === 'pub fn arrays_rows('),
    'rust/engine/ironhorse-vm/src/interp/persist.rs');
  anchored(unit.code.filter(hit => hit.name === 'let rows = interp.arrays_rows();'), vm);
  anchored(unit.code.filter(hit => hit.name === 'write_section_updates(&tx, updates)?;'), sqlite);
  anchored(unit.tests.filter(hit => hit.name.includes('dirty_array_checkpoint_encodes_borrowed_rows')), vm);
  anchored(unit.tests.filter(hit => hit.name.includes('mixed_arrays_and_arguments_survive_rollback')), sqlite);
});

test('a worker status registry path traces its declared requirement and source line', () => {
  const path = 'spec/registries/worker-status-write-vectors.md';
  const id = 'IH-RECOVERY-IDLE-1';
  const text = run('trace', 'rust/engine/' + path);
  equal(text.status, 0, text.stderr);
  ok(text.stdout.includes(id));

  const result = run('trace', path, '--json');
  equal(result.status, 0, result.stderr);
  const trace = JSON.parse(result.stdout);
  const definition = run('trace', id, '--json');
  equal(definition.status, 0, definition.stderr);
  const req = JSON.parse(definition.stdout).requirement;
  const lines = readFileSync(join(engine, path), 'utf8').split('\n');
  deepEqual(trace, {
    file: path,
    line: null,
    ids: [{
      id,
      known: true,
      text: req.text,
      owner: req.owner,
      where: `${req.file}:${req.line}`,
      lines: [lines.indexOf('  - ' + id) + 1],
    }],
  });
});

test('a registry declaration traces only the requirement on that line', () => {
  const registry = 'spec/registries/worker-recovery-vectors.md';
  const id = 'IH-RECOVERY-INTENT-1';
  const lines = readFileSync(join(engine, registry), 'utf8').split('\n');
  const line = lines.indexOf('  - ' + id) + 1;
  ok(line);
  const arg = `${registry}:${line}`;
  const result = run('trace', arg, '--json');
  equal(result.status, 0, result.stderr);
  const trace = JSON.parse(result.stdout);
  equal(trace.line, line);
  equal(trace.ids.length, 1);
  equal(trace.ids[0].id, id);
  const text = run('trace', arg);
  equal(text.status, 0, text.stderr);
  ok(text.stdout.includes(id));
  ok(!text.stdout.includes('IH-RECOVERY-REPLAY-1'));
});

test('document impact preserves paths and matches ID impact in a mixed query', () => {
  const registry = 'spec/registries/worker-recovery-vectors.md';
  const decision = 'rust/engine/spec/decisions/worker-publication.md';
  const policy = join(engine, 'spec/nodes/checkpoint-policy.md');
  const replay = 'IH-RECOVERY-REPLAY-1';
  const intent = 'IH-RECOVERY-INTENT-1';
  const baseline = run(
    'impact', replay, intent, 'worker-publication', 'checkpoint-policy', heap, '--json',
  );
  equal(baseline.status, 0, baseline.stderr);
  const result = run('impact', registry, decision, policy, heap, '--json');
  equal(result.status, 0, result.stderr);
  const impact = JSON.parse(result.stdout);
  const expected = JSON.parse(baseline.stdout);
  deepEqual(impact.inputs, [
    { arg: registry, kind: 'registry', requirements: [intent, replay] },
    { ...expected.inputs[2], arg: decision },
    { ...expected.inputs[3], arg: policy },
    expected.inputs[4],
  ]);
  deepEqual(impact.units, expected.units);
  deepEqual(impact.dependents, expected.dependents);
  deepEqual(impact.totals, expected.totals);
  deepEqual(impact.unknown, []);

  const unknown = 'spec/worker-recovery-vectors.md';
  const mixed = run('impact', registry, unknown, '--json');
  equal(mixed.status, 1, mixed.stderr);
  const partial = JSON.parse(mixed.stdout);
  deepEqual(partial.unknown, [unknown]);
  deepEqual(partial.inputs, [impact.inputs[0]]);
  equal(partial.totals.requirements, 2);
});

test('doctor reports invalid registry mappings in text and JSON', t => {
  const temp = mkdtempSync(join(tmpdir(), 'ironhorse-registry-'));
  t.after(() => rmSync(temp, { recursive: true, force: true }));
  const root = join(temp, 'rust/engine');
  mkdirSync(join(root, 'targets'), { recursive: true });
  cpSync(spec, join(root, 'spec'), { recursive: true });
  symlinkSync(join(engine, 'targets/rust'), join(root, 'targets/rust'), 'dir');
  symlinkSync(join(engine, '.specgraph'), join(root, '.specgraph'), 'dir');

  const name = 'invalid-worker-vectors.md';
  const id = 'IH-RECOVERY-IDLE-1';
  const path = join(root, 'spec/registries', name);
  writeFileSync(path, `---\naffects:\n  - ${id}\ntags:\n  - vector\n---\n`);
  const valid = run('trace', path, '--root', root, '--json');
  equal(valid.status, 0, valid.stderr);
  equal(JSON.parse(valid.stdout).ids[0].id, id);
  const cases = [
    ['inline with unrelated list', `---\naffects: [${id}]\ntags:\n  - ${id}\n---\n`],
    ['missing', '# Missing frontmatter\n'],
    ['malformed', `---\naffects: [${id}]\n---\n`],
    ['empty', '---\naffects:\n---\n'],
    ['duplicate', `---\naffects:\n  - ${id}\n  - ${id}\n---\n`],
    ['unknown', '---\naffects:\n  - IH-RECOVERY-UNKNOWN-1\n---\n'],
    ['omitted', `---\naffects:\n  - ${id}\n---\n\nSee ${heap}.\n`],
  ];
  for (const [label, content] of cases) {
    writeFileSync(path, content);
    const result = run('doctor', '--json', '--root', root);
    ok(result.status, label);
    const report = JSON.parse(result.stdout);
    equal(report.ok, false, label);
    ok(report.checks.some(/** @param {{ message: string }} check */ check =>
      check.message.includes(name)), label);
  }

  const text = run('doctor', '--root', root);
  ok(text.status);
  ok((text.stdout + text.stderr).includes(name));
  const failed = text.stdout.match(/^FAIL  /gm)?.length ?? 0;
  const notes = text.stdout.match(/^note  /gm)?.length ?? 0;
  ok(text.stdout.includes(`doctor: ${failed} failed`));
  if (notes) ok(text.stdout.includes(`, ${notes} note`));

  const linked = join(root, 'spec/registries/worker-status-write-vectors.md');
  writeFileSync(linked, `---\naffects:\n  - ${heap}\n---\n`);
  const incomplete = run('doctor', '--root', root);
  equal(incomplete.status, 1);
  match(incomplete.stdout, /worker-status-write-vectors.md.*IH-RECOVERY-IDLE-1/);
  rmSync(linked);
  const missing = run('doctor', '--root', root);
  equal(missing.status, 1);
  match(missing.stdout, /missing registry spec\/registries\/worker-status-write-vectors.md/);
});

test('impact keeps missing bundles visible and resolves them when present', t => {
  const temp = mkdtempSync(join(tmpdir(), 'ironhorse-impact-'));
  t.after(() => rmSync(temp, { recursive: true, force: true }));
  const root = join(temp, 'rust/engine');
  const targets = join(root, 'targets');
  mkdirSync(join(targets, 'native/recipes'), { recursive: true });
  cpSync(spec, join(root, 'spec'), { recursive: true });
  cpSync(
    join(engine, 'targets/native/recipes/worker-recovery.json'),
    join(targets, 'native/recipes/worker-recovery.json'),
  );
  symlinkSync(join(engine, 'targets/rust'), join(targets, 'rust'), 'dir');

  const json = run('impact', 'IH-RECOVERY-BOOT-1', '--json', '--root', root);
  equal(json.status, 0, json.stderr);
  const hits = JSON.parse(json.stdout).units[0].code;
  const hit = hits.find(/** @param {{ file: string }} entry */ entry => entry.file === boot);
  ok(hit, boot);
  equal(hit.line, null);
  equal(hit.note, 'worker bundles');
  const text = run('impact', 'IH-RECOVERY-BOOT-1', `--root=${root}`);
  equal(text.status, 0, text.stderr);
  ok(text.stdout.includes(boot + ':unresolved'));

  const file = join(temp, boot);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, '\n' + hit.name + '\n');
  const built = run('impact', 'IH-RECOVERY-BOOT-1', '--json', '--root', root);
  equal(built.status, 0, built.stderr);
  const resolved = JSON.parse(built.stdout).units[0].code;
  equal(resolved.find(/** @param {{ file: string }} entry */ entry => entry.file === boot).line, 2);
});

test('recorded VM results trace back to journal acceptance and replay', () => {
  const journal = ['IH-RECOVERY-INPUT-1', 'IH-RECOVERY-EFFECT-1'];
  for (const suite of ['short-append', 'repair-writeback', 'writeback']) {
    const file = `rust/engine/targets/native/evidence/virtual-power-${suite}.json`;
    const result = run('--json', 'trace', file);
    equal(result.status, 0, result.stderr);
    /** @type {{ id: string }[]} */
    const ids = JSON.parse(result.stdout).ids;
    deepEqual(ids.map(entry => entry.id).sort(),
      (suite === 'writeback' ? [...journal, heap] : [...journal]).sort());
  }
  for (const id of journal) {
    const result = run('--json', 'trace', id);
    equal(result.status, 0, result.stderr);
    /** @type {{ impl: TraceHit[]; tests: TraceHit[] }} */
    const { impl, tests } = JSON.parse(result.stdout);
    for (const anchor of [
      'syncFiles.writeTextAtomic(journalPath, text);',
      'writeJournalFile(journal);',
      'fs.renameSync(scratch, path)',
      'BigInt(hubSequence) <= receivedHubSequence',
      'decodeHex(session.queue[0]),',
      '(session.requireAcceptance && accepted !== true)',
      'session.queueSequences.shift()',
    ]) {
      const hit = impl.find(entry => entry.name === anchor);
      ok(hit, anchor);
      anchored([hit], hit.file);
    }
    for (const suite of ['short-append', 'repair-writeback', 'writeback']) {
      anchored(tests, `rust/engine/targets/native/evidence/virtual-power-${suite}.json`);
    }
  }
});



const flushRequirements = [
  'IH-RECOVERY-STORAGE-1',
  'IH-RECOVERY-RESYNC-1',
  'IH-RECOVERY-REPLAY-1',
];

test('WAL flush trials trace the held request, release and recovery witnesses', () => {
  const native = 'rust/engine/targets/native/';
  const fixture = 'packages/thixotrope/test/ironhorse/';
  const cases = [
    [fixture + 'virtual-power.mjs', 'nativeSync = await observeWalFlush({'],
    [fixture + 'flush-witness.mjs', 'export const observeWalFlush ='],
    [fixture + 'flush-witness.mjs', 'const syscallRaw = readFileSync('],
    ['rust/thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c',
      'if (commit && (cut == BEFORE_SYNC || cut == PENDING_SYNC))'],
    ['rust/thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c',
      'if (commit && cut == PENDING_SYNC) {'],
    [native + 'virtual_power.py', 'gate.wait_held()'],
    [native + 'virtual_power.py', 'gate.release()'],
    [native + 'virtual_power.py', 'report["checks"] = verify_flushes(observations)'],
    [native + 'flush_gate.py', 'self._monitor("break flush_to_os", deadline)'],
    [native + 'flush_witness.py', 'def verify_pending('],
    [native + 'power_oracle.py', 'def native_flush_result('],
    [native + 'power_oracle.py', 'def verify_flushes('],
    [native + 'test_flush_gate.py', 'class FlushGateTest('],
    [native + 'test_power_oracle.py', 'class FlushOracleTest('],
  ];
  for (const id of flushRequirements) {
    const impact = run('impact', id, '--json');
    equal(impact.status, 0, impact.stderr);
    /** @type {TraceHit[]} */
    const hits = JSON.parse(impact.stdout).units[0].tests;
    for (const [file, name] of cases) {
      anchored(hits.filter(hit => hit.name === name), file);
    }

    const trace = run('trace', id);
    equal(trace.status, 0, trace.stderr);
    ok(trace.stdout.includes('rust/engine/targets/native/virtual-power.md#pending-wal-flush'));
    ok(trace.stdout.includes(
      "python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_flush_witness.py'",
    ));
  }
  const unrelated = run('trace', heap);
  equal(unrelated.status, 0, unrelated.stderr);
  ok(!unrelated.stdout.includes('#pending-wal-flush'));
});

test('recorded WAL flush results trace back to storage, resync and replay', () => {
  const native = 'rust/engine/targets/native/';
  const file = native + 'evidence/virtual-power-flush.json';
  const reverse = run('--json', 'trace', file);
  equal(reverse.status, 0, reverse.stderr);
  /** @type {{ id: string; lines: number[] }[]} */
  const ids = JSON.parse(reverse.stdout).ids;
  deepEqual(ids.map(entry => entry.id).sort(), [...flushRequirements].sort());

  for (const id of flushRequirements) {
    const trace = run('--json', 'trace', id);
    equal(trace.status, 0, trace.stderr);
    /** @type {TraceHit[]} */
    const tests = JSON.parse(trace.stdout).tests;
    anchored(tests, file);
    anchored(tests.filter(hit => hit.name === 'class FlushEvidenceTest('),
      native + 'test_flush_witness.py');
    deepEqual(ids.find(entry => entry.id === id)?.lines,
      [tests.find(hit => hit.file === file)?.line]);
  }
});
