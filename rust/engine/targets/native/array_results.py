"""Check IH-RECOVERY-ARRAYS-1 for real peer, replay and resident observations."""

from base64 import b64decode
from re import fullmatch


# One command, four times. A populated batch has three ordered marker sends.
CASES = {"empty": [0] * 4, "populated": [3] * 4, "alternating": [0, 3, 0, 3]}
ENTRIES = 100_000
# The canonical ARRY encoding has a 12-byte header and 24 bytes per dense item.
ROW_BYTES = 12 + ENTRIES * 24


def require(condition, message):
    if not condition:
        raise ValueError(message)


def meter(state):
    raw = bytes.fromhex(state["meterHex"])
    size = int.from_bytes(raw[24:28], "big")
    require(size > 0 and len(raw) == 60 + size, "incomplete saved meter")
    return int.from_bytes(raw[:8], "big"), raw[24:]


def verify_arrays(report):
    """Validate raw evidence and derive per-cut comparisons without timing thresholds."""
    require(report["retainedEntries"] == ENTRIES, "wrong retained array size")
    require(sorted(case["name"] for case in report["workloads"]) == sorted(CASES),
            "missing or duplicate array workload")
    checks = []
    for case in report["workloads"]:
        name = case["name"]
        cycles = case["cycles"]
        require([c["expectedFrames"] for c in cycles] == CASES[name], f"{name}: wrong workload")
        require(case["recovered"]["counter"] == len(cycles) and
                case["recovered"]["retainedEntries"] == ENTRIES, f"{name}: wrong recovered state")
        previous = seed = case["seed"]
        index, identity = meter(seed)
        offset = seed["retainedOffset"]
        require(4 <= offset <= seed["arrayBytes"] - ROW_BYTES, f"{name}: missing retained row")
        tokens = {seed["token"]}
        for step, cycle in enumerate(cycles, 1):
            label = f"{name} delivery {step}"
            inbound = cycle["inbound"]
            require(inbound["t"] == "f" and b64decode(inbound["b64"], validate=True),
                    f"{label}: missing input")
            live = cycle["live"]["outbound"]
            replay = cycle["replay"]
            saved = replay["checkpoint"]
            resident = cycle["resident"]
            require(len(live) == cycle["expectedFrames"] and live == replay["outbound"],
                    f"{label}: missing or different replay frames")
            require([frame["sequenceNumber"] for frame in live] ==
                    list(range(previous["outboundBase"] + 1, previous["outboundBase"] + 1 + len(live))),
                    f"{label}: noncontiguous frame sequence")
            frames = [frame["b64"] for frame in live]
            require(all(b64decode(value, validate=True) for value in frames) and
                    frames == [frame["b64"] for frame in resident["outbound"]],
                    f"{label}: resident frame mismatch")
            require(saved["outboundBase"] == previous["outboundBase"] + len(live)
                    and saved["cut"] == previous["cut"] + 1
                    and fullmatch("[0-9a-f]{32}", saved["token"]) and saved["token"] not in tokens,
                    f"{label}: incorrect checkpoint position or token")
            tokens.add(saved["token"])
            current, table = meter(saved)
            require(table == identity and current > index and
                    saved["meterHex"] == resident["meterHex"], f"{label}: meter mismatch")
            index = current
            require(saved["arrayBytes"] == resident["arrayBytes"] and
                    saved["arraySha256"] == resident["arraySha256"], f"{label}: array mismatch")
            require(seed["retainedOwner"] == resident["retainedOwner"] and
                    seed["retainedSha256"] == resident["retainedSha256"] and
                    4 <= resident["retainedOffset"] <= saved["arrayBytes"] - ROW_BYTES,
                    f"{label}: retained row changed")
            changed = previous["arraySha256"] != saved["arraySha256"]
            require(resident["arrayUpdateBytes"] == (saved["arrayBytes"] if changed else 0),
                    f"{label}: incorrect array update")
            require(type(saved["walBytes"]) is int and saved["walBytes"] > 0,
                    f"{label}: missing WAL length")
            checks.append({
                "name": name, "delivery": step, "frames": len(frames),
                "arrayUpdateBytes": resident["arrayUpdateBytes"],
                "arraySizeDelta": saved["arrayBytes"] - previous["arrayBytes"],
                "retainedOffsetDelta": resident["retainedOffset"] - offset,
                "walBytes": saved["walBytes"],
            })
            previous = saved
            offset = resident["retainedOffset"]
    return checks
