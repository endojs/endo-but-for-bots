// @ts-check
// Guest-only observation of the regular worker. Keep file contents and paths
// out of the serial report. The private and published names differ at close.
import { deepStrictEqual, ok, strictEqual } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import process from 'node:process';
import { DatabaseSync } from 'node:sqlite';

const root = '/state/daemon/heaps';
const tracing = '/sys/kernel/tracing';
const initial = '/tmp/heap-files.json';
const disk = statSync('/dev/vda', { bigint: true }).rdev;
const device = readFileSync('/sys/block/vda/dev', 'utf8').trim();
const events = Object.freeze([
  'ext4_allocate_inode',
  'ext4_free_inode',
  'ext4_unlink_enter',
  'ext4_unlink_exit',
  'ext4_writepages_result',
]);

/** @param {string} path */
const describe = path => {
  const row = statSync(path, { bigint: true });
  ok(row.isFile() && row.dev === disk && row.nlink === 1n);
  return { inode: String(row.ino), bytes: String(row.size) };
};

const inventory = () => {
  const work = join(root, 'incarnations');
  const snapshots = join(root, 'snapshots');
  const privateHeaps = readdirSync(work)
    .sort()
    .map(directory => {
      const heap = join(work, directory, 'heap.sqlite');
      return { main: describe(heap), wal: describe(`${heap}-wal`) };
    });
  const published = readdirSync(snapshots)
    .sort()
    .map(name => {
      ok(/^[0-9a-f]{64}\.sqlite$/.test(name));
      return describe(join(snapshots, name));
    });
  return { privateHeaps, published };
};

/**
 * @param {string} path
 * @param {string} value
 */
const set = (path, value) => writeFileSync(join(tracing, path), value);

const start = () => {
  set('tracing_on', '0');
  set('events/enable', '0');
  set('current_tracer', 'nop');
  set('trace_clock', 'mono');
  set('buffer_size_kb', '8192');
  for (const event of events) set(`events/ext4/${event}/enable`, '1');
  set('trace', '');
  set('tracing_on', '1');
  set('trace_marker', 'inventory-start');
  writeFileSync(initial, JSON.stringify(inventory()));
  set('trace_marker', 'sample-start');
};

const finish = () => {
  set('trace_marker', 'sample-end');
  const after = inventory();
  set('trace_marker', 'inventory-end');
  set('tracing_on', '0');
  const text = readFileSync(join(tracing, 'trace'), 'utf8');
  const counts = /entries-in-buffer\/entries-written:\s*(\d+)\/(\d+)/.exec(
    text,
  );
  ok(counts && counts[1] === counts[2], 'Lost filesystem events');
  const rows = text.split('\n').filter(line => line && !line.startsWith('#'));
  strictEqual(rows.length, Number(counts[1]));
  // Drop the task name, CPU and flags. Keep the kernel time, event name and
  // complete fields for independent parsing on the controller.
  const trace = rows.map(line => {
    const match = /\s(\d+\.\d+: (?:ext4_|tracing_mark_write:).*)$/.exec(line);
    ok(match, `Unexpected kernel trace row: ${line}`);
    return match[1].trim();
  });
  const files = {
    device,
    pageSize: Number(
      execFileSync('getconf', ['PAGESIZE'], { encoding: 'utf8' }),
    ),
    before: JSON.parse(readFileSync(initial, 'utf8')),
    after,
    clock: readFileSync(join(tracing, 'trace_clock'), 'utf8').trim(),
    entries: Number(counts[1]),
    written: Number(counts[2]),
    trace,
  };
  writeFileSync('/tmp/ext4.json', JSON.stringify(files));
};

// Follow ChunkArena's little-endian block headers with one extent of scratch.
// A header can straddle extents. Skip payload bytes even for very large spans.
/** @param {DatabaseSync} db */
const chunkSpace = db => {
  const extent = 65_536;
  const read = db.prepare('SELECT bytes FROM chunk_exts WHERE ext = ?');
  const sizes = db
    .prepare('SELECT ext, length(bytes) AS size FROM chunk_exts ORDER BY ext')
    .all();
  let totalBytes = 0;
  for (const [index, row] of sizes.entries()) {
    strictEqual(row.ext, index);
    ok(typeof row.size === 'number' && row.size > 0 && row.size <= extent);
    if (index + 1 < sizes.length) strictEqual(row.size, extent);
    totalBytes += row.size;
  }
  let cached = -1;
  /** @type {Uint8Array} */
  let bytes;
  /** @param {number} pos */
  const word = pos => {
    ok(pos + 4 <= totalBytes);
    let n = 0;
    for (let i = 0; i < 4; i += 1) {
      const index = Math.floor((pos + i) / extent);
      if (cached !== index) {
        const data = read.get(index)?.bytes;
        ok(data instanceof Uint8Array);
        bytes = data;
        cached = index;
      }
      n += bytes[(pos + i) % extent] * 2 ** (8 * i);
    }
    return n;
  };
  let reusableBytes = 0;
  let reusableSpans = 0;
  let ordinaryBytes = 0;
  let ordinarySpans = 0;
  let offset = 0;
  while (offset < totalBytes) {
    const length = word(offset);
    if (length === 0xffff_ffff) {
      const span = word(offset + 4);
      ok(span >= 8);
      reusableBytes += span;
      reusableSpans += 1;
      offset += span;
    } else {
      ordinaryBytes += 4 + length;
      ordinarySpans += 1;
      offset += 4 + length;
    }
  }
  strictEqual(offset, totalBytes);
  return {
    totalBytes,
    reusableBytes,
    reusableSpans,
    ordinaryBytes,
    ordinarySpans,
  };
};

// The service cgroup is frozen. Read only the five closed guest fixture heaps.
// Open immutable so SQLite cannot create a WAL index in the state directory.
const report = () => {
  const files = JSON.parse(readFileSync('/tmp/ext4.json', 'utf8'));
  const frozen = () =>
    /^frozen 1$/m.test(
      readFileSync('/sys/fs/cgroup/thixotrope/cgroup.events', 'utf8'),
    );
  ok(frozen());
  const workers = '/state/daemon/workers';
  const roles = [
    'registry',
    'workspace:default',
    'native:clock',
    'native:control',
    'app:mailbox',
  ];
  const databases = readdirSync(workers)
    .sort()
    // The reserved endpoint has a journal but no VM or snapshot.
    .filter(workerId => workerId !== 'e'.repeat(32))
    .map(workerId => {
      const meta = JSON.parse(
        readFileSync(join(workers, workerId, 'meta.json'), 'utf8'),
      );
      const ref = meta.snapshot?.ref;
      ok(typeof ref === 'string' && /^[0-9a-f]{64}$/.test(ref));
      const path = join(root, 'snapshots', `${ref}.sqlite`);
      const file = describe(path);
      const role = meta.debugLabel;
      ok(roles.includes(role));
      const db = new DatabaseSync(`file:${path}?immutable=1`, {
        readOnly: true,
      });
      try {
        const objects = db
          .prepare(
            'SELECT name, sum(pgsize) AS bytes FROM dbstat GROUP BY name ORDER BY name',
          )
          .all();
        const free = db
          .prepare(
            'SELECT page_size AS pageSize, freelist_count AS freePages FROM pragma_page_size, pragma_freelist_count',
          )
          .get();
        const sections = db
          .prepare(
            'SELECT id, length(bytes) AS bytes FROM small_sections ORDER BY id',
          )
          .all();
        return {
          workerId,
          role,
          ...file,
          ...free,
          objects,
          sections,
          chunks: chunkSpace(db),
        };
      } finally {
        db.close();
      }
    });
  deepStrictEqual(inventory(), files.after);
  ok(frozen());
  process.stdout.write(
    `IH-FILES ${JSON.stringify({ ...files, frozen: true, databases })}\n`,
  );
};

if (process.argv[2] === 'start') start();
else if (process.argv[2] === 'finish') finish();
else if (process.argv[2] === 'report') report();
else throw Error('Expected start, finish or report');
