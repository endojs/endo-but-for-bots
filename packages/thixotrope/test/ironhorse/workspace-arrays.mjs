// @ts-check
// Guest-only reader for the closed default workspace in the frozen supervisor.
import { ok } from 'node:assert';
import { createHash, timingSafeEqual } from 'node:crypto';
import { lstatSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import process from 'node:process';
import { DatabaseSync } from 'node:sqlite';
import { pathToFileURL } from 'node:url';

const state = '/state/daemon';
const freezeEvents = '/sys/fs/cgroup/thixotrope/cgroup.events';
const arraySection = 6;
const endpointId = 'e'.repeat(32);
const rowHeaderBytes = 12;
// A big-endian u32 index followed by SLOT_RECORD_BYTES (20).
const itemBytes = 24;

/** @param {string | Uint8Array} value */
const sha256 = value => createHash('sha256').update(value).digest('hex');

/** @param {Uint8Array} bytes */
const arrayRows = bytes => {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  ok(bytes.length >= 4, 'Missing array row count');
  const count = view.getUint32(0);
  ok(count * rowHeaderBytes <= bytes.length - 4, 'Truncated array headers');
  /** @type {Array<[number, number, number, string]>} */
  const rows = [];
  let offset = 4;
  let previousOwner = -1;
  for (let row = 0; row < count; row += 1) {
    ok(offset + rowHeaderBytes <= bytes.length, 'Truncated array row header');
    const owner = view.getUint32(offset);
    const length = view.getUint32(offset + 4);
    const items = view.getUint32(offset + 8);
    ok(owner > previousOwner, 'Array owners must be strictly ascending');
    ok(items <= length, 'Array item count exceeds its length');
    const byteLength = rowHeaderBytes + items * itemBytes;
    const end = offset + byteLength;
    ok(end <= bytes.length, 'Truncated array items');
    let previousIndex = -1;
    for (let item = offset + rowHeaderBytes; item < end; item += itemBytes) {
      const index = view.getUint32(item);
      ok(index > previousIndex && index < length, 'Invalid array item index');
      previousIndex = index;
    }
    rows.push([owner, offset, byteLength, sha256(bytes.subarray(offset, end))]);
    previousOwner = owner;
    offset = end;
  }
  ok(offset === bytes.length, 'Trailing array bytes');
  return rows;
};

/**
 * @param {DatabaseSync} db
 * @param {string} token
 */
const readArrays = (db, token) => {
  const manifest = db
    .prepare("SELECT value FROM meta WHERE key = 'manifest'")
    .get()?.value;
  // StoreManifest::encode puts the 16-byte token at the end of a
  // 90-byte frame with a variable-length signature.
  ok(
    manifest instanceof Uint8Array && manifest.length >= 90,
    'Truncated manifest',
  );
  const view = new DataView(
    manifest.buffer,
    manifest.byteOffset,
    manifest.byteLength,
  );
  const schema = view.getUint32(10);
  ok(schema >= 36 && schema <= 38, 'Unsupported manifest schema');
  ok(manifest.length === 90 + view.getUint32(14), 'Invalid manifest length');
  const storedToken = [...manifest.subarray(-16)]
    .map(byte => byte.toString(16).padStart(2, '0'))
    .join('');
  ok(storedToken === token, 'Snapshot token differs from stored token');

  const hasReserve = db
    .prepare(
      "SELECT name FROM pragma_table_info('small_sections') WHERE name = 'reserve'",
    )
    .get();
  const reserveExpression = hasReserve ? 'length(reserve)' : '0';
  const section = db
    .prepare(
      `SELECT bytes, hash, ${reserveExpression} AS reserveBytes FROM small_sections WHERE id = ?`,
    )
    .get(arraySection);
  ok(section, 'Missing array section');
  const { bytes, hash, reserveBytes } = section;
  ok(bytes instanceof Uint8Array, 'Invalid array section');
  ok(hash instanceof Uint8Array && hash.length === 32, 'Invalid array digest');
  ok(
    typeof reserveBytes === 'number' &&
      Number.isInteger(reserveBytes) &&
      reserveBytes >= 0,
    'Invalid array reserve size',
  );

  // The stored digest covers b'T', the big-endian u32 section ID, and bytes.
  const digest = createHash('sha256')
    .update(Uint8Array.of(0x54, 0, 0, 0, arraySection))
    .update(bytes)
    .digest();
  ok(timingSafeEqual(hash, digest), 'Array section digest mismatch');
  return {
    arrayBytes: bytes.length,
    arraySha256: sha256(bytes),
    reserveBytes,
    rows: arrayRows(bytes),
  };
};

/**
 * @param {string} statePath
 * @param {string} eventsPath
 */
const observe = (statePath, eventsPath) => {
  const assertFrozen = () =>
    ok(
      /^frozen 1$/m.test(readFileSync(eventsPath, 'utf8')),
      'Supervisor not frozen',
    );
  assertFrozen();
  const workers = join(statePath, 'workers');
  const matches = readdirSync(workers)
    // The reserved transport endpoint has no VM or snapshot.
    .filter(
      workerId => workerId !== endpointId && /^[0-9a-f]{32}$/.test(workerId),
    )
    .map(workerId => {
      const path = join(workers, workerId, 'meta.json');
      const text = readFileSync(path, 'utf8');
      return { workerId, path, text, meta: JSON.parse(text) };
    })
    .filter(({ meta }) => meta?.debugLabel === 'workspace:default');
  ok(matches.length === 1, 'Expected one default workspace');
  const [{ workerId, path: metaPath, text: metadata, meta }] = matches;
  ok(!Object.hasOwn(meta, 'pendingSnapshot'), 'Pending workspace checkpoint');
  const { ref, token, cut } = meta.snapshot ?? {};
  ok(
    typeof ref === 'string' && /^[0-9a-f]{64}$/.test(ref),
    'Missing published workspace snapshot',
  );
  ok(
    typeof token === 'string' &&
      /^[0-9a-f]{32}$/.test(token) &&
      !/^0+$/.test(token),
    'Invalid workspace snapshot token',
  );
  ok(
    typeof cut === 'number' && Number.isSafeInteger(cut) && cut >= 0,
    'Invalid workspace snapshot cut',
  );

  const journal = join(workers, workerId, 'journal.jsonl');
  const assertClosedJournal = () =>
    ok(
      readFileSync(journal, 'utf8') === `${JSON.stringify({ base: cut })}\n`,
      'Workspace journal does not end at the snapshot cut',
    );
  const snapshots = join(statePath, 'heaps', 'snapshots');
  const heapName = `${ref}.sqlite`;
  const heap = join(snapshots, heapName);
  const describeHeap = () => {
    const names = readdirSync(snapshots);
    ok(
      !names.some(name => name.startsWith(`${heapName}-`)),
      'Workspace heap has sidecars',
    );
    const file = lstatSync(heap, { bigint: true });
    ok(
      file.isFile() && file.nlink === 1n && file.size > 0n,
      'Invalid published workspace heap',
    );
    const { dev, ino, size, mtimeNs, ctimeNs } = file;
    return {
      identity: `${dev}:${ino}:${size}:${mtimeNs}:${ctimeNs}`,
      heapBytes: String(size),
    };
  };

  assertClosedJournal();
  const { identity, heapBytes } = describeHeap();
  const db = new DatabaseSync(`${pathToFileURL(heap).href}?immutable=1`, {
    readOnly: true,
  });
  let arrays;
  try {
    arrays = readArrays(db, token);
  } finally {
    db.close();
  }
  ok(
    describeHeap().identity === identity,
    'Workspace heap changed during observation',
  );
  assertClosedJournal();
  ok(
    readFileSync(metaPath, 'utf8') === metadata,
    'Workspace metadata changed during observation',
  );
  assertFrozen();

  return {
    workerId,
    refSha256: sha256(ref),
    tokenSha256: sha256(token),
    cut,
    heapBytes,
    ...arrays,
  };
};

export default observe;

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  try {
    process.stdout.write(`${JSON.stringify(observe(state, freezeEvents))}\n`);
  } catch {
    // OS and SQLite errors may contain guest paths, refs, or file contents.
    process.stderr.write('Frozen workspace array observation failed\n');
    process.exitCode = 1;
  }
}
