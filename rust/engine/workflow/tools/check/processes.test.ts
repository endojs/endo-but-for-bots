// Process hygiene of the core's supervisor: a supervised batch hands back every byte of its jobs'
// output. A unit's checks run in a process group under the supervisor.
import assert from 'node:assert/strict';
import test from 'node:test';
import { runSupervisedBatch } from '../specgraph.ts';

test('processes: a supervised batch returns every byte of jobs whose output is larger than a pipe buffer', () => {
  // The batch supervisor hands back all results as one JSON document on a pipe: it must wait for
  // that write to drain before it exits, or the document is cut off at the pipe buffer.
  const size = 6 * 1024 * 1024;
  const job = (ch: string): { cwd: string; command: string; args: string[]; timeoutMs: number } => ({
    cwd: process.cwd(),
    command: process.execPath,
    args: ['-e', `process.stdout.write('${ch}'.repeat(${size}))`],
    timeoutMs: 60 * 1000,
  });
  const rs = runSupervisedBatch([job('a'), job('b'), job('c')], 2);
  assert.deepEqual(rs.map((r) => [r.status, r.error, r.output.length]), [[0, '', size], [0, '', size], [0, '', size]]);
  assert.ok(rs.every((r, k) => r.output === 'abc'.charAt(k).repeat(size)));
});
