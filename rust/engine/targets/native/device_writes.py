"""Validate paired guest block-write observations for worker checkpoints."""

import math


PAYLOADS = (16, 100)
MODES = ("legacy", "incremental")
WORKLOADS = ("control", "idle", "resident", "clean", "scalar", "sparse")
QUIET = ("idle", "resident")
ACTIVE = ("clean", "scalar", "sparse")
DIRTY = ("scalar", "sparse")
SECTOR_BYTES = 512
COUNTERS = ("sectors", "writes", "flushes")


def _natural(record, field, label):
    value = record.get(field)
    if type(value) is not int or value < 0:
        raise ValueError(f"{label}: invalid {field}")
    return value


def verify_device_writes(rows):
    """Check raw samples and workload semantics, then return per-case totals."""
    expected = [(size, mode, workload) for size in PAYLOADS
                for mode in MODES for workload in WORKLOADS]
    results = {}
    # Each size and mode has one guest boot with a shared counter origin.
    previous = {}
    for row in rows:
        if not isinstance(row, dict):
            raise ValueError("expected a device-write case object")
        size = _natural(row, "payloadMiB", "device-write case")
        mode, workload = row.get("mode"), row.get("workload")
        key = (size, mode, workload)
        if key not in expected:
            raise ValueError(f"unexpected device-write case {key}")
        label = f"{size} MiB {mode} {workload}"
        if key in results:
            raise ValueError(f"{label}: duplicate case")
        if _natural(row, "imageBytes", label) < size * 1024**2:
            raise ValueError(f"{label}: heap image is smaller than its retained payload")

        cycles = 5 if workload in ACTIVE else 0
        dirty = workload in DIRTY
        legacy = mode == "legacy"
        count = cycles or 1
        copies = 2 * cycles if legacy else 0
        starts = 2 * cycles if legacy else cycles
        requests = cycles if legacy or dirty else 0
        for field, wanted in (
            ("heapCopies", copies),
            ("heapHashes", copies),
            ("workerStarts", starts),
            ("snapshotRequests", requests),
            ("finalCut", count + 1 if dirty else 1),
            ("verifiedCounter", count + 1 if workload == "scalar" else 1),
        ):
            actual = _natural(row, field, label)
            if actual != wanted:
                raise ValueError(f"{label}: expected {field}={wanted}, got {actual}")
        state_writes = _natural(row, "metadataAndJournalWrites", label)
        if (state_writes > 0) != (requests > 0):
            raise ValueError(f"{label}: unexpected metadata and journal writes ({state_writes})")

        samples = row.get("samples")
        if not isinstance(samples, list) or len(samples) != count:
            raise ValueError(f"{label}: expected {count} block counter samples")
        totals = dict.fromkeys(COUNTERS, 0)
        elapsed_ms = 0
        boot = (size, mode)
        last = previous.setdefault(boot, dict.fromkeys(COUNTERS, 0))
        for index, sample in enumerate(samples, 1):
            window = f"{label} sample {index}"
            if not isinstance(sample, dict):
                raise ValueError(f"{window}: expected a block counter sample object")
            elapsed = sample.get("elapsedMs")
            if type(elapsed) not in (int, float) or not math.isfinite(elapsed) or elapsed < 0:
                raise ValueError(f"{window}: invalid elapsedMs")
            if workload in QUIET and elapsed < 25_000:
                raise ValueError(f"{window}: quiet observation lasted less than 25 seconds")
            elapsed_ms += elapsed
            deltas = {}
            for counter in COUNTERS:
                before = _natural(sample, f"{counter}Before", window)
                after = _natural(sample, f"{counter}After", window)
                if not last[counter] <= before <= after:
                    raise ValueError(f"{window}: {counter} counter regressed")
                last[counter] = after
                deltas[counter] = after - before
                totals[counter] += deltas[counter]
            # On virtio a flush can finish as both a write request and a
            # flush request without transferring any sectors.
            if deltas["sectors"] and not deltas["writes"]:
                raise ValueError(f"{window}: inconsistent write sectors and requests")
            if dirty and deltas["sectors"] == 0:
                raise ValueError(f"{window}: dirty checkpoint recorded no block writes")

        results[key] = {
            "payloadMiB": size, "mode": mode, "workload": workload,
            "bytesWritten": totals["sectors"] * SECTOR_BYTES,
            "writesCompleted": totals["writes"],
            "flushesCompleted": totals["flushes"],
            "elapsedMs": elapsed_ms,
        }

    missing = [key for key in expected if key not in results]
    if missing:
        raise ValueError(f"missing device-write cases: {missing}")
    return [results[key] for key in expected]


def write_regressions(totals):
    """Evaluate performance separately so a valid negative result is reportable."""
    amounts = {(row["payloadMiB"], row["mode"], row["workload"]): row["bytesWritten"]
               for row in totals}
    failures = []
    for size in PAYLOADS:
        for workload in ACTIVE:
            legacy = amounts[size, "legacy", workload]
            incremental = amounts[size, "incremental", workload]
            if incremental >= legacy:
                failures.append(f"{size} MiB {workload}: incremental wrote {incremental} bytes,"
                                f" expected less than legacy's {legacy}")
    return failures
