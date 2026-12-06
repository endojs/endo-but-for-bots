import assert from 'node:assert/strict';
import {callbacks, e2, equality, i2, rollback} from './fixtures.mjs';

function sparse() {
  const m = new Map([[2, 2], [9, 9], [50, 50], [70, 70], [99, 99]]);
  // Keys stand for immutable ordinals in this seam-only fixture.
  const seek = (rows, q) => [...rows].sort(([a], [b]) => a - b).find(([o]) => o >= q) ?? null;
  const qs = [0, 2, 3, 8, 9, 10, 49, 50, 51, 69, 70, 71, 98, 99, 100, 119, 120, 121];
  const probes = (rows = m) => qs.map(q => seek(rows, q));
  const rows = [];
  rows.push(probes());
  m.set(50, 500);
  rows.push(probes());
  m.delete(9);
  m.delete(50);
  rows.push(probes());
  const reverse = new Map([[2, 2], [9, 9], [50, 50], [70, 70], [99, 99]]);
  reverse.delete(50);
  reverse.delete(9);
  assert.deepEqual(probes(reverse), probes());
  m.delete(70);
  rows.push(probes());
  m.delete(99);
  rows.push(probes());
  m.set(120, 120);
  rows.push(probes());
  m.delete(120);
  m.set(121, 121);
  rows.push(probes());
  m.delete(2);
  rows.push(probes());
  m.clear();
  rows.push(probes());
  const join = new Map([[2, 2], [9, 9], [50, 50], [70, 70], [99, 99]]);
  const joinRows = [];
  for (const key of [2, 9, 70, 50, 99]) {
    join.delete(key);
    joinRows.push(probes(join));
  }
  return {queries: qs, phases: ['base', 'replace 50', 'delete 9 and 50', 'delete 70',
    'delete 99', 'append 120', 'delete append 120 and append 121', 'delete 2', 'clear'],
    successors: rows, joinDeletions: [2, 9, 70, 50, 99], joinSuccessors: joinRows,
    masks: [[3, 70], [3, 99], [3, 120]], joinedMaskAfter50: [0, 99], fullMask: [0, 120]};
}

function scale(size, stride, retiredGenerations) {
  // Implicit base row i has key i, value 3i+7 and ordinal stride*i.
  const fence = stride * size;
  const selected = size - 2;
  const start = 11;
  const end = start + Math.min(999, size - start - 4);
  const initialRows = size * (retiredGenerations + 1);
  const first = [start - 1, 3 * (start - 1) + 7];
  const q = stride * (start - 1) + 1;
  const logicalSuccessor = [end + 1, 3 * (end + 1) + 7];
  const deleted = end - start + 1;
  return {
    size, stride, retiredGenerations, seedNextOrdinal: fence, initialPhysicalRows: initialRows,
    coldHit: {key: selected, expected: [true, 3 * selected + 7]},
    coldMiss: {key: size + 99, expected: [false, 'undefined']},
    separateHasAndGetMaxTotalKeySeeks: 2,
    lazyMiss: {maxSelectedRows: 0, maxMapWrites: 0, maxOrdinaryValueBodyReads: 0},
    gap: {deletedFirstKey: start, deletedLastKey: end, deleted, first, q,
      logicalSuccessor, successorOrdinal: stride * (end + 1), maxCommittedRangeSeeks: 1},
    replace: {key: selected, newValue: 777, size, ordinal: stride * selected},
    reinsert: {key: selected, newValue: 888, size, ordinal: fence, nextOrdinal: fence + 1},
    clearFromReinsert: {countBefore: size, generationsAdvanced: 1, countAfter: 0,
      nextOrdinal: fence + 1, rowWrites: 0, headerWrites: 1},
    freshAfterClear: {key: selected, newValue: 999, size: 1, ordinal: fence + 1,
      unexhaustedCursorNext: [selected, 999], exhaustedCursorNext: ['done']},
    rawClear: 16384 + 8 * size,
  };
}

const main = {
  e2: e2(), equality: equality(), live: i2(), callbacks: callbacks(),
  rollback: {clear: rollback('clear'), deleteReinsert: rollback('delete/reinsert')},
  sparse: sparse(),
  ordinalBoundary: {
    // SQLite's nonnegative i64 range bounds durable next ordinal.
    initialNext: '9223372036854775806',
    lastInsertedOrdinal: '9223372036854775806',
    terminalNext: '9223372036854775807',
    nextAtLast: 'last inserted row',
    nextAtTerminal: 'done',
    terminalInsert: 'refused before mutation',
    overflowRequest: 'refused before mutation',
  },
  scale: [1024, 1_000_000].flatMap(size => [[1, 0], [29, 0], [1, 3]].map(
    ([stride, retired]) => scale(size, stride, retired))),
  proposedMapOnlyRaw: {
    size: 16384, get: 16393, has: 16393, deleteMiss: 16393, deleteHit: 32777,
    replacement: 32797, insertion: 49201, emptyClear: 16384, iterator: 16384,
    nextDoneKeyValue: 16440, nextEntries: 16496, threeCallbackForEach: 81920,
    firstCallbackAbruptForEach: 32768,
  },
};
process.stdout.write(`${JSON.stringify(main, null, 2)}\n`);
