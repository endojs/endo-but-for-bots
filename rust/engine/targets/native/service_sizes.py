"""Verify the isolated one-request trial against raw passive observations."""

from service_window import _compare_counters, compare_window, workers_by_id


def verify_sizes(windows):
    """Require quiet controls around a single restore, delivery and idle sleep."""
    if [w["durationMs"] for w in windows] != [1000, 8000, 40000, 1000]:
        raise ValueError("expected control, wake, idle sleep and final control")
    results = [compare_window(w) for w in windows]
    gaps = [_compare_counters(left["after"], right["before"], 0)
            for left, right in zip(windows, windows[1:])]
    if any(gap["activity"] != "quiet" for gap in gaps):
        raise ValueError("worker activity between size observations")
    if [r["activity"] for r in results] != ["quiet", "starts", "sleep-snapshot", "quiet"]:
        raise ValueError("expected only a wake and an idle snapshot between quiet controls")
    _, wake, sleep, _ = results
    if (len(wake["workerChanges"]) != 1 or wake["workerChanges"].keys() != sleep["workerChanges"].keys()
            or wake["attempts"] != {"wake": 1, "delivery": 1, "snapshot": 0}
            or sleep["attempts"] != {"wake": 0, "delivery": 0, "snapshot": 1}):
        raise ValueError("expected one worker, one delivery and one snapshot")
    key, = wake["workerChanges"]
    start, end = wake["workerChanges"][key]["journalLength"]
    restore = wake.get("workerHeapTimings", {}).get(key, {}).get("restore")
    slept = sleep.get("workerHeapTimings", {}).get(key, {}).get("sleep")
    if (not restore or not slept or "sleepSnapshot" not in slept
            or end != start + 1 or restore["replay"]["count"] != 1):
        raise ValueError("missing restore, journal replay or sleep timing against heap size")

    # Every other worker remains asleep. Its published size is a control.
    sizes = {}
    for i, window in enumerate(windows):
        for edge in ("before", "after"):
            for worker, row in workers_by_id(window[edge]["status"]).items():
                if worker == key:
                    if (i, edge) in ((1, "after"), (2, "before")):
                        if not row["awake"]:
                            raise ValueError("expected the restored workspace to be awake")
                        continue
                    expected = restore["heapBytes"] if i <= 1 else slept["heapBytes"]
                else:
                    expected = sizes.setdefault(worker, row.get("heapBytes"))
                if not expected or row.get("heapBytes") != expected:
                    raise ValueError("missing or changed published size while asleep")
    return {"workerId": key, "windows": results, "gaps": gaps}
