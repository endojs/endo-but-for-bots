"""Reconcile control-socket requests, filesystem submissions and device traffic."""

from device_writes import COUNTERS, _block_totals, _natural, _sample_deltas


ORDER = ("control", "fresh", "shared", "shared", "fresh", "control")
ROUTING = ("hub", "sessions", "endpoint")
CATEGORIES = (*ROUTING, "journal", "meta", "tables", "other")


def _check_store(row, label):
    for category in CATEGORIES:
        counts = row.get(category)
        if not isinstance(counts, dict):
            raise ValueError(f"{label}: missing {category} submissions")
        writes = _natural(counts, "writes", label)
        size = _natural(counts, "bytes", label)
        if bool(size) != bool(writes):
            raise ValueError(f"{label}: inconsistent {category} submissions")
        if writes and (category not in ROUTING or label in ("control", "gap")):
            raise ValueError(f"{label}: unexpected {category} submissions")


def verify_status_writes(observation):
    """Compare both orders without using elapsed time or a byte saving as a gate."""
    if observation.get("nativeAdapter") is not True or _natural(observation, "workerCount", "status") != 5:
        raise ValueError("expected native control adapter and five sleeping workers")
    samples = observation["samples"]
    if not isinstance(samples, list) or len(samples) != len(ORDER):
        raise ValueError("expected controls around both trial orders")
    _check_store(observation["gap"], "gap")
    last = dict.fromkeys(COUNTERS, 0)
    metrics = [f"{category}{metric}" for category in ROUTING for metric in ("Writes", "Bytes")]
    metrics.extend(["bytesWritten", "writesCompleted", "flushesCompleted"])
    totals = {name: dict.fromkeys(metrics, 0) for name in ("control", "fresh", "shared")}
    trials = []
    for row, workload in zip(samples, ORDER):
        calls = 0 if workload == "control" else 4
        connections = 1 if workload == "shared" else calls
        if (row.get("workload") != workload or _natural(row, "calls", workload) != calls
                or _natural(row, "connections", workload) != connections):
            raise ValueError(f"expected {workload} with {calls} calls on {connections} connections")
        _check_store(row, workload)
        deltas, elapsed = _sample_deltas(row, last, workload)
        if elapsed < 1000:
            raise ValueError("expected the connection drain interval")
        result = {
            "workload": workload,
            **_block_totals(deltas, elapsed),
        }
        for category in ROUTING:
            result[f"{category}Writes"] = row[category]["writes"]
            result[f"{category}Bytes"] = row[category]["bytes"]
        trials.append(result)
        for field in metrics:
            totals[workload][field] += result[field]
    return {"trials": trials, "totals": totals,
            "freshMinusShared": {key: totals["fresh"][key] - totals["shared"][key] for key in metrics}}
