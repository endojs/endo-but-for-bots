"""Check ext4 writeback by file lifetime during supervisor sleep."""

import re

from service_window import compare_series, decimal


def require(condition, message):
    if not condition:
        raise ValueError(message)


def inventory(files, count):
    """Bind roles to the original private files, independently of directory order."""
    before, after = files["before"], files["after"]
    pairs = before["privateHeaps"]
    require(before["published"] == [] and after["privateHeaps"] == []
            and len(pairs) == len(after["published"]) == count,
            "expected first publication of all private heaps")

    def inode(file):
        require(decimal(file["inode"], "inode") > 0 and decimal(file["bytes"], "file size") > 0,
                "invalid heap file")
        return file["inode"]

    main = {inode(pair["main"]) for pair in pairs}
    wal = {inode(pair["wal"]) for pair in pairs}
    require(len(main | wal) == 2 * count, "duplicate heap file identity")
    require({inode(file) for file in after["published"]} == main,
            "published heap did not preserve private inode")
    return main, wal


def parse_trace(files, device):
    """LinuxKit's mono clock and Node hrtime both use CLOCK_MONOTONIC."""
    trace = files["trace"]
    require(files["device"] == device and "[mono]" in files["clock"].split()
            and files["pageSize"] == 4096, "unexpected trace device, clock or page size")
    require(isinstance(trace, list) and files["written"] == files["entries"] == len(trace),
            "lost filesystem events")
    marks = {}
    events = []
    previous = 0
    for row in trace:
        match = re.fullmatch(r"(\d+)\.(\d{6}): (\w+): (.+)", row)
        require(match, "invalid trace row")
        sec, us, name, fields = match.groups()
        time = (int(sec) * 1_000_000 + int(us)) * 1000
        require(time >= previous, "trace clock regressed")
        previous = time
        if name == "tracing_mark_write":
            require(fields not in marks, "duplicate trace marker")
            marks[fields] = time
            continue
        require(name in ("ext4_allocate_inode", "ext4_free_inode", "ext4_unlink_enter",
                         "ext4_unlink_exit", "ext4_writepages_result"), "unknown filesystem event")
        match = re.fullmatch(r"dev (\d+,\d+) ino (\d+) (.+)", fields)
        require(match and match[1] == device.replace(":", ","), "wrong filesystem device")
        events.append((time, name, match[2], match[3]))
    require(list(marks) == ["inventory-start", "sample-start", "sample-end", "inventory-end"],
            "incomplete filesystem observation")
    return marks, events


def verify_databases(files, ids, totals):
    """Join worker snapshot records to the observed private-to-published inodes."""
    wal = {p["main"]["inode"]: p["wal"]["inode"] for p in files["before"]["privateHeaps"]}
    published = {row["inode"]: row["bytes"] for row in files["after"]["published"]}
    require(files["frozen"] is True, "service running during inspection")
    rows = files["databases"]
    require(len(rows) == len(ids) and {r["workerId"] for r in rows} == ids
            and {r["inode"]: r["bytes"] for r in rows} == published,
            "worker mapping does not cover the same published heaps")
    roles = {"app:mailbox", "registry", "native:control", "native:clock", "workspace:default"}
    require(len(rows) == len(roles) and {r["role"] for r in rows} == roles,
            "unexpected supervisor fixture roles")
    summaries = []
    for row in rows:
        ino = row["inode"]
        size = decimal(row["bytes"], "published file length")
        objects = {item["name"]: item["bytes"] for item in row["objects"]}
        require(len(objects) == len(row["objects"])
                and {"slot_pages", "chunk_exts", "small_sections", "sqlite_schema"} <= objects.keys()
                and row["pageSize"] == 4096
                and all(type(n) is int and n > 0 and n % 4096 == 0 for n in objects.values()),
                "invalid SQLite object space")
        require(type(row["freePages"]) is int and row["freePages"] >= 0,
                "invalid SQLite freelist")
        free = row["freePages"] * row["pageSize"]
        remaining = size - free - sum(objects.values())
        require(remaining >= 0, "SQLite objects exceed file length")
        sections = row["sections"]
        require(sections and [s["id"] for s in sections] == list(range(len(sections)))
                and all(type(s["bytes"]) is int and s["bytes"] >= 0 for s in sections)
                and sum(s["bytes"] for s in sections) <= objects["small_sections"],
                "invalid SQLite section lengths")
        chunks = row["chunks"]
        require(all(type(n) is int and n >= 0 for n in chunks.values())
                and chunks["ordinaryBytes"] + chunks["reusableBytes"] == chunks["totalBytes"]
                and 0 < chunks["totalBytes"] <= objects["chunk_exts"]
                and chunks["ordinaryBytes"] >= 4 * chunks["ordinarySpans"] > 0
                and chunks["reusableBytes"] >= 8 * chunks["reusableSpans"]
                and bool(chunks["reusableBytes"]) == bool(chunks["reusableSpans"]),
                "invalid chunk arena accounting")
        summaries.append({"role": row["role"], "mainInode": ino, "walInode": wal[ino],
                          "mainPages": totals[ino], "walPages": totals[wal[ino]], "fileBytes": size,
                          "objectBytes": sum(objects.values()), "freeBytes": free,
                          "remainingBytes": remaining})
    return sorted(summaries, key=lambda row: row["fileBytes"], reverse=True)


def verify_files(observations, files):
    """The production WAL path must write back both files for every worker."""
    checked = measure_files(observations, files)
    require(all(checked["firstSleepPagesByInode"].values()),
            "missing first sleep writeback for a heap file")
    return checked


def measure_files(observations, files):
    """Trace all file lifetimes before checking strategy-specific writeback."""
    service = compare_series(observations, tracing=True)
    windows = service["windows"]
    first = observations[0]["before"]
    count = len(first["status"]["workers"])
    index = 2
    require([row["activity"] for row in windows[index:]] == ["sleep-snapshot", "quiet"],
            "need one first sleep followed by a quiet window")
    require(windows[index]["attempts"]["snapshot"] == count
            and observations[index]["before"]["status"]["timings"]["snapshot"]["count"] == 0
            and all(w["awake"] for w in first["status"]["workers"])
            and all(not w["awake"] for w in observations[-1]["after"]["status"]["workers"]),
            "expected all workers to take a first sleep snapshot")
    main, wal = inventory(files, count)
    marks, events = parse_trace(files, first["identity"]["device"])
    bounds = [(int(w["before"]["monotonicNs"]), int(w["after"]["monotonicNs"]))
              for w in observations]
    require(marks["sample-start"] < bounds[0][0] and bounds[-1][1] < marks["sample-end"],
            "trace does not enclose kernel samples")

    def bucket(time):
        # Ftrace prints microseconds. Avoid resolving events at an uncertain edge.
        for i, (start, end) in enumerate(bounds):
            if start + 1000 < time < end - 1000:
                return i
        return len(bounds)

    pages = [dict.fromkeys(("main", "wal", "other"), 0) for _ in range(len(bounds) + 1)]
    totals = dict.fromkeys(main | wal, 0)
    state = dict.fromkeys(wal, "open")
    for time, event, ino, fields in events:
        at = bucket(time)
        if event == "ext4_writepages_result":
            match = re.fullmatch(r"ret 0 pages_written (\d+) pages_skipped \d+ "
                                 r"sync_mode [01] writeback_index \d+", fields)
            require(match, "unexpected ext4 writeback result")
            n = int(match[1])
            role = "other"
            if ino in main:
                role = "main"
            elif ino in wal and state[ino] != "freed":
                role = "wal"
            pages[at][role] += n
            if at == index and role != "other":
                totals[ino] += n
            continue
        require(ino not in main, "main database identity changed during trace")
        if ino not in wal or state[ino] == "freed":
            continue
        require(at == index, "WAL lifetime changed outside first sleep")
        expected = {"open": ("ext4_unlink_enter", "unlinking"),
                    "unlinking": ("ext4_unlink_exit", "unlinked"),
                    "unlinked": ("ext4_free_inode", "freed")}
        name, next_state = expected[state[ino]]
        require(event == name and (name != "ext4_unlink_exit" or fields == "ret 0"),
                "ambiguous WAL lifetime")
        state[ino] = next_state
    require(set(state.values()) == {"freed"}, "missing WAL removal")
    ids = {row["workerId"] for row in first["status"]["workers"]}
    databases = verify_databases(files, ids, totals)
    published = {row["workerId"]: row["bytes"] for row in files["databases"]}
    for edge in ("before", "after"):
        for worker in observations[-1][edge]["status"]["workers"]:
            if "heapBytes" in worker:
                require(worker["heapBytes"] == published[worker["workerId"]],
                        "sampled heap size differs from closed file")
    device = files["device"]
    differences = []
    for row, counts in zip(windows, pages):
        equivalent = sum(counts.values()) * files["pageSize"]
        differences.append({
            "resultPageBytes": equivalent,
            "serviceMinusResultPageBytes": int(row["serviceWriteBytes"][device]) - equivalent,
            "volumeMinusResultPageBytes": int(row["volume"]["writtenBytes"]) - equivalent,
        })
    return {
        "service": service,
        "databases": databases,
        "differencesByWindow": differences,
        "firstSleep": index,
        "pagesByWindow": pages[:-1],
        "pagesOutsideWindows": pages[-1],
        "firstSleepPagesByInode": dict(sorted(totals.items())),
    }
