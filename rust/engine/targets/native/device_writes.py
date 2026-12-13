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
DAEMON_WORKLOADS = ("control", "asleep", "inspect", "firstRead", "resident", "reads", "sleep")
STORE_CATEGORIES = ("hub", "journal", "metadata", "other")


def _natural(record, field, label):
    value = record.get(field)
    if type(value) is not int or value < 0:
        raise ValueError(f"{label}: invalid {field}")
    return value


def _sample_deltas(sample, last, label, *, quiet=False, dirty=False):
    if not isinstance(sample, dict):
        raise ValueError(f"{label}: expected a block counter sample object")
    elapsed = sample.get("elapsedMs")
    if (type(elapsed) not in (int, float) or elapsed < 0 or
            (type(elapsed) is float and not math.isfinite(elapsed))):
        raise ValueError(f"{label}: invalid elapsedMs")
    if quiet and elapsed < 25_000:
        raise ValueError(f"{label}: quiet observation lasted less than 25 seconds")
    deltas = {}
    for counter in COUNTERS:
        before = _natural(sample, f"{counter}Before", label)
        after = _natural(sample, f"{counter}After", label)
        if not last[counter] <= before <= after:
            raise ValueError(f"{label}: {counter} counter regressed")
        last[counter] = after
        deltas[counter] = after - before
    # A virtio flush can advance both request counters with no sectors written.
    if deltas["sectors"] and not deltas["writes"]:
        raise ValueError(f"{label}: inconsistent write sectors and requests")
    if dirty and not deltas["sectors"]:
        raise ValueError(f"{label}: dirty checkpoint recorded no block writes")
    return deltas, elapsed


def _block_totals(deltas, elapsed):
    return {
        "bytesWritten": deltas["sectors"] * SECTOR_BYTES,
        "writesCompleted": deltas["writes"],
        "flushesCompleted": deltas["flushes"],
        "elapsedMs": elapsed,
    }


def verify_daemon_writes(observation):
    """Check one daemon boot's ordered workload windows and return block totals."""
    if not isinstance(observation, dict):
        raise ValueError("expected a daemon-write observation object")
    if _natural(observation, "verifiedCounter", "daemon-write observation") != 1:
        raise ValueError("daemon-write observation: expected verifiedCounter=1")
    samples = observation.get("samples")
    if not isinstance(samples, list) or len(samples) != len(DAEMON_WORKLOADS):
        raise ValueError("expected seven daemon-write samples")

    last = dict.fromkeys(COUNTERS, 0)
    results = []
    for workload, sample in zip(DAEMON_WORKLOADS, samples):
        if not isinstance(sample, dict) or sample.get("workload") != workload:
            raise ValueError(f"expected daemon-write sample for {workload}")
        asleep = workload == "asleep"
        no_requests = asleep or workload == "resident"
        first_read = workload == "firstRead"
        sleeping = workload == "sleep"
        expected_answers = {"firstRead": 1, "reads": 5}.get(workload, 0)
        for field, expected in (
            ("awakeBefore", 2 if workload in ("resident", "reads", "sleep") else 0),
            ("inspections", 5 if workload == "inspect" else 0),
            ("snapshots", 2 if sleeping else 0),
        ):
            if _natural(sample, field, workload) != expected:
                raise ValueError(f"{workload}: expected {field}={expected}")

        awake_after = _natural(sample, "awakeAfter", workload)
        wakes = _natural(sample, "wakes", workload)
        if asleep:
            if awake_after > 2 or wakes != awake_after:
                raise ValueError(f"{workload}: wakes must match the number of awake workers (0–2)")
        else:
            expected_awake = 2 if workload in ("firstRead", "resident", "reads") else 0
            if awake_after != expected_awake:
                raise ValueError(f"{workload}: expected awakeAfter={expected_awake}")
            expected_wakes = 2 if first_read else 0
            if wakes != expected_wakes:
                raise ValueError(f"{workload}: expected wakes={expected_wakes}")

        answers = sample.get("answers")
        if (not isinstance(answers, list) or len(answers) != expected_answers or
                any(type(answer) is not int or answer != 1 for answer in answers)):
            raise ValueError(f"{workload}: expected {expected_answers} answers of one")
        deliveries = _natural(sample, "deliveries", workload)
        if no_requests:
            if deliveries < wakes:
                raise ValueError(f"{workload}: expected at least one delivery per wake")
        elif (expected_answers and deliveries < expected_answers) or (
                not expected_answers and deliveries != 0):
            raise ValueError(f"{workload}: unexpected delivery count {deliveries}")

        store = sample.get("store")
        if not isinstance(store, dict):
            raise ValueError(f"{workload}: expected a store observation object")
        for category in STORE_CATEGORIES:
            label = f"{workload} store {category}"
            amounts = store.get(category)
            if not isinstance(amounts, dict):
                raise ValueError(f"{label}: expected write totals")
            writes = _natural(amounts, "writes", label)
            byte_count = _natural(amounts, "bytes", label)
            if byte_count and not writes:
                raise ValueError(f"{label}: submitted bytes with no completed writes")
            if expected_answers and category == "hub" and (not writes or not byte_count):
                raise ValueError(f"{label}: expected positive writes and bytes")
            if category == "journal":
                appends = _natural(amounts, "appends", label)
                if appends > writes:
                    raise ValueError(f"{label}: completed appends exceed writes")
                gc_answers = _natural(amounts, "gcAnswers", label)
                if gc_answers > appends:
                    raise ValueError(f"{label}: gcAnswers exceeds completed appends")
                if no_requests and appends != deliveries:
                    raise ValueError(f"{label}: completed appends must match deliveries")
                if expected_answers and (not appends or not byte_count):
                    raise ValueError(f"{label}: expected positive appends and bytes")

        deltas, elapsed = _sample_deltas(
            sample, last, workload, quiet=no_requests, dirty=sleeping
        )
        if expected_answers and not deltas["sectors"]:
            raise ValueError(f"{workload}: guest reads recorded no block writes")
        results.append({"workload": workload, **_block_totals(deltas, elapsed)})
    return results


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
            deltas, elapsed = _sample_deltas(
                sample, last, window, quiet=workload in QUIET, dirty=dirty
            )
            elapsed_ms += elapsed
            for counter, delta in deltas.items():
                totals[counter] += delta

        results[key] = {
            "payloadMiB": size, "mode": mode, "workload": workload,
            **_block_totals(totals, elapsed_ms),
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
