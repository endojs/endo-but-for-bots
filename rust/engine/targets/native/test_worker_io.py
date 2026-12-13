"""Check a returned SQLite WAL write error in an isolated native worker on Unix.

Run from the repository root after building the release worker:
    python3 -B rust/engine/targets/native/test_worker_io.py

Only the faulting child receives a file-size limit. An ordinary worker reopens
the on-disk files. These observations cover checkpoint replies and WAL bytes.
"""

import argparse
from contextlib import contextmanager
import json
from pathlib import Path
import shutil
import signal
import subprocess
from tempfile import TemporaryDirectory

from measure_sparse_checkpoint import LIMITS, expect, receive, request

EDIT = "count++; globalThis.bytes = new Uint8Array(1024 * 1024); bytes.fill(66); count"
WAL_HEADER = 32
FRAME_HEADER = 24


@contextmanager
def worker(binary, heap, mode, file_limit=None):
    limit_child = None
    if file_limit is not None:
        import resource

        def limit_child():
            signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
            resource.setrlimit(resource.RLIMIT_FSIZE, (file_limit, file_limit))

    command = [binary, heap, "wal-write-failure", heap.parent / "lease",
               json.dumps(dict(LIMITS, heapMode=mode))]
    with subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, text=True,
        preexec_fn=limit_child,
    ) as proc:
        try:
            yield proc, receive(proc, "ready")
        finally:
            if proc.poll() is None:
                proc.kill()


def clean_exit(proc):
    output, error = proc.communicate(timeout=30)
    expect((proc.returncode, output, error), (0, "", ""))


def check_reopen(binary, heap, token, probe):
    with worker(binary, heap, "resume") as (proc, ready):
        expect(ready["token"], token)
        restored, _ = request(proc, "eval", source=probe)
        expect(restored["result"], "true")
        clean_exit(proc)


@contextmanager
def staged_mutation(binary, heap, predecessor, limit=None):
    with worker(binary, heap, "resume", limit) as (proc, ready):
        expect(ready["token"], predecessor)
        mutation, _ = request(proc, "eval", source=EDIT)
        expect(mutation["result"], "2")
        wal = Path(f"{heap}-wal")
        expect(wal.stat().st_size, 0)
        yield proc, ready["nextToken"], wal


def verify_wal_write_failure(binary, directory):
    seed = directory / "seed.sqlite"
    with worker(binary, seed, "create") as (proc, ready):
        result, _ = request(proc, "eval", source="globalThis.count = 1; count")
        expect(result["result"], "1")
        predecessor = ready["nextToken"]
        result, _ = request(proc, "checkpoint", token=predecessor, close=True)
        expect(result["token"], predecessor)
        clean_exit(proc)
    expect(Path(f"{seed}-wal").exists(), False)

    with seed.open("rb") as image:
        header = image.read(18)
    expect(header[:16], b"SQLite format 3\0")
    page_size = int.from_bytes(header[16:18], "big")
    if page_size == 1:
        page_size = 65536
    frame_size = FRAME_HEADER + page_size
    # The main file fits. Interrupt a page payload inside the new WAL.
    main_size = seed.stat().st_size
    whole_frames = main_size // frame_size + 1
    limit = WAL_HEADER + whole_frames * frame_size + FRAME_HEADER + page_size // 2

    control = directory / "control.sqlite"
    shutil.copyfile(seed, control)
    with staged_mutation(binary, control, predecessor) as (proc, successor, wal):
        committed, _ = request(proc, "checkpoint", token=successor, close=False)
        expect(committed["token"], successor)
        data = wal.read_bytes()
        control_size = len(data)
        expect(int.from_bytes(data[8:12], "big"), page_size)
        expect((control_size - WAL_HEADER) % frame_size, 0)
        final_frame = data[-frame_size:]
        if limit >= control_size - frame_size or final_frame[4:8] == bytes(4):
            raise AssertionError("expected a complete commit frame above the file limit")
        clean_exit(proc)
    check_reopen(binary, control, successor,
                 "count === 2 && bytes.length === 1048576 && bytes[1048575] === 66")

    fault = directory / "fault.sqlite"
    shutil.copyfile(seed, fault)
    with staged_mutation(binary, fault, predecessor, limit) as (proc, successor, wal):
        # SQLite can unlink the WAL while closing on error. A read-only
        # descriptor keeps the bytes observable without acquiring a lock.
        with wal.open("rb") as observed:
            checkpoint = {"op": "checkpoint", "token": successor, "close": False}
            output, diagnostic = proc.communicate(json.dumps(checkpoint) + "\n", timeout=30)
            expect(output, "")
            if (proc.returncode <= 0 or "checkpoint: Io(" not in diagnostic
                    or "sqlite:" not in diagnostic):
                raise AssertionError(f"expected SQLite checkpoint error: {proc.returncode}, {diagnostic}")
            data = observed.read()
            expect(len(data), limit)
            expect(int.from_bytes(data[8:12], "big"), page_size)
            for offset in range(WAL_HEADER, len(data), frame_size):
                frame = data[offset:offset + FRAME_HEADER]
                expect(len(frame), FRAME_HEADER)
                if int.from_bytes(frame[:4], "big") == 0:
                    raise AssertionError("expected a WAL frame with a page number")
                expect(frame[4:8], bytes(4))  # No commit among the retained frames.
                expect(frame[8:16], data[16:24])
            evidence = {
                "main_bytes": main_size, "file_limit": limit,
                "control_wal_bytes": control_size, "failed_wal_bytes": len(data),
                "wal_path_retained": wal.exists(), "exit_status": proc.returncode,
                "diagnostic": diagnostic.strip(),
            }
    check_reopen(binary, fault, predecessor, "count === 1 && typeof bytes === 'undefined'")
    return evidence


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--worker", type=Path,
                        default=Path("target/release/thixotrope-ironhorse-worker"))
    binary = parser.parse_args().worker.resolve(strict=True)
    with TemporaryDirectory() as scratch:
        print(json.dumps(verify_wal_write_failure(binary, Path(scratch))))


if __name__ == "__main__":
    main()
