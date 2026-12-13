"""Measure independent native heaps. Run from the repository root with Python 3."""

from collections import Counter
from contextlib import closing, contextmanager
from hashlib import sha256
import json
from pathlib import Path
import platform
import select
import shutil
import sqlite3
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path.cwd()
WORKER = ROOT / "target/release/thixotrope-ironhorse-worker"
BOOT_DIR = ROOT / "packages/thixotrope/dist-ironhorse"
LIMITS = dict(crankBudget="10000000", bootstrapBudget="1000000000",
              slotCeiling=1000000, chunkCeiling=268435456)
# Fixed research profile input, with the same length as a sha256 hex digest.
PROFILE = sha256(b"empty-worker-research-v1").hexdigest()
IDS = ["0123456789abcdef0123456789abcdef", "fedcba9876543210fedcba9876543210"]
IDS.extend(sha256(f"empty-heap-fixture-{i}".encode()).hexdigest()[:32] for i in range(3))
PRIMARY_IDS = len(IDS)
# Independent, daemon-generated fixture IDs identified after the five-ID comparison.
IDS += ["3f47e69df59b266e34cbcf1c11505e39", "7846156c4a56fb07f36cc56a453e667e"]
CASES = ("bare", "intrinsics", "ses", "bundled", *(f"init{i}" for i in range(len(IDS))))


def check(value, wanted):
    if value != wanted:
        raise ValueError(f"expected {wanted!r}, got {value!r}")


def digest(data):
    return sha256(data).hexdigest()


@contextmanager
def worker(heap, mode, boots):
    command = [WORKER, heap, PROFILE, heap.with_suffix(".lock"),
               json.dumps({**LIMITS, "heapMode": mode}), *boots]
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True) as proc:
        try:
            ready = receive(proc, "ready")
            check(ready["features"], ["deliver-v1"])
            yield proc, ready
            proc.stdin.close()
            check(proc.wait(timeout=60), 0)
            check(proc.stdout.read(), "")
        finally:
            if proc.poll() is None:
                proc.kill()


def receive(proc, op):
    if not select.select([proc.stdout], [], [], 60)[0]:
        raise TimeoutError(f"worker did not send {op}")
    line = proc.stdout.readline()
    if not line:
        raise RuntimeError(f"worker exited before {op}")
    reply = json.loads(line)
    check(reply["op"], op)
    return reply


def request(proc, **message):
    proc.stdin.write(json.dumps(message) + "\n")
    proc.stdin.flush()
    return receive(proc, "result")


def dispatch(worker_id):
    message = json.dumps({"t": "init", "workerId": worker_id}, separators=(",", ":"))
    return f"thixotropeDispatch({json.dumps(message)});"


def no_sidecars(heap):
    check(list(heap.parent.glob(heap.name + "-*")), [])


def initialize(proc, worker_id):
    answer = request(proc, op="deliver", source=dispatch(worker_id),
                     budget=LIMITS["bootstrapBudget"], drainBudget=LIMITS["crankBudget"])
    check(json.loads(answer["result"]), [])


def checkpoint(proc, ready):
    token = ready["nextToken"]
    check(request(proc, op="checkpoint", token=token, close=True)["token"], token)
    return token


def prove_resume(heap, case, token):
    no_sidecars(heap)
    original = digest(heap.read_bytes())
    # Omit all source bundles on resume. Probes are speculative and discarded.
    with worker(heap, "resume", []) as (proc, ready):
        check(ready["token"], token)
        source = "Object.keys({x:42}).join()"
        expected = "x"
        if case in ("ses", "bundled"):
            source = ("JSON.stringify([Object.isFrozen(Array.prototype), "
                      "new Compartment().evaluate('6*7'), typeof thixotropeDispatch])")
            expected = '[true,42,"' + ("function" if case == "bundled" else "undefined") + '"]'
        if case.startswith("init"):
            source = ("(() => {try {" + dispatch(IDS[int(case[4:])]) +
                      " return 'missing';} catch(e) {return e.message;}})()")
            expected = "thixotrope worker peer: duplicate init"
        check(request(proc, op="eval", source=source)["result"], expected)
    no_sidecars(heap)
    check(digest(heap.read_bytes()), original)
    return original


def make_heap(directory, case, trial):
    heap = directory / f"{case}-{trial}.sqlite"
    boots = []
    if case == "intrinsics":
        boots = [directory / "noop.js"]
    elif case != "bare":
        boots = [BOOT_DIR / "boot.js"]
        if case != "ses":
            boots.append(BOOT_DIR / "worker-peer.js")
    with worker(heap, "create", boots) as (proc, ready):
        if case.startswith("init"):
            initialize(proc, IDS[int(case[4:])])
        token = checkpoint(proc, ready)
    prove_resume(heap, case, token)
    print(f"{heap.name}: {heap.stat().st_size} bytes, resume passed", file=sys.stderr)


def capture(directory):
    (directory / "noop.js").write_text("void 0;\n")
    for case in CASES:
        for trial in (1, 2):
            make_heap(directory, case, trial)


TABLES = {
    "meta": ("key", "value"), "slot_pages": ("page", "bytes"),
    "chunk_exts": ("ext", "bytes"), "free_segs": ("seg", "bytes"),
    "page_edges": ("page", "targets"), "small_sections": ("id", "bytes"),
}
SECTIONS = ("Stack RetiredFreeList Keys Names Symbols Meter Arrays Collections Registry Errors "
            "Buffers TypedArrays DataViews Wrappers Regexps ArgumentsBrands Temporal Intl NameFloor "
            "Iterators Dates Functions Proxies Accessors IntlBoundFunctions PrivateElements "
            "DisposableStacks Generators ErrorFrames Promises AsyncInstances IndexProperties "
            "WeakRefs FinalizationRegistries").split()


def chunks(data, size=4096):
    return [data[offset:offset + size] for offset in range(0, len(data), size)]


def arena(values, table):
    return b"".join(blob for (tab, key), blob in sorted(values.items())
                    if tab == table)


def chunk_blocks(data):
    offset = 0
    while offset < len(data):
        length, = struct.unpack_from("<I", data, offset)
        free = length == 0xFFFFFFFF
        span = 4 + length
        if free:
            span, = struct.unpack_from("<I", data, offset + 4)
            if span < 8:
                raise ValueError("short free chunk")
        if span > len(data) - offset:
            raise ValueError("chunk outside arena")
        yield offset, offset + span, free
        offset += span


def allocator(values):
    raw = arena(values, "chunk_exts")
    holes = [(lo, hi) for lo, hi, free in chunk_blocks(raw) if free]
    free = {i for i, in struct.iter_unpack(">I", arena(values, "free_segs"))}
    return holes, free


def compared_outside_joint_holes(left, right):
    # A conservative diagnostic: equalize only offsets known reusable on BOTH sides.
    # Markers, free list order, addresses, trailing length and all other state stay exact.
    (left_holes, left_free), (right_holes, right_free) = [allocator(v) for v in (left, right)]
    normalized = [dict(left), dict(right)]
    left_chunks, right_chunks = [bytearray(arena(v, "chunk_exts")) for v in normalized]
    common_span = 0
    i = j = 0
    while i < len(left_holes) and j < len(right_holes):
        l0, l1 = left_holes[i]
        r0, r1 = right_holes[j]
        lo, hi = max(l0+8, r0+8), min(l1, r1)
        if lo < hi:
            common_span += hi-lo
            left_chunks[lo:hi] = right_chunks[lo:hi] = bytes(hi-lo)
        if l1 <= r1:
            i += 1
        if r1 <= l1:
            j += 1
    free = left_free & right_free
    for values, raw in zip(normalized, (left_chunks, right_chunks)):
        slots = bytearray(arena(values, "slot_pages"))
        for index in free:
            slots[index*20:index*20+20] = bytes(20)
        for table, data, size in (("chunk_exts", raw, 65536), ("slot_pages", slots, 5120)):
            for ident, block in enumerate(chunks(data, size)):
                values[(table, ident)] = block
    result = row_differences(*normalized)
    return {
        "jointFreeChunkInteriors": common_span, "jointFreeSlotBytes": len(free) * 20,
        **{k: result[k] for k in ("differentRows", "differentBytes",
                                  "changedAlignedInnerBytes", "hammingBytes")},
    }


def classify_diffs(left, right):
    holes, free = allocator(right)
    ls, rs = [arena(v, "slot_pages") for v in (left, right)]
    lc, rc = [arena(v, "chunk_exts") for v in (left, right)]
    return {
        "hammingInRightFreeSlotRecords": sum(a != b for i in free
            for a, b in zip(ls[i*20:i*20+20], rs[i*20:i*20+20])),
        "hammingInRightFreeChunkInteriors": sum(a != b for lo, hi in holes
            for a, b in zip(lc[lo+8:hi], rc[lo+8:hi])),
    }


def read_heap(heap):
    with closing(sqlite3.connect(heap.as_uri() + "?immutable=1", uri=True)) as db:
        check(db.execute("pragma integrity_check").fetchall(), [("ok",)])
        page_size = db.execute("pragma page_size").fetchone()[0]
        values = {}
        for table, (key, blob) in TABLES.items():
            for ident, value in db.execute(f"select {key},{blob} from {table}"):
                values[(table, ident)] = value
        edges = set(db.execute("select target,page from edge_pairs"))
        hashes = dict(db.execute("select id,hash from small_sections"))
        shape = dict(db.execute("select name,sum(pgsize) from dbstat group by name"))
        for table in ("small_state", "side_tables"):
            check(db.execute(f"select count(*) from {table}").fetchone(), (0,))
        manifest = values[("meta", "manifest")]
        check(int.from_bytes(manifest[10:14], "big"), 38)
        geom = struct.unpack(">IIQIQQIQ16s", manifest[26+int.from_bytes(manifest[14:18], "big"):])
        counts = dict(zip(("slots", "live", "chunkBytes", "free", "epoch", "cranks",
                           "collectEvery", "collections"), geom[:-1]))
        holes, free = allocator(values)
        check(len(free), counts["free"])
        info = {
            "markedFreeChunks": len(holes),
            "markedFreeChunkSpan": sum(hi-lo for lo, hi in holes),
            "sha256": digest(heap.read_bytes()),
            "fileBytes": heap.stat().st_size, "allocatedBytes": heap.stat().st_blocks * 512,
            "token": geom[-1].hex(), "geometry": counts, "edgePairs": len(edges),
            "sqlitePageBytes": page_size,
            "sqlitePages": db.execute("pragma page_count").fetchone()[0],
            "freelistPages": db.execute("pragma freelist_count").fetchone()[0],
            "sqliteUsedUnusedPayload": db.execute(
                "select sum(pgsize-unused),sum(unused),sum(payload) from dbstat"
            ).fetchone(), "sqliteBytesByObject": shape,
            "canonical": {}, "sections": {}, "sectionHashBytes": sum(map(len, hashes.values())),
        }
        # Ignore derived SQLite keys/indexes and section hashes in this payload metric.
        for table in TABLES:
            blobs = [val for (tab, key), val in values.items() if tab == table]
            info["canonical"][table] = [len(blobs), sum(map(len, blobs))]
        for i, name in enumerate(SECTIONS):
            info["sections"][name] = len(values[("small_sections", i)])
        return values, edges, hashes, info


def row_differences(left, right):
    """Measure ordered right-hand payloads, pairing by table, key and offset."""
    totals = Counter()
    tables = {name: Counter() for name in TABLES}
    sections = {}
    for table, key in left.keys() | right.keys():
        row = (table, key)
        before, after = left.get(row, b""), right.get(row, b"")
        if row in left and row in right and before == after:
            sizes = dict(equalRows=1, equalBytes=len(after))
        else:
            old_blocks = chunks(before)
            changed_blocks = sum(
                len(block) for i, block in enumerate(chunks(after))
                if i >= len(old_blocks) or block != old_blocks[i]
            )
            changed_bytes = sum(a != b for a, b in zip(before, after)) + abs(len(before) - len(after))
            sizes = dict(differentRows=1, differentBytes=len(after),
                         changedAlignedInnerBytes=changed_blocks, hammingBytes=changed_bytes)
            if table == "small_sections":
                sections[SECTIONS[key]] = [len(after), changed_blocks, changed_bytes]
        totals.update(sizes)
        tables[table].update(sizes)
    return {**totals, "byTable": tables, "sections": sections}


def compare(left, right):
    lv, le, lh, left_info = read_heap(left)
    rv, re, rh, right_info = read_heap(right)
    page_size = left_info["sqlitePageBytes"]
    check(right_info["sqlitePageBytes"], page_size)
    lp, rp = chunks(left.read_bytes(), page_size), chunks(right.read_bytes(), page_size)
    changed_pages = sum(i >= len(lp) or block != lp[i] for i, block in enumerate(rp))
    base_pages = set(lp)
    return {
        "sameOffsetEqualPages": len(rp) - changed_pages,
        "changedPages": changed_pages,
        "pageBytesAbsentAnywhereInBase": sum(len(block) for block in rp if block not in base_pages),
        "edgePairsRemovedAdded": [len(le - re), len(re - le)],
        "derivedSectionHashesChanged": sum(lh[k] != rh[k] for k in rh),
        "rightOnly": len(rv.keys() - lv.keys()), "leftOnly": len(lv.keys() - rv.keys()),
        "manifestMatchesBeforeToken": lv["meta", "manifest"][:-16] == rv["meta", "manifest"][:-16],
        **row_differences(lv, rv), **classify_diffs(lv, rv),
        "outsideJointHoles": compared_outside_joint_holes(lv, rv),
    }


def template_trials(directory):
    """Resume an independent pre-init heap copy and drive only the real init envelope."""
    rows = {}
    for trial in (1, 2):
        base = directory / f"bundled-{trial}.sqlite"
        base_digest = digest(base.read_bytes())
        base_token = read_heap(base)[-1]["token"]
        for i, worker_id in enumerate(IDS[:PRIMARY_IDS]):
            target = directory / f"template-{i}-{trial}.sqlite"
            shutil.copyfile(base, target)
            with worker(target, "resume", []) as (proc, ready):
                check(ready["token"], base_token)
                initialize(proc, worker_id)
                token = checkpoint(proc, ready)
            raw_digest = prove_resume(target, f"init{i}", token)
            check(digest(base.read_bytes()), base_digest)
            lv, le, lh, l = read_heap(directory / f"init{i}-{trial}.sqlite")
            rv, re, rh, r = read_heap(target)
            check(lv.keys(), rv.keys())
            changed = sorted(key for key in rv if rv[key] != lv[key])
            check(changed, [("meta", "edge_pairs_epoch"), ("meta", "manifest")])
            check(le, re)
            check(lh, rh)
            before, after = lv["meta", "manifest"], rv["meta", "manifest"]
            # Locate it structurally from the length-prefixed signature.
            epoch_at = 46 + int.from_bytes(after[14:18], "big")
            check(before[:epoch_at], after[:epoch_at])
            check(before[epoch_at + 8:-16], after[epoch_at + 8:-16])
            check((l["geometry"]["epoch"], r["geometry"]["epoch"]), (2, 3))
            rows[target.stem] = {
                "sha256": raw_digest, "size": r["fileBytes"], "geometry": r["geometry"],
                "freelistPages": r["freelistPages"], "differingRows": changed,
                "equalMeter": lv["small_sections", 5] == rv["small_sections", 5],
            }
    return rows


def report(directory):
    results = {
        "platform": platform.platform(), "sqlite": sqlite3.sqlite_version, "profile": PROFILE,
        "limits": LIMITS, "workerIds": IDS, "inputs": {
            path.name: digest(path.read_bytes())
            for path in (WORKER, BOOT_DIR / "boot.js", BOOT_DIR / "worker-peer.js", directory / "noop.js")
        }, "heaps": {}, "comparisons": {},
    }
    for case in CASES:
        left, right = [directory / f"{case}-{trial}.sqlite" for trial in (1, 2)]
        for path in (left, right):
            results["heaps"][path.stem] = read_heap(path)[-1]
        results["comparisons"][case] = compare(left, right)
    for i in range(PRIMARY_IDS):
        for j in range(i + 1, PRIMARY_IDS):
            for trial in (1, 2):
                results["comparisons"][f"id-{i}-{j}-trial-{trial}"] = compare(
                    directory / f"init{i}-{trial}.sqlite", directory / f"init{j}-{trial}.sqlite")
    for trial in (1, 2):
        results["comparisons"][f"held-out-{trial}"] = compare(
            directory / f"init5-{trial}.sqlite", directory / f"init6-{trial}.sqlite")
    results["template"] = template_trials(directory)
    print(json.dumps(results, indent=2))


def main():
    with TemporaryDirectory(prefix="ih-empty-heap-") as scratch:
        directory = Path(scratch).resolve()
        capture(directory)
        report(directory)


if __name__ == "__main__":
    main()
