"""Validate paired guest block-write observations for worker checkpoints."""

import math
import re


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
HUB_PUBLICATIONS = (0, 128, 2048)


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


def _daemon_sample(sample, last, workload, label):
    if not isinstance(sample, dict) or sample.get("workload") != workload:
        raise ValueError(f"expected daemon-write sample for {label}")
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
        if _natural(sample, field, label) != expected:
            raise ValueError(f"{label}: expected {field}={expected}")

    awake_after = _natural(sample, "awakeAfter", label)
    wakes = _natural(sample, "wakes", label)
    if asleep:
        if awake_after > 2 or wakes != awake_after:
            raise ValueError(f"{label}: wakes must match the number of awake workers (0–2)")
    else:
        expected_awake = 2 if workload in ("firstRead", "resident", "reads") else 0
        if awake_after != expected_awake:
            raise ValueError(f"{label}: expected awakeAfter={expected_awake}")
        expected_wakes = 2 if first_read else 0
        if wakes != expected_wakes:
            raise ValueError(f"{label}: expected wakes={expected_wakes}")

    answers = sample.get("answers")
    if (not isinstance(answers, list) or len(answers) != expected_answers or
            any(type(answer) is not int or answer != 1 for answer in answers)):
        raise ValueError(f"{label}: expected {expected_answers} answers of one")
    deliveries = _natural(sample, "deliveries", label)
    if no_requests:
        if deliveries < wakes:
            raise ValueError(f"{label}: expected at least one delivery per wake")
    elif (expected_answers and deliveries < expected_answers) or (
            not expected_answers and deliveries != 0):
        raise ValueError(f"{label}: unexpected delivery count {deliveries}")

    store = sample.get("store")
    if not isinstance(store, dict):
        raise ValueError(f"{label}: expected a store observation object")
    for category in STORE_CATEGORIES:
        store_label = f"{label} store {category}"
        amounts = store.get(category)
        if not isinstance(amounts, dict):
            raise ValueError(f"{store_label}: expected write totals")
        writes = _natural(amounts, "writes", store_label)
        byte_count = _natural(amounts, "bytes", store_label)
        if byte_count and not writes:
            raise ValueError(f"{store_label}: submitted bytes with no completed writes")
        if expected_answers and category == "hub" and (not writes or not byte_count):
            raise ValueError(f"{store_label}: expected positive writes and bytes")
        if category == "journal":
            appends = _natural(amounts, "appends", store_label)
            if appends > writes:
                raise ValueError(f"{store_label}: completed appends exceed writes")
            gc_answers = _natural(amounts, "gcAnswers", store_label)
            if gc_answers > appends:
                raise ValueError(f"{store_label}: gcAnswers exceeds completed appends")
            if no_requests and appends != deliveries:
                raise ValueError(f"{store_label}: completed appends must match deliveries")
            if expected_answers and (not appends or not byte_count):
                raise ValueError(f"{store_label}: expected positive appends and bytes")

    deltas, elapsed = _sample_deltas(
        sample, last, label, quiet=no_requests, dirty=sleeping
    )
    if expected_answers and not deltas["sectors"]:
        raise ValueError(f"{label}: guest reads recorded no block writes")
    return {"workload": workload, **_block_totals(deltas, elapsed)}


def verify_hub_growth(trials, last):
    """Match three resident-read windows and compare hub submissions with baseline."""
    if not isinstance(trials, list) or len(trials) != len(HUB_PUBLICATIONS):
        raise ValueError("expected three daemon hub trials")

    baseline = None
    previous_extra_bytes = 0
    results = []
    for extra_publications, trial in zip(HUB_PUBLICATIONS, trials):
        label = f"hub trial with {extra_publications} extra publications"
        totals = _daemon_sample(trial, last, "reads", label)
        for field, expected in (
            ("extraPublications", extra_publications),
            ("verifiedPublications", extra_publications),
            ("verifiedCounter", 1),
        ):
            if _natural(trial, field, label) != expected:
                raise ValueError(f"{label}: expected {field}={expected}")

        extra_bytes = _natural(trial, "extraBytes", label)
        if extra_publications == 0:
            if extra_bytes != 0:
                raise ValueError(f"{label}: expected extraBytes=0")
        elif extra_bytes <= previous_extra_bytes:
            raise ValueError(f"{label}: expected extraBytes to increase")
        previous_extra_bytes = extra_bytes

        hub_bytes_before = _natural(trial, "hubBytesBefore", label)
        hub_bytes_after = _natural(trial, "hubBytesAfter", label)
        for field, size in (("hubBytesBefore", hub_bytes_before),
                            ("hubBytesAfter", hub_bytes_after)):
            if size <= extra_bytes:
                raise ValueError(f"{label}: {field} must exceed extraBytes")

        hub = trial["store"]["hub"]
        journal = trial["store"]["journal"]
        counts = {
            "deliveries": trial["deliveries"],
            "journal appends": journal["appends"],
            "journal gcAnswers": journal["gcAnswers"],
            "hub writes": hub["writes"],
        }
        if baseline is None:
            baseline = counts
            baseline_hub_bytes = hub["bytes"]
        for field, count in counts.items():
            if count != baseline[field]:
                raise ValueError(f"{label}: {field} must match the baseline")

        results.append({
            **totals,
            "extraPublications": extra_publications,
            "extraBytes": extra_bytes,
            "hubBytesBefore": hub_bytes_before,
            "hubBytesAfter": hub_bytes_after,
            "hubWrites": hub["writes"],
            "hubBytes": hub["bytes"],
            "incrementalHubBytes": hub["bytes"] - baseline_hub_bytes,
            "expectedIncrementalHubBytes": extra_bytes * hub["writes"],
        })
    return results


PHASES = ("coldStart", "restore", "init", "replay", "live", "checkpoint", "sleepSnapshot", "sleep")


def timing_delta(previous, current, label, phases=PHASES):
    if not isinstance(current, dict) or current.keys() != set(phases):
        raise ValueError(f"{label}: incomplete timing phases")
    counts = {}
    for phase, metric in current.items():
        if not isinstance(metric, dict):
            raise ValueError(f"{label}: missing metric for {phase}")
        count = _natural(metric, "count", f"{label} {phase}")
        elapsed = metric.get("milliseconds")
        if (type(elapsed) not in (int, float) or elapsed < 0
                or (type(elapsed) is float and not math.isfinite(elapsed))):
            raise ValueError(f"{label}: invalid milliseconds for {phase}")
        prior = previous[phase] if previous else {"count": 0, "milliseconds": 0}
        counts[phase] = count - prior["count"]
        if counts[phase] < 0 or elapsed < prior["milliseconds"]:
            raise ValueError(f"{label}: {phase} counter regressed")
        if not counts[phase] and elapsed != prior["milliseconds"]:
            raise ValueError(f"{label}: {phase} time changed without a settled attempt")
    return counts


def verify_worker_timings(samples, trials):
    """Check transport counters against a separate engine wrapper in the two-vat fixture."""
    ids = None
    previous = {}
    for index, sample in enumerate(samples + trials):
        workload = sample["workload"]
        label = f"{workload} sample {index}"
        rows = sample.get("workerTimings")
        if (not isinstance(rows, list) or len(rows) != 2
                or any(not isinstance(row, dict) for row in rows)):
            raise ValueError(f"{label}: expected two worker timing rows")
        pair = [row.get("workerId") for row in rows]
        if (any(not isinstance(key, str) or not re.fullmatch(r"[0-9a-f]{32}", key) for key in pair)
                or pair[0] == pair[1] or (ids is not None and pair != ids)):
            raise ValueError(f"{label}: expected distinct and stable full worker IDs")
        ids = pair
        # Each hub-growth trial starts its own daemon on the same closed fixture.
        if index >= len(samples):
            previous.clear()
        wakes = deliveries = snapshots = 0
        for worker_id, row in zip(pair, rows):
            window = f"{label} worker {worker_id}"
            before, after = row.get("before"), row.get("after")
            timing_delta(previous.get(worker_id), before, window)
            counts = timing_delta(before, after, window)
            previous[worker_id] = after
            if counts["coldStart"] or counts["init"] or counts["checkpoint"]:
                raise ValueError(f"{window}: unexpected boot, init or cadence checkpoint")
            if counts["sleep"] != int(workload == "sleep") or counts["sleepSnapshot"] != counts["sleep"]:
                raise ValueError(f"{window}: expected one snapshot per explicit sleep")
            if counts["restore"] > 1 or bool(counts["restore"]) != bool(counts["replay"]):
                raise ValueError(f"{window}: expected wake by journal delivery")
            delivered = counts["replay"] + counts["live"]
            if workload in ("firstRead", "reads") and not delivered:
                raise ValueError(f"{window}: read missed one worker")
            if workload == "asleep" and delivered and not counts["restore"]:
                raise ValueError(f"{window}: sleeping worker delivered without restore")
            wakes += counts["restore"]
            deliveries += delivered
            snapshots += counts["sleepSnapshot"]
        for field, actual in (("wakes", wakes), ("deliveries", deliveries), ("snapshots", snapshots)):
            if actual != sample[field]:
                raise ValueError(f"{label}: per-worker {field} disagree with engine totals")


def verify_daemon_writes(observation):
    """Check one boot's daemon and hub windows and return their write totals."""
    if not isinstance(observation, dict):
        raise ValueError("expected a daemon-write observation object")
    if _natural(observation, "verifiedCounter", "daemon-write observation") != 1:
        raise ValueError("daemon-write observation: expected verifiedCounter=1")
    samples = observation.get("samples")
    if not isinstance(samples, list) or len(samples) != len(DAEMON_WORKLOADS):
        raise ValueError("expected seven daemon-write samples")

    last = dict.fromkeys(COUNTERS, 0)
    results = [_daemon_sample(sample, last, workload, workload)
               for workload, sample in zip(DAEMON_WORKLOADS, samples)]
    trials = observation.get("hubTrials")
    results.extend(verify_hub_growth(trials, last))
    verify_worker_timings(samples, trials)
    return results


def verify_heap_copies(row, label, *, pairs, device):
    """Validate the lengths and order of completed heap copies."""
    payload_bytes = _natural(row, "payloadMiB", label) * 1024**2
    published_bytes = _natural(row, "imageBytes", label)
    if published_bytes < payload_bytes:
        raise ValueError(f"{label}: heap image is smaller than its retained payload")

    copies = 2 * pairs
    for field in ("heapCopies", "heapHashes"):
        actual = _natural(row, field, label)
        if actual != copies:
            raise ValueError(f"{label}: expected {field}={copies}, got {actual}")
    samples = row.get("heapCopySamples")
    if not isinstance(samples, list) or len(samples) != copies:
        raise ValueError(f"{label}: expected {copies} heap copy samples")

    phases = ("wake", "snapshot") if device else ("snapshot", "wake")
    for index, (sample, phase) in enumerate(zip(samples, phases * pairs), 1):
        window = f"{label} heap copy sample {index}"
        if not isinstance(sample, dict) or sample.keys() != {"phase", "bytes"}:
            raise ValueError(f"{window}: expected a record with phase and bytes")
        if sample["phase"] != phase:
            raise ValueError(f"{window}: expected phase {phase}")
        length = sample["bytes"]
        if not isinstance(length, str) or not re.fullmatch(r"0|[1-9][0-9]*", length):
            raise ValueError(f"{window}: expected bytes as a decimal string")
        byte_count = int(length)
        if byte_count < payload_bytes:
            raise ValueError(f"{window}: copy is smaller than its retained payload")
        if phase == "snapshot":
            published_bytes = byte_count
        elif byte_count != published_bytes:
            raise ValueError(f"{window}: wake must copy the published heap length ({published_bytes})")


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
        cycles = 5 if workload in ACTIVE else 0
        dirty = workload in DIRTY
        legacy = mode == "legacy"
        count = cycles or 1
        verify_heap_copies(row, label, pairs=cycles if legacy else 0, device=True)
        starts = 2 * cycles if legacy else cycles
        requests = cycles if legacy or dirty else 0
        for field, wanted in (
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
