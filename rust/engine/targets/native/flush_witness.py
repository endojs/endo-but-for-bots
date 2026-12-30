"""Check the LinuxKit ext4/JBD2 path independently of the guest and QEMU."""

import re
from typing import NamedTuple

from power_oracle import require


class Row(NamedTuple):
    tid: int
    event: str
    args: str


def trace_rows(lines):
    require(isinstance(lines, list), "missing guest trace")
    rows = []
    previous = 0
    for line in lines:
        match = isinstance(line, str) and re.fullmatch(
            r"\s*.+-(\d+)\s+\[\d+\]\s+\S+\s+(\d+)\.(\d{6}):\s+(\w+)(.*)", line)
        require(match, "invalid guest trace row")
        tid, seconds, micros, event, args = match.groups()
        time = int(seconds) * 1_000_000 + int(micros)
        require(time >= previous, "guest trace time went backwards")
        previous = time
        rows.append(Row(int(tid), event, args.removeprefix(": ").strip()))
    return rows


def only(rows, description):
    matches = list(rows)
    require(len(matches) == 1, f"expected one {description}")
    return matches[0]


def verify_pending(pending, cut):
    """Require a blocked WAL writer and one outstanding journal preflush."""
    tid, fd = pending.get("tid"), pending.get("fd")
    require(type(pending.get("pid")) is int and pending["pid"] == cut["sqliteTrace"][-1]["pid"]
            and type(tid) is int and tid > 0 and type(fd) is int and fd >= 0,
            "wrong SQLite writer or descriptor")
    require(pending.get("wal") == cut["checkpointRequest"]["heap"] + "-wal",
            "wrong checkpoint WAL")
    device, inode = pending.get("device"), pending.get("inode")
    require(isinstance(device, str) and re.fullmatch(r"\d+:\d+", device)
            and isinstance(inode, str) and re.fullmatch(r"[1-9]\d*", inode),
            "invalid WAL device or inode")
    dev = device.replace(":", ",")
    syscall = pending.get("syscall")
    raw = pending.get("syscallRaw")
    args = raw.split() if isinstance(raw, str) else []
    require(syscall in ("fsync", "fdatasync") and len(args) == 9
            and args[0] == ("82" if syscall == "fsync" else "83")
            and int(args[1], 0) == fd, "wrong ARM64 sync syscall or descriptor")
    stack = pending.get("stack")
    require(isinstance(stack, list) and all(isinstance(frame, str) for frame in stack)
            and pending.get("state") == "D" and pending.get("wchan") == "jbd2_log_wait_commit"
            and re.search(r"\bjbd2_log_wait_commit\+.*\bext4_sync_file\+.*\b__arm64_sys_"
                          + syscall + r"\+", " ".join(stack)),
            "writer was not blocked in ext4 journal commit")

    rows = trace_rows(pending.get("trace"))
    sync = only((r for r in rows if r.event.startswith("sys_")), "sync entry without exit")
    ext4 = only((r for r in rows if r.event.startswith("ext4_sync_file_")), "ext4 sync without exit")
    require(sync == Row(tid, "sys_" + syscall, f"(fd: {fd})")
            and ext4.tid == tid and ext4.event == "ext4_sync_file_enter"
            and ext4.args.startswith(f"dev {dev} ino {inode} ")
            and ext4.args.endswith("datasync " + ("1" if syscall == "fdatasync" else "0")),
            "guest trace does not match the blocked WAL sync")

    wait = only((r for r in rows if r.event == "ih_jbd2_wait"), "journal waiter")
    commit = only((r for r in rows if r.event.startswith("jbd2_")), "unfinished journal commit")
    tx = re.search(r"\btransaction=(\d+)$", wait.args)
    require(wait.tid == tid and tx and commit.event == "jbd2_start_commit"
            and commit.args.startswith(f"dev {dev} transaction {tx[1]} "),
            "journal transaction mismatch")

    # The device request can be issued by kworker. Attribute it through the
    # submitting journal thread's unique preflush bio on the isolated disk.
    flushes = [r for r in rows if r.event.startswith("block_") and r.args.startswith(dev + " F")]
    require(len(flushes) == 2, "ambiguous or completed state disk flush")
    bio, issue = flushes
    require(bio.event == "block_bio_queue" and bio.tid == commit.tid
            and re.fullmatch(dev + r" FWFSM \d+ \+ [1-9]\d* \[jbd2/vda-\d+\]", bio.args)
            and issue.event == "block_rq_issue" and issue.args.startswith(dev + " FF 0 () 0 + 0 "),
            "missing journal preflush or outstanding device request")
    require(rows.index(sync) < rows.index(ext4) < min(rows.index(wait), rows.index(commit))
            and rows.index(commit) < rows.index(bio) < rows.index(issue)
            and rows.index(wait) < rows.index(issue),
            "guest flush trace out of order")
    return {"writer": pending["pid"], "thread": tid, "syscall": syscall, "fd": fd,
            "device": device, "inode": inode, "transaction": int(tx[1]),
            "journal_thread": commit.tid, "issuer": issue.tid}
