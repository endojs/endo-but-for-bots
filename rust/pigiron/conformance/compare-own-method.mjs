// @ts-check

// Compare the selected cases from two completed runs. A diagnostic can expose
// guest behavior but cannot replace the original result of any case.
import { deepStrictEqual, equal, ok } from 'node:assert/strict';
import { readFileSync } from 'node:fs';

/** @typedef {{path: string, variant: string, outcome: string}} Entry */
/**
 * @typedef {object} Execution
 * @property {{sha256: string, args: string[]}} adapter
 * @property {Entry[]} [cases]
 * @property {Entry[]} [diagnosticCases]
 * @property {string} [diagnosticScope]
 * @property {boolean} targetConformant
 * @property {unknown} [release]
 * @property {{outcomes: Record<string, number>}} executionScope
 */
/** @typedef {Execution & Record<string, unknown>} Report */

/** @param {string} path @returns {Report} */
const read = path => JSON.parse(readFileSync(path, 'utf8'));

/** @param {Map<string, number>} counts @param {string} key */
const count = (counts, key) => counts.set(key, (counts.get(key) || 0) + 1);

/** @param {Entry[]} entries */
const summarize = entries => {
  const counts = new Map();
  for (const entry of entries) count(counts, entry.outcome);
  return Object.fromEntries(counts);
};

const [originalPath, diagnosticPath] = process.argv.slice(2);
if (!originalPath || !diagnosticPath || process.argv.length !== 4) {
  throw Error('Expected original and full-selection diagnostic report paths');
}
const original = read(originalPath);
const diagnostic = read(diagnosticPath);
ok(original.release && Array.isArray(original.cases));
equal(original.shard, null);
equal(diagnostic.shard, null);
equal(diagnostic.diagnosticScope, 'all-selected');
equal(diagnostic.targetConformant, false);
ok(original.adapter.sha256);
equal(diagnostic.adapter.sha256, original.adapter.sha256);
deepStrictEqual(diagnostic.adapter.args, original.adapter.args);
ok(!('release' in diagnostic) && !('cases' in diagnostic));
ok(Array.isArray(diagnostic.diagnosticCases));
for (const field of [
  'corpusRevision',
  'corpusTreeSha256',
  'language',
  'lockdown',
  'target',
  'host',
  'scriptProfile',
  'engineBuild',
  'timeoutMs',
]) {
  ok(field in original);
  deepStrictEqual(diagnostic[field], original[field], field);
}
const selected = original.cases.filter(
  entry => !['excluded', 'unclassified'].includes(entry.outcome),
);
const attempts = diagnostic.diagnosticCases;
ok(selected.length > 0);
equal(attempts.length, selected.length);
deepStrictEqual(summarize(selected), original.executionScope.outcomes);
deepStrictEqual(summarize(attempts), diagnostic.executionScope.outcomes);

const ids = new Set();
const outcomes = new Set([
  'passed',
  'failed',
  'unimplemented',
  'harness-error',
  'timed-out',
]);
/** @type {Map<string, Map<string, number>>} */
const areas = new Map();
for (const [index, entry] of selected.entries()) {
  const attempt = attempts[index];
  const id = `${entry.path}#${entry.variant}`;
  ok(!ids.has(id), `Duplicate original ID ${id}`);
  ids.add(id);
  equal(attempt.path, entry.path, id);
  equal(attempt.variant, entry.variant, id);
  ok(outcomes.has(entry.outcome) && outcomes.has(attempt.outcome), id);
  const area = entry.path.split('/')[1];
  const counts = areas.get(area) || new Map();
  count(counts, attempt.outcome);
  areas.set(area, counts);
}
const summary = Object.fromEntries(
  [...areas].map(([area, counts]) => [area, Object.fromEntries(counts)]),
);
process.stdout.write(
  `${JSON.stringify({ matched: ids.size, diagnosticByDirectory: summary }, null, 2)}\n`,
);
