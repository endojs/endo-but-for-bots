"""Classify a passive supervisor window without attributing writes to workers."""

from datetime import datetime, timezone
import json
import re
import sys

from device_writes import SECTOR_BYTES, timing_delta


ENGINE = ("wake", "delivery", "snapshot")
DEVICE = re.compile(r"[0-9]+:[0-9]+")


def decimal(value, label):
    if not isinstance(value, str) or not re.fullmatch(r"0|[1-9][0-9]*", value):
        raise ValueError(f"invalid {label}")
    return int(value)


def difference(start, end, label):
    delta = decimal(end, label) - decimal(start, label)
    if delta < 0:
        raise ValueError(f"{label} decreased")
    return delta


def identity_of(sample):
    identity = sample["identity"]
    for key in ("bootId", "startTicks", "cgroup", "cgroupInode", "listener", "device", "revision"):
        if not isinstance(identity.get(key), str) or not identity[key].strip():
            raise ValueError(f"missing {key}")
    decimal(identity["startTicks"], "start ticks")
    decimal(identity["cgroupInode"], "cgroup inode")
    if (type(identity.get("pid")) is not int or identity["pid"] <= 0
            or not identity["cgroup"].startswith("/") or identity["cgroup"] == "/"
            or not DEVICE.fullmatch(identity["device"])):
        raise ValueError("invalid supervisor PID or volume")
    if datetime.fromisoformat(sample["at"].replace("Z", "+00:00")).tzinfo != timezone.utc:
        raise ValueError("expected UTC sample time")
    return identity


def workers_by_id(status):
    rows = {}
    for row in status["workers"]:
        key = row["workerId"]
        if not isinstance(key, str) or not re.fullmatch(r"[0-9a-f]{32}", key) or key in rows:
            raise ValueError("missing or duplicate full worker ID")
        if (type(row["awake"]) is not bool or type(row["journalLength"]) is not int
                or row["journalLength"] < 0 or type(row.get("pending", False)) is not bool):
            raise ValueError("invalid worker status")
        if "timings" in row:
            timing_delta(None, row["timings"], key)
        rows[key] = row
    return rows


def classify_workers(start, end, engine):
    """Only stable, reconciled endpoints can support a settled classification."""
    before, after = workers_by_id(start), workers_by_id(end)
    if before.keys() != after.keys():
        return "roster-changed", {}
    if not before or any("timings" not in row or "pending" not in row
                         for group in (before, after) for row in group.values()):
        return "aggregate-only", {}

    changes = {}
    totals = dict.fromkeys(ENGINE, 0)
    activities = set()
    unsettled = False
    for key, old in before.items():
        new = after[key]
        counts = timing_delta(old["timings"], new["timings"], key)
        starts = counts["coldStart"] + counts["restore"]
        deliveries = counts["init"] + counts["replay"] + counts["live"]
        snapshots = counts["checkpoint"] + counts["sleepSnapshot"]
        totals["wake"] += starts
        totals["delivery"] += deliveries
        totals["snapshot"] += snapshots
        journal_changed = old["journalLength"] != new["journalLength"]
        busy = old["pending"] or new["pending"]
        if not (busy or any(counts.values()) or old["awake"] != new["awake"] or journal_changed):
            continue
        changes[key] = {
            "awake": [old["awake"], new["awake"]],
            "pending": [old["pending"], new["pending"]],
            "journalLength": [old["journalLength"], new["journalLength"]],
            "attempts": counts,
        }
        if (busy or counts["sleepSnapshot"] > counts["sleep"]
                or (journal_changed and not deliveries)
                or new["journalLength"] < old["journalLength"]):
            unsettled = True
        if starts:
            activities.add("starts")
        if counts["checkpoint"]:
            activities.add("cadence")
        if deliveries and not starts:
            if not old["awake"] or counts["init"] or counts["replay"]:
                unsettled = True
            activities.add("resident-deliveries")
        if counts["sleep"]:
            activities.add("sleep-snapshot" if counts["sleepSnapshot"] else "clean-sleep")
        if not starts:
            slept = old["awake"] and not new["awake"]
            if counts["sleep"] != int(slept) or (not old["awake"] and new["awake"]):
                unsettled = True
    if unsettled or totals != engine:
        return "unsettled", changes
    if not activities:
        return "quiet", changes
    if len(activities) == 1:
        return activities.pop(), changes
    return "mixed", changes


def compare_window(window):
    """Recompute counts from the two raw service observations, in device order."""
    duration = window["durationMs"]
    if type(duration) is not int or duration <= 0:
        raise ValueError("invalid requested duration")
    return _compare_counters(window["before"], window["after"], duration)


def _compare_counters(first, last, duration):
    identity = identity_of(first)
    if identity != identity_of(last):
        raise ValueError("supervisor generation or storage identity changed")
    elapsed = difference(first["monotonicNs"], last["monotonicNs"], "monotonic clock")
    if elapsed < duration * 1_000_000:
        raise ValueError("short observation window")
    devices = first["serviceBytes"]
    if (not devices or devices.keys() != last["serviceBytes"].keys()
            or not all(DEVICE.fullmatch(device) for device in devices)):
        raise ValueError("missing or changed service devices")
    writes = {dev: str(difference(devices[dev], last["serviceBytes"][dev], dev))
              for dev in sorted(devices)}
    sectors = difference(first["sectors"], last["sectors"], "volume sectors")
    start, end = first["status"], last["status"]
    timing_delta(None, start["timings"], "engine", ENGINE)
    engine = timing_delta(start["timings"], end["timings"], "engine", ENGINE)
    activity, changes = classify_workers(start, end, engine)
    return {
        "activity": activity, "elapsedNs": str(elapsed), "revision": identity["revision"],
        "attempts": engine, "workerChanges": changes,
        "serviceWriteBytes": writes,
        "volume": {"device": identity["device"], "writtenBytes": str(sectors * SECTOR_BYTES)},
    }


def compare_series(windows, *, tracing=False):
    """Verify one guest lifetime and keep gaps out of measured window totals."""
    durations = [1000, 2000, 30000, 30000] if tracing else [1000, 20000, 20000, 20000]
    if not isinstance(windows, list) or [w["durationMs"] for w in windows] != durations:
        raise ValueError(f"expected a short control and sample durations {durations} ms")
    results = [compare_window(window) for window in windows]
    if results[0]["activity"] != "quiet":
        raise ValueError(f"service fixture had {results[0]['activity']} activity during control")
    gaps = [_compare_counters(left["after"], right["before"], 0)
            for left, right in zip(windows, windows[1:])]
    if any(result["activity"] in ("aggregate-only", "roster-changed") for result in results + gaps):
        raise ValueError("guest changed workers or lost transport telemetry")
    sleep = [i for i in range(1, 4) if results[i]["activity"] == "sleep-snapshot"]
    quiet = [i for i in range(1, 4) if results[i]["activity"] == "quiet"]
    return {"windows": results, "gaps": gaps, "comparisonAvailable": bool(sleep and quiet)}


if __name__ == "__main__":
    try:
        print(json.dumps(compare_window(json.load(sys.stdin)), indent=2))
    except (ValueError, KeyError, TypeError, AttributeError) as error:
        sys.exit(f"Invalid service observation: {error}")
