"""Capture actual process and allocator observations at blocked child phases."""
import json
import os
from pathlib import Path
import select
import subprocess
import sys


def fields(line):
    return {key: int(value) for key, value in (part.split("=") for part in line.split())}


def label_addresses(phases):
    """Keep pointer identity per child without capturing its ASLR addresses."""
    addresses = {0: 0}
    for row in phases.values():
        for key in ("ptr", "calloc_addr", "old_addr", "new_addr"):
            row[key] = addresses.setdefault(row[key], len(addresses))


def measure(executable, library, path, mode):
    env = os.environ | {"DYLD_INSERT_LIBRARIES": str(library)}
    with subprocess.Popen(
        [executable, mode, path],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        env=env,
    ) as process:
        phases = {}
        for line in process.stdout:
            kind, name, rest = line.split(maxsplit=2)
            assert kind == "phase", line
            assert select.select([process.stderr], [], [], 10)[0], "allocator hook did not report"
            allocator_line = process.stderr.readline()
            assert allocator_line.startswith("allocator "), allocator_line
            arena = fields(rest)
            alloc = fields(allocator_line.split(maxsplit=1)[1])
            assert alloc["task_status"] == 0, alloc
            phases[name] = arena | alloc
            process.stdin.write("\n")
            process.stdin.flush()

        _, status, usage = os.wait4(process.pid, 0)
        process.returncode = os.waitstatus_to_exitcode(status)
        assert process.returncode == 0, process.stderr.read()

    if mode != "none":
        start, end = phases["attach"], phases["append"]
        assert end["cap"] >= end["len"] and end["len"] == start["len"] + 12
        assert start["calloc_addr"] == start["ptr"]
        assert start["calloc_request"] == start["cap"] == start["len"]
        assert end["old_addr"] == start["ptr"] and end["new_addr"] == end["ptr"]
        assert end["realloc_request"] == end["cap"]
        assert end["large_reallocs"] == start["large_reallocs"] + 1
        if mode == "evicted":
            assert phases["evict"]["resident"] == 0
    label_addresses(phases)
    return {
        "phases": phases,
        "peak_rss": usage.ru_maxrss,
        "minor_faults": usage.ru_minflt,
        "major_faults": usage.ru_majflt,
    }


def main():
    executable, library, scratch = (Path(arg).resolve() for arg in sys.argv[1:])
    assert sys.platform == "darwin", "allocator zone stats and wait4 RSS units are macOS-specific"
    results = {}
    for mib in (1, 16, 128):
        path = scratch / f"{mib}.sqlite"
        subprocess.run([executable, "seed", path, str(mib)], check=True)
        sizes = {mode: measure(executable, library, path, mode)
                 for mode in ("none", "cold", "resident", "evicted")}
        assert len({sizes[mode]["phases"]["append"]["raw"]
                    for mode in ("cold", "resident", "evicted")}) == 1
        results[mib] = sizes
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
