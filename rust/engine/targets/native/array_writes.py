"""Validate paired guest disk-write samples for the real peer's array checkpoints."""

from base64 import b64decode, b64encode
from hashlib import sha256
import json
from re import fullmatch

from array_results import CASES, ENTRIES, ROW_BYTES, meter, require
from device_writes import COUNTERS, _block_totals, _natural, _sample_deltas


WORKLOADS = {**CASES, "shifted": CASES["alternating"]}
# Growing or shrinking the preceding row by one indexed slot moves its tail by
# a four-byte index and a twenty-byte slot record.
SHIFT_BYTES = 24
PARITY = (
    "cut", "outboundBase", "meterHex", "arrayBytes", "arraySha256",
    "retainedOwner", "retainedOffset", "retainedSha256",
)


def _object(value, label):
    require(isinstance(value, dict), f"{label}: expected an object")
    return value


def _hex(record, field, digits, label):
    value = record.get(field)
    require(isinstance(value, str) and fullmatch(rf"[0-9a-f]{{{digits}}}", value),
            f"{label}: invalid {field}")
    return value


def _frame(frame, label):
    frame = _object(frame, label)
    encoded = frame.get("b64")
    require(isinstance(encoded, str), f"{label}: missing frame bytes")
    try:
        raw = b64decode(encoded, validate=True)
    except ValueError as error:
        raise ValueError(f"{label}: invalid frame bytes") from error
    require(raw and b64encode(raw).decode("ascii") == encoded, f"{label}: invalid frame bytes")
    return raw


def _limits(limits, label):
    limits = _object(limits, f"{label} execution limits")
    budgets = ("crankBudget", "bootstrapBudget")
    numeric = {"slotCeiling": 0xffff_ffff, "chunkCeiling": 0xffff_ffff,
               "requestTimeoutMs": 0x7fff_ffff}
    require(set(limits) == set(budgets) | numeric.keys(), f"{label}: missing or unknown limits")
    for field in budgets:
        budget = limits[field]
        require(isinstance(budget, str) and fullmatch(r"[1-9][0-9]{0,19}", budget)
                and int(budget) <= 0xffff_ffff_ffff_ffff, f"{label}: invalid {field}")
    for field, maximum in numeric.items():
        require(0 < _natural(limits, field, label) <= maximum, f"{label}: invalid {field}")
    return limits


def _checkpoint(state, label):
    state = _object(state, label)
    _hex(state, "ref", 64, label)
    _hex(state, "token", 32, label)
    _natural(state, "cut", label)
    _natural(state, "outboundBase", label)
    for field in ("arraySha256", "retainedSha256"):
        _hex(state, field, 64, label)
    _natural(state, "retainedOwner", label)
    offset = _natural(state, "retainedOffset", label)
    array_bytes = _natural(state, "arrayBytes", label)
    require(4 <= offset <= array_bytes - ROW_BYTES, f"{label}: missing retained row")
    raw_meter = state.get("meterHex")
    require(isinstance(raw_meter, str) and fullmatch(r"(?:[0-9a-f]{2})+", raw_meter),
            f"{label}: invalid meterHex")
    return meter(state)


def _verify_reserve(state, capacity, label):
    require("reserveBytes" in state, f"{label}: missing array reserve observation")
    if capacity is None:
        require(state["reserveBytes"] is None, f"{label}: baseline array has a reserve column")
        return
    reserve = _natural(state, "reserveBytes", label)
    require(2048 <= reserve <= 6144 and state["arrayBytes"] + reserve == capacity,
            f"{label}: unexpected array reserve or record length")


def _sum_windows(windows):
    return {field: sum(window[field] for window in windows)
            for field in ("bytesWritten", "writesCompleted", "flushesCompleted",
                          "elapsedMs", "walBytes")}


def _verify_workload(case, counts, last, label, *, reserved):
    seed = case.get("seed")
    index, identity = _checkpoint(seed, f"{label} seed")
    capacity = seed["arrayBytes"] + 4096 if reserved else None
    _verify_reserve(seed, capacity, f"{label} seed")
    cycles = case.get("cycles")
    require(isinstance(cycles, list) and len(cycles) == len(counts),
            f"{label}: expected {len(counts)} deliveries")
    recovered = _object(case.get("recovered"), f"{label} recovered state")
    require(_natural(recovered, "counter", label) == len(counts)
            and _natural(recovered, "retainedEntries", label) == ENTRIES,
            f"{label}: wrong recovered state")

    previous = seed
    tokens = {seed["token"]}
    results = []
    for step, (cycle, count) in enumerate(zip(cycles, counts), 1):
        window = f"{label} delivery {step}"
        cycle = _object(cycle, window)
        for field in ("workerStarts", "deliveryAttempts"):
            require(_natural(cycle, field, window) == 1, f"{window}: expected one {field}")
        require(_natural(cycle, "expectedFrames", window) == count,
                f"{window}: unexpected frame count")
        inbound = _object(cycle.get("inbound"), f"{window} input")
        require(inbound.get("t") == "f", f"{window}: expected a frame input")
        _frame(inbound, f"{window} input")
        live = _object(cycle.get("live"), f"{window} live delivery")
        outbound = live.get("outbound")
        require(isinstance(outbound, list) and len(outbound) == count,
                f"{window}: wrong outbound frame count")
        payloads = set()
        for position, frame in enumerate(outbound, previous["outboundBase"] + 1):
            payloads.add(_frame(frame, f"{window} output"))
            require(_natural(frame, "sequenceNumber", window) == position,
                    f"{window}: noncontiguous frame sequence")
        require(len(payloads) == count, f"{window}: duplicate outbound frame bytes")

        saved = cycle.get("checkpoint")
        new_index, new_identity = _checkpoint(saved, f"{window} checkpoint")
        _verify_reserve(saved, capacity, window)
        require(saved["ref"] == seed["ref"] and saved["cut"] == previous["cut"] + 1
                and saved["outboundBase"] == previous["outboundBase"] + count
                and saved["token"] not in tokens,
                f"{window}: incorrect checkpoint position or token")
        tokens.add(saved["token"])
        require(new_identity == identity and new_index > index, f"{window}: meter did not advance")
        require(all(saved[field] == seed[field] for field in ("retainedOwner", "retainedSha256")),
                f"{window}: retained row changed")
        offset_delta = saved["retainedOffset"] - previous["retainedOffset"]
        expected_shift = 0
        if case["name"] == "shifted":
            expected_shift = SHIFT_BYTES if step % 2 else -SHIFT_BYTES
        require(offset_delta == expected_shift,
                f"{window}: expected retained row offset delta {expected_shift}, got {offset_delta}")
        array_delta = saved["arrayBytes"] - previous["arrayBytes"]
        if step > 1 and counts[step - 2] != count:
            require((array_delta > 0 if count else array_delta < 0)
                    and saved["arraySha256"] != previous["arraySha256"],
                    f"{window}: array payload did not change with the batch size")
        wal = _natural(saved, "walBytes", window)
        require(wal > 0, f"{window}: missing WAL length before close")
        deltas, elapsed = _sample_deltas(cycle.get("sample"), last, window, dirty=True)
        results.append({
            "frames": count, "arraySizeDelta": array_delta, "retainedOffsetDelta": offset_delta,
            "reserveBytes": saved["reserveBytes"], "walBytes": wal,
            **_block_totals(deltas, elapsed),
        })
        previous, index = saved, new_index

    return {
        "cycles": results, "first": _sum_windows(results[:1]),
        "remaining": _sum_windows(results[1:]), "total": _sum_windows(results),
    }


def _verify_run(report, role, worker_digest, bundles):
    report = _object(report, role)
    require(report.get("workerSha256") == worker_digest and report.get("bootSha256") == bundles,
            f"{role}: worker or bundle identity does not match staged artifacts")
    require(_natural(report, "retainedEntries", role) == ENTRIES, f"{role}: wrong retained size")
    _limits(report.get("limits"), role)
    # Match the profile pinned by acquireIronhorseRuntime. It names the worker
    # and bootstrap files, while execution limits are validated separately.
    identity = {
        "format": 2, "hostProtocol": "sequenced-hub-outbox-incremental-v2",
        "worker": worker_digest, "bootstrap": bundles,
    }
    profile = sha256(json.dumps(identity, separators=(",", ":")).encode()).hexdigest()
    last = dict.fromkeys(COUNTERS, 0)
    control = _object(report.get("control"), f"{role} control")
    deltas, elapsed = _sample_deltas(control, last, f"{role} control")
    workloads = report.get("workloads")
    require(isinstance(workloads, list) and len(workloads) == len(WORKLOADS),
            f"{role}: missing or duplicate array workload")
    results = {}
    for case, (name, counts) in zip(workloads, WORKLOADS.items()):
        label = f"{role} {name}"
        case = _object(case, label)
        require(case.get("name") == name, f"{label}: unexpected array workload or order")
        require(case.get("workerProfile") == profile, f"{label}: wrong runtime profile")
        results[name] = _verify_workload(case, counts, last, label, reserved=role == "reserved")
    return {"control": _block_totals(deltas, elapsed), "workloads": results}


def verify_array_writes(observations, digests):
    """Validate both boots and derive gross totals for their matched workloads."""
    observations = _object(observations, "array-write observations")
    require(set(observations) == {"baseline", "reserved"}, "expected baseline and reserved boots")
    digests = _object(digests, "staged artifact digests")
    baseline = _hex(digests, "baseline_worker", 64, "staged artifacts")
    reserved = _hex(digests, "worker", 64, "staged artifacts")
    require(baseline != reserved, "expected distinct baseline and reserved workers")
    bundles = [_hex(digests, name, 64, "staged artifacts") for name in ("boot", "peer")]
    checks = {role: _verify_run(observations[role], role, worker, bundles)
              for role, worker in (("baseline", baseline), ("reserved", reserved))}

    before, after = observations["baseline"], observations["reserved"]
    require(before["limits"] == after["limits"], "execution limits differ between builds")
    for base, current in zip(before["workloads"], after["workloads"]):
        name = base["name"]
        require(all(base["seed"][key] == current["seed"][key] for key in PARITY),
                f"{name}: seed states differ between builds")
        for step, (old, new) in enumerate(zip(base["cycles"], current["cycles"]), 1):
            label = f"{name} delivery {step}"
            require(old["inbound"] == new["inbound"] and old["live"] == new["live"],
                    f"{label}: input or outbound frames differ between builds")
            require(all(old["checkpoint"][key] == new["checkpoint"][key] for key in PARITY),
                    f"{label}: saved checkpoints differ between builds")
    return checks


def array_write_regressions(checks):
    """Keep valid measurements reportable even when aligned alternating writes rise."""
    before, after = (checks[role]["workloads"]["alternating"]["total"]["bytesWritten"]
                     for role in ("baseline", "reserved"))
    if after >= before:
        return [f"aligned alternating: reserved worker wrote {after} bytes,"
                f" expected less than baseline's {before}"]
    return []
