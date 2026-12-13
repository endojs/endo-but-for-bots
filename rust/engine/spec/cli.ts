import { resolve } from 'node:path';

import {
  type Impact,
  type Requirement,
  type RunResult,
  firstLine,
  loadSpec,
  runAsync,
} from '../.specgraph/workflow/tools/specgraph.ts';
import { retainedStatus, retainedTraceHits } from '../targets/rust/retained.ts';
import { impactDocuments } from './document-impact.ts';
import { registryDoctor, registryTrace } from './registries.ts';

type RetainedHit = ReturnType<typeof retainedTraceHits>[number];
type Hit = Impact['units'][number]['code'][number] | RetainedHit;
type ImpactGroup = Omit<Impact['units'][number], 'code' | 'tests'> & {
  code: Hit[];
  tests: Hit[];
};
type ImpactReport = Omit<Impact, 'units'> & { units: ImpactGroup[] };

function withRetainedImpact(root: string, impact: Impact): ImpactReport | undefined {
  let mapped = false;
  const units = impact.units.map(group => {
    const hits = retainedTraceHits(root, group.requirements.map(req => req.id));
    mapped ||= hits.length > 0;
    return {
      ...group,
      code: [...group.code, ...hits.filter(hit => hit.kind === 'req')],
      tests: [...group.tests, ...hits.filter(hit => hit.kind === 'test')],
    };
  });
  if (!mapped) return undefined;
  const count = (key: 'code' | 'tests') =>
    new Set(units.flatMap(group => group[key].map(hit => `${hit.file}:${hit.line}`))).size;
  return {
    ...impact,
    units,
    totals: { ...impact.totals, code: count('code'), tests: count('tests') },
  };
}

function formatHit(hit: Hit): string {
  if ('origin' in hit) {
    const suffix = hit.line ?? (hit.name ? 'unresolved' : '');
    const location = suffix === '' ? hit.file : `${hit.file}:${suffix}`;
    return `${location}${hit.name ? `  ${hit.name}` : ''}  (${hit.note}, ${hit.ids.join(', ')})`;
  }
  const location = `${hit.file}:${hit.line}`;
  if (hit.kind === 'req') return location;
  if (hit.kind === 'req-none') return `${location}  req-none — ${hit.note}`;
  return `${location}  ${hit.name}${hit.kind === 'test' ? '' : `  (${hit.kind})`}`;
}

function formatImpact(root: string, impact: ImpactReport): string {
  const out = impact.inputs.map(input =>
    `${input.arg} (${input.kind}): ${input.requirements.length} requirement(s)`);
  const constraints = impact.units.some(group => group.kind === 'constraint')
    ? loadSpec(root).constraints
    : undefined;
  for (const group of impact.units) {
    const fraction = `${group.requirements.length} of ${group.total} requirements (${Math.round(group.fraction * 100)}%)`;
    const scope = constraints?.get(group.id)?.scope;
    out.push('', group.kind === 'constraint'
      ? `constraint ${group.id} — ${fraction}; in scope: ${scope === 'all' ? 'all units' : scope?.join(', ') ?? ''}`
      : `unit ${group.id} — ${fraction}`);
    out.push('  requirements:', ...group.requirements.map(req => `    ${req.id}  ${firstLine(req.text)}`));
    const mapped = [...group.code, ...group.tests].some(hit => 'origin' in hit);
    out.push(
      `  ${mapped ? 'checks' : 'checks to regenerate'} (${group.tests.length}):`,
      ...group.tests.map(hit => `    ${formatHit(hit)}`),
      `  ${mapped ? 'implementation' : 'code that would be re-checked, regenerated if a check fails'} (${group.code.length}):`,
      ...group.code.map(hit => `    ${formatHit(hit)}`),
    );
  }
  if (impact.dependents.length) {
    out.push('', 'dependents — only affected if the Contract section changes:');
    for (const dependent of impact.dependents) {
      out.push(`  ${dependent.id}  (depends on ${dependent.via.join(', ')})`);
    }
  }
  const { units, requirements, tests, code, dependents } = impact.totals;
  out.push('', `totals: ${units} unit(s), ${requirements} requirement(s), ${tests} test(s), ${code} code location(s); ${dependents} dependent unit(s)`);
  const touched = impact.units.map(group =>
    `${group.id} ${group.requirements.length}/${group.total} (${Math.round(group.fraction * 100)}%)`);
  if (touched.length) out.push(`touched: ${touched.join(', ')}`);
  return out.join('\n') + '\n';
}

const flushEvidenceCommand =
  "python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_flush_witness.py'";

type TraceReport = {
  requirement?: Requirement | null;
  impl: Hit[];
  tests: Hit[];
};

function formatTrace(root: string, trace: TraceReport, req: Requirement): string {
  const out = [
    `${req.id}  (${req.ownerKind} ${req.owner}, ${req.file}:${req.line})`,
    `  ${req.text}`,
  ];
  const command = retainedStatus(root, [req.id])?.command;
  if (command) {
    const label = command.endsWith(' worker-check') ? 'integration check' : 'native impact';
    out.push(`  ${label}: ${command}`);
  }
  if (trace.tests.some(hit => hit.file === 'packages/thixotrope/test/ironhorse/virtual-power.mjs')) {
    out.push('  separate VM interruption test: see rust/engine/targets/native/virtual-power.md');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/test_writeback_evidence.py')) {
    out.push('  pre-sync survivors: see rust/engine/targets/native/virtual-power.md#background-writeback');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/power_oracle.py'
      && hit.name === 'def verify_short_appends(')) {
    out.push('  interrupted journal repair: see rust/engine/targets/native/virtual-power.md#short-destination-appends');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/power_oracle.py'
      && hit.name === 'def verify_repair_writeback(')) {
    out.push('  surviving repair rename: see rust/engine/targets/native/virtual-power.md#survival-of-a-repaired-journal');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/power_oracle.py'
      && hit.name === 'def verify_flushes(')) {
    out.push(
      '  pending WAL flush trial: see rust/engine/targets/native/virtual-power.md#pending-wal-flush',
      '  replay the saved WAL flush observations with ' + flushEvidenceCommand,
    );
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/service_window.py')) {
    out.push('  passive service windows: see rust/engine/targets/native/device-writes.md#passive-comparison-on-the-target-service');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/measure_first_publication.py')) {
    out.push('  first publication experiment: see rust/engine/targets/native/device-writes.md#first-publication-with-the-release-worker');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/experiments/publication-power.c')) {
    out.push('  journal transition interruptions: see rust/engine/targets/native/virtual-power.md#private-journal-transitions');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/publication_recovery.py')) {
    out.push('  separate publication fault test: python3 -B rust/engine/targets/native/publication_recovery.py');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/status_writes.py')) {
    out.push('  control socket writes: see rust/engine/targets/native/device-writes.md#control-socket-writes');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/service_sizes.py')) {
    out.push('  heap size and elapsed time: see rust/engine/targets/native/device-writes.md#heap-size-and-elapsed-time');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/service_files.py')) {
    out.push('  file activity during first sleep: see rust/engine/targets/native/device-writes.md#file-activity-during-first-sleep');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/test_service_files.py'
      && hit.name === 'def test_workspace_inventory_savings(')) {
    out.push('  workspace inventory comparison: see rust/engine/targets/native/device-writes.md#workspace-inventory');
  }
  if (trace.tests.some(hit => hit.name === 'def test_recorded_startup_sections_are_below_the_array_reserve_band(')) {
    out.push('  first sleep array sizes: see rust/engine/targets/native/device-writes.md#array-sizes-at-first-sleep');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/workspace_arrays.py')) {
    out.push('  workspace array movement: see rust/engine/targets/native/device-writes.md#array-rows-across-a-workspace-edit');
  }
  if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/array_writes.py')) {
    out.push('  paired VM write measurement: see rust/engine/targets/native/device-writes.md#array-writes-on-the-guest-disk');
  } else if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/device_writes.py'
      && hit.name === 'def verify_heap_copies(')) {
    out.push('  separate VM write measurement: see rust/engine/targets/native/device-writes.md#logical-heap-copy-bytes');
  } else if (trace.tests.some(hit => hit.file === 'rust/engine/targets/native/device_writes.py')) {
    const section = trace.tests.some(hit => hit.file.endsWith('/measure-ironhorse-daemon.mjs'))
      ? '#daemon-and-hub' : '';
    out.push(`  separate VM write measurement: see rust/engine/targets/native/device-writes.md${section}`);
  }
  out.push(
    `implementation (${trace.impl.length}):`,
    ...trace.impl.map(hit => `  ${formatHit(hit)}${hit.inCheck ? '  (in check/)' : ''}`),
    `tests (${trace.tests.length}):`,
    ...trace.tests.map(hit => `  ${formatHit(hit)}`),
  );
  return out.join('\n') + '\n';
}

function existingSourceCommand(command: string): string {
  const label = command.endsWith(' worker-check')
    ? 'Run the integration check with'
    : 'Find mapped code and checks with';
  return `${label} ${command}`;
}

function formatStatus(stdout: string): string {
  const mapped = stdout.replace(
    /^( +note: retained code: \d+ paths, \d+ check files)\. (.+)$/gm,
    (_line, note: string, command: string) => `${note}. ${existingSourceCommand(command)}`,
  );
  return mapped === stdout ? stdout : mapped.replace(
    /^to \(re\)generate, in order: /m,
    'Generation order if building new units: ',
  );
}

function formatMissingChecks(root: string, stdout: string): string {
  const missing = new Set(Array.from(
    stdout.matchAll(/^error: gen\/([a-z][a-z0-9-]*)\/ does not exist$/gm),
    match => match[1]!,
  ));
  if (!missing.size) return stdout;

  const spec = loadSpec(root);
  const guidance: string[] = [];
  for (const id of missing) {
    const node = spec.nodes.get(id);
    if (!node) continue;
    const command = retainedStatus(root, node.requirements.map(req => req.id))?.command;
    if (!command) continue;
    guidance.push(`${id} — ${existingSourceCommand(command)}`);
    if (id === 'worker-checkpoint-recovery') {
      guidance.push(
        "  Replay the saved journal observations with python3 -B -m unittest discover -s rust/engine/targets/native -p 'test_writeback_evidence.py'",
        '  Replay the saved WAL flush observations with ' + flushEvidenceCommand,
        '  For a fresh VM run see rust/engine/targets/native/virtual-power.md',
      );
    }
  }
  return guidance.length ? `${stdout}\n${guidance.join('\n')}\n` : stdout;
}

// The pinned CLI owns argument validation, spec expansion and generated hits.
async function run(argv: string[], cwd: string): Promise<RunResult> {
  const options = { progress: (line: string) => process.stderr.write(line + '\n') };
  let root = cwd;
  let json = false;
  let command;
  const args: string[] = [];
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i] ?? '';
    if (arg === '--root') root = resolve(cwd, argv[++i] ?? '');
    else if (arg.startsWith('--root=')) root = resolve(cwd, arg.slice(7));
    else if (arg === '--json') json = true;
    else if (!arg.startsWith('--')) {
      if (command === undefined) command = arg;
      else args.push(arg);
    }
  }
  const textQuery = !json && (command === 'impact' || command === 'trace');
  const result = await runAsync(textQuery ? ['--json', ...argv] : argv, cwd, options);
  if (command === 'doctor' && result.code !== 2 && result.stdout.startsWith(json ? '{' : 'doctor:')) {
    return registryDoctor(loadSpec(root), result, json);
  }
  if (!json && command === 'status' && result.code === 0) {
    return { ...result, stdout: formatStatus(result.stdout) };
  }
  if (!json && command === 'check' && result.code === 1) {
    return { ...result, stdout: formatMissingChecks(root, result.stdout) };
  }
  if (!result.stdout.startsWith('{')) return result;
  if (command === 'impact') {
    const original = JSON.parse(result.stdout) as Impact;
    const documents = impactDocuments(root, cwd, args, original);
    if (documents) {
      const report = withRetainedImpact(root, documents) ?? documents;
      const errors = documents.unknown.map(arg =>
        `impact: '${arg}' is not a decision, upstream record, hole, requirement ID or node id, or a graph document path`);
      return {
        code: errors.length ? 1 : 0,
        stdout: json ? JSON.stringify(report, null, 2) + '\n' : formatImpact(root, report),
        stderr: !json && errors.length ? errors.join('\n') + '\n' : '',
      };
    }
    const impact = withRetainedImpact(root, original);
    if (json) return impact ? { ...result, stdout: JSON.stringify(impact, null, 2) + '\n' } : result;
    if (impact && result.code === 0) return { ...result, stdout: formatImpact(root, impact) };
    const native = await runAsync(argv, cwd, options);
    return impact ? { ...native, stdout: formatImpact(root, impact) } : native;
  }
  if (command === 'trace' && result.code === 0) {
    const trace = JSON.parse(result.stdout) as TraceReport & { file?: string; line: number | null };
    if (trace.file && /^spec\/registries\/[^/]+\.md$/.test(trace.file)) {
      return registryTrace(loadSpec(root), trace.file, trace.line, json);
    }
    const req = trace.requirement;
    if (req) {
      const hits = retainedTraceHits(root, [req.id]);
      if (hits.length) {
        trace.impl.push(...hits.filter(hit => hit.kind === 'req'));
        trace.tests.push(...hits.filter(hit => hit.kind === 'test'));
        return {
          ...result,
          stdout: json ? JSON.stringify(trace, null, 2) + '\n' : formatTrace(root, trace, req),
        };
      }
    }
  }
  return textQuery ? runAsync(argv, cwd, options) : result;
}

const result = await run(process.argv.slice(2), process.cwd());
process.stdout.write(result.stdout);
process.stderr.write(result.stderr);
process.exitCode = result.code;
