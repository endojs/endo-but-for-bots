// @ts-check
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import {
  mkdirSync,
  mkdtempSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import test from 'node:test';

import observe from '../test/ironhorse/workspace-arrays.mjs';

/** @import { TestContext } from 'node:test' */

const workerId = 'ab'.repeat(16);
const ref = 'cd'.repeat(32);
const token = '12'.repeat(16);
const cut = 42;
const metadata = {
  debugLabel: 'workspace:default',
  snapshot: { ref, token, cut },
};

/** @param {string | Uint8Array} bytes */
const digest = bytes => createHash('sha256').update(bytes).digest('hex');

/** @param {Uint8Array} bytes */
const storedDigest = bytes =>
  createHash('sha256').update('T\0\0\0\x06').update(bytes).digest();

// A sparse row with one populated item at index 9 and a second, empty row.
const payload = new Uint8Array(52);
const words = new DataView(payload.buffer);
words.setUint32(0, 2);
words.setUint32(4, 7);
words.setUint32(8, 10);
words.setUint32(12, 1);
words.setUint32(16, 9);
payload[20] = 2;
words.setUint32(40, 21);

/**
 * @param {TestContext} t
 * @param {{ reserve?: boolean, bytes?: Uint8Array }} [options]
 */
const fixture = (t, { reserve = true, bytes = payload } = {}) => {
  const state = mkdtempSync(join(tmpdir(), 'ih arrays #'));
  t.after(() => rmSync(state, { recursive: true, force: true }));
  const events = join(state, 'frozen');
  const heap = join(state, 'heaps', 'snapshots', `${ref}.sqlite`);
  const meta = join(state, 'workers', workerId, 'meta.json');
  const journal = join(dirname(meta), 'journal.jsonl');
  const other = join(state, 'workers', 'ef'.repeat(16), 'meta.json');
  mkdirSync(join(state, 'workers', 'e'.repeat(32)), { recursive: true });
  for (const file of [heap, meta, other]) {
    mkdirSync(dirname(file), { recursive: true });
  }
  writeFileSync(events, 'populated 1\nfrozen 1\n');
  writeFileSync(meta, JSON.stringify(metadata));
  writeFileSync(journal, `{"base":${cut}}\n`);
  // The reader must never try to open another worker's heap.
  writeFileSync(other, JSON.stringify({ debugLabel: 'registry' }));
  const db = new DatabaseSync(heap);
  try {
    db.exec(`
      PRAGMA journal_mode = WAL;
      CREATE TABLE meta (key TEXT PRIMARY KEY, value BLOB NOT NULL);
      CREATE TABLE small_sections (id INTEGER PRIMARY KEY, bytes BLOB, hash BLOB);
    `);
    const manifest = new Uint8Array(93);
    const view = new DataView(manifest.buffer);
    view.setUint32(10, 38);
    view.setUint32(14, 3);
    manifest.fill(0x12, 77);
    db.prepare("INSERT INTO meta VALUES ('manifest', ?)").run(manifest);
    db.prepare('INSERT INTO small_sections VALUES (6, ?, ?)').run(
      bytes,
      storedDigest(bytes),
    );
    if (reserve) {
      db.exec(`
        ALTER TABLE small_sections ADD COLUMN reserve BLOB NOT NULL DEFAULT X'';
        UPDATE small_sections SET reserve = zeroblob(32) WHERE id = 6;
      `);
    }
  } finally {
    db.close();
  }
  return { events, heap, meta, journal, read: () => observe(state, events) };
};

test('reads only a closed default workspace and returns complete row digests', t => {
  const { heap, read } = fixture(t);
  assert.deepEqual(read(), {
    workerId,
    refSha256: digest(ref),
    tokenSha256: digest(token),
    cut,
    heapBytes: String(statSync(heap, { bigint: true }).size),
    arrayBytes: payload.length,
    arraySha256: digest(payload),
    reserveBytes: 32,
    rows: [
      [7, 4, 36, digest(payload.subarray(4, 40))],
      [21, 40, 12, digest(payload.subarray(40))],
    ],
  });
  assert.deepEqual(readdirSync(dirname(heap)), [`${ref}.sqlite`]);
});

test('reads a snapshot that has no reserve column', t => {
  assert.equal(fixture(t, { reserve: false }).read().reserveBytes, 0);
});

test('requires a frozen supervisor and a closed checkpoint', t => {
  const { events, heap, meta, journal, read } = fixture(t);
  writeFileSync(events, 'populated 1\nfrozen 0\n');
  assert.throws(read, /not frozen/);
  writeFileSync(events, 'populated 1\nfrozen 1\n');
  writeFileSync(meta, JSON.stringify({ ...metadata, pendingSnapshot: {} }));
  assert.throws(read, /Pending workspace checkpoint/);
  writeFileSync(meta, JSON.stringify(metadata));
  writeFileSync(journal, `{"base":${cut}}\n{}\n`);
  assert.throws(read, /journal does not end/);
  writeFileSync(journal, `{"base":${cut}}\n`);
  for (const suffix of ['wal', 'shm', 'journal']) {
    writeFileSync(`${heap}-${suffix}`, '');
    assert.throws(read, /sidecars/);
    rmSync(`${heap}-${suffix}`);
  }
  assert.equal(read().cut, cut);
});

test('rejects a mismatched token and stale stored digest', t => {
  const { heap, meta, read } = fixture(t);
  writeFileSync(
    meta,
    JSON.stringify({
      ...metadata,
      snapshot: { ref, token: '34'.repeat(16), cut },
    }),
  );
  assert.throws(read, /token differs/);
  writeFileSync(meta, JSON.stringify(metadata));
  const db = new DatabaseSync(heap);
  try {
    db.exec('UPDATE small_sections SET hash = zeroblob(32)');
  } finally {
    db.close();
  }
  assert.throws(read, /digest mismatch/);
});

test('rejects malformed array framing even when the digest is valid', t => {
  const duplicate = payload.slice();
  new DataView(duplicate.buffer).setUint32(40, 7);
  const invalidIndex = payload.slice();
  new DataView(invalidIndex.buffer).setUint32(16, 10);
  const impossibleCount = payload.slice();
  new DataView(impossibleCount.buffer).setUint32(0, 99);
  const trailing = new Uint8Array(payload.length + 1);
  trailing.set(payload);
  for (const [bytes, message] of [
    /** @type {const} */ ([duplicate, /owners/]),
    /** @type {const} */ ([invalidIndex, /item index/]),
    /** @type {const} */ ([impossibleCount, /Truncated array headers/]),
    /** @type {const} */ ([
      payload.subarray(0, 50),
      /Truncated array row header/,
    ]),
    /** @type {const} */ ([trailing, /Trailing array bytes/]),
  ]) {
    assert.throws(fixture(t, { bytes }).read, message);
  }
});
