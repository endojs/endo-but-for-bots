"""Challenge raw block counts and paired real-peer checkpoint evidence."""

from base64 import b64encode
from hashlib import sha256
import json
import unittest

from array_writes import verify_array_writes, array_write_regressions


DIGESTS = {
    "baseline_worker": "01" * 32, "worker": "02" * 32,
    "boot": "03" * 32, "peer": "04" * 32,
}


def observation(worker, written, *, control_sectors):
    boot = [DIGESTS["boot"], DIGESTS["peer"]]
    profile = sha256(json.dumps({
        "format": 2, "hostProtocol": "sequenced-hub-outbox-incremental-v2",
        "worker": worker, "bootstrap": boot,
    }, separators=(",", ":")).encode()).hexdigest()
    sectors = writes = flushes = 8

    def sample(delta):
        nonlocal sectors, writes, flushes
        record = {
            "sectorsBefore": sectors,
            "sectorsAfter": sectors + delta,
            "writesBefore": writes,
            "writesAfter": writes + 1,
            "flushesBefore": flushes,
            "flushesAfter": flushes + 1,
            "elapsedMs": 12.5,
        }
        sectors += delta + 8
        writes += 2
        flushes += 2
        return record

    def state(step, outbound, count, shift):
        delta = count * 24 + shift
        return {
            "ref": worker,
            "token": f"{int(worker[:2], 16):02x}{step:030x}",
            "cut": 2 + step,
            "outboundBase": outbound,
            "meterHex": f"{step + 10:016x}" + "00" * 16 + "0000000161" + "ab" * 32,
            "arrayBytes": 2_450_000 + delta,
            "reserveBytes": 4096 + 48 - delta if worker == DIGESTS["worker"] else None,
            "arraySha256": sha256(f"{step}:{count}:{shift}".encode()).hexdigest(),
            "retainedOwner": 550,
            "retainedOffset": 48_000 + shift,
            "retainedSha256": "cd" * 32,
        }

    control = sample(control_sectors)
    workloads = []
    for name, counts in (
        ("empty", [0, 0, 0, 0]),
        ("populated", [3, 3, 3, 3]),
        ("alternating", [0, 3, 0, 3]),
        ("shifted", [0, 3, 0, 3]),
    ):
        outbound = 4
        cycles = []
        for step, count in enumerate(counts, 1):
            frames = [{
                "b64": b64encode(f"{step}:{index}".encode()).decode(),
                "sequenceNumber": outbound + index,
            } for index in range(1, count + 1)]
            outbound += count
            shift = 24 if name == "shifted" and step % 2 else 0
            saved = state(step, outbound, count, shift)
            saved["walBytes"] = written * 1024
            cycles.append({
                "expectedFrames": count, "workerStarts": 1, "deliveryAttempts": 1,
                "inbound": {"t": "f", "b64": "YQ=="},
                "live": {"outbound": frames},
                "checkpoint": saved,
                "sample": sample(written),
            })
        workloads.append({
            "name": name, "workerProfile": profile, "seed": state(0, 4, 2, 0),
            "cycles": cycles, "recovered": {"counter": 4, "retainedEntries": 100_000},
        })
    return {
        "workerSha256": worker, "bootSha256": boot, "retainedEntries": 100_000,
        "limits": {
            "crankBudget": "100000000", "bootstrapBudget": "1000000000",
            "slotCeiling": 1_000_000, "chunkCeiling": 268_435_456, "requestTimeoutMs": 60_000,
        },
        "control": control, "workloads": workloads,
    }


def observations(reserved_sectors=8):
    return {
        "baseline": observation(DIGESTS["baseline_worker"], 64, control_sectors=2),
        "reserved": observation(DIGESTS["worker"], reserved_sectors, control_sectors=5),
    }


def workload(rows, name="alternating", role="reserved"):
    return next(case for case in rows[role]["workloads"] if case["name"] == name)


class ArrayWritesTest(unittest.TestCase):
    def test_rejects_restarts_and_retries_even_if_the_last_attempt_succeeds(self):
        for field in ("workerStarts", "deliveryAttempts"):
            with self.subTest(field=field):
                rows = observations()
                workload(rows)["cycles"][2][field] = 2
                with self.assertRaisesRegex(ValueError, field):
                    verify_array_writes(rows, DIGESTS)

    def test_reports_first_later_and_negative_results(self):
        for sectors in (8, 64, 128):
            with self.subTest(sectors=sectors):
                results = verify_array_writes(observations(sectors), DIGESTS)
                reserved = results["reserved"]
                self.assertEqual(reserved["control"]["bytesWritten"], 5 * 512)
                self.assertEqual(results["baseline"]["control"]["bytesWritten"], 2 * 512)
                aligned = reserved["workloads"]["alternating"]
                self.assertEqual(aligned["first"], {
                    "bytesWritten": sectors * 512, "writesCompleted": 1, "flushesCompleted": 1,
                    "elapsedMs": 12.5, "walBytes": sectors * 1024,
                })
                self.assertEqual(aligned["remaining"]["bytesWritten"], 3 * sectors * 512)
                self.assertEqual(aligned["total"]["bytesWritten"], 4 * sectors * 512)
                self.assertEqual(aligned["total"]["walBytes"], 4 * sectors * 1024)
                self.assertEqual([step["retainedOffsetDelta"] for step in aligned["cycles"]],
                                 [0, 0, 0, 0])
                shifted = reserved["workloads"]["shifted"]
                self.assertEqual([step["retainedOffsetDelta"] for step in shifted["cycles"]],
                                 [24, -24, 24, -24])
                regressions = array_write_regressions(results)
                self.assertEqual(len(regressions), int(sectors >= 64))
                if regressions:
                    self.assertIn(str(4 * sectors * 512), regressions[0])

    def test_performance_gate_is_limited_to_aligned_alternating(self):
        results = verify_array_writes(observations(), DIGESTS)
        before = results["baseline"]["workloads"]
        after = results["reserved"]["workloads"]
        for name in ("empty", "populated", "shifted"):
            after[name]["total"]["bytesWritten"] = 2 * before[name]["total"]["bytesWritten"]
        self.assertEqual(array_write_regressions(results), [])

    def test_checks_both_runs_independently(self):
        for role in ("baseline", "reserved"):
            with self.subTest(role=role):
                rows = observations()
                cycle = workload(rows, role=role)["cycles"][0]
                cycle["sample"]["sectorsAfter"] = cycle["sample"]["sectorsBefore"]
                with self.assertRaisesRegex(ValueError, f"{role} .*dirty checkpoint"):
                    verify_array_writes(rows, DIGESTS)

    def test_compares_matching_staged_runtime_and_execution_limits(self):
        limits = observations()["reserved"]["limits"]
        for field, value, message in (
            ("workerSha256", DIGESTS["baseline_worker"], "staged artifacts"),
            ("bootSha256", [DIGESTS["peer"], DIGESTS["boot"]], "staged artifacts"),
            ("limits", {"crankBudget": "100000000"}, "missing or unknown limits"),
            ("limits", {**limits, "crankBudget": "-1"}, "invalid crankBudget"),
            ("limits", {**limits, "slotCeiling": True}, "invalid slotCeiling"),
            ("limits", {**limits, "crankBudget": "99999999"}, "limits differ"),
        ):
            with self.subTest(field=field, message=message):
                rows = observations()
                rows["reserved"][field] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify_array_writes(rows, DIGESTS)
        rows = observations()
        workload(rows)["workerProfile"] = workload(rows, role="baseline")["workerProfile"]
        with self.assertRaisesRegex(ValueError, "runtime profile"):
            verify_array_writes(rows, DIGESTS)
        with self.assertRaisesRegex(ValueError, "distinct"):
            verify_array_writes(rows, {**DIGESTS, "baseline_worker": DIGESTS["worker"]})

    def test_requires_ordered_workloads_and_recovery(self):
        for field, value, message in (
            ("name", "empty", "unexpected array workload or order"),
            ("cycles", [], "expected 4 deliveries"),
            ("recovered", {"counter": 4, "retainedEntries": 99999}, "wrong recovered state"),
        ):
            with self.subTest(field=field):
                rows = observations()
                workload(rows)[field] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify_array_writes(rows, DIGESTS)

    def test_proves_actual_row_location_independent_of_section_size(self):
        for name, offset in (("alternating", 24), ("shifted", -24)):
            with self.subTest(name=name):
                rows = observations()
                workload(rows, name)["cycles"][0]["checkpoint"]["retainedOffset"] += offset
                with self.assertRaisesRegex(ValueError, "retained row offset delta"):
                    verify_array_writes(rows, DIGESTS)

    def test_retained_row_blocks_owner_and_digest_changes(self):
        for field, value in (("retainedOwner", 600), ("retainedSha256", "ab" * 32)):
            with self.subTest(field=field):
                rows = observations()
                workload(rows)["cycles"][1]["checkpoint"][field] = value
                with self.assertRaisesRegex(ValueError, "retained row changed"):
                    verify_array_writes(rows, DIGESTS)

    def test_checks_physical_reserve_layout(self):
        for role, at_seed, reserve in (
            ("baseline", False, 4096), ("reserved", True, 4097), ("reserved", False, 4096),
            ("reserved", False, 0), ("reserved", False, None),
        ):
            with self.subTest(role=role, at_seed=at_seed, reserve=reserve):
                rows = observations()
                case = workload(rows, role=role)
                state = case["seed"] if at_seed else case["cycles"][0]["checkpoint"]
                state["reserveBytes"] = reserve
                with self.assertRaisesRegex(ValueError, "reserve"):
                    verify_array_writes(rows, DIGESTS)
        rows = observations()
        del workload(rows, role="baseline")["seed"]["reserveBytes"]
        with self.assertRaisesRegex(ValueError, "missing array reserve"):
            verify_array_writes(rows, DIGESTS)

    def test_checks_checkpoint_positions_and_wal(self):
        for field, value, message in (
            ("token", workload(observations())["seed"]["token"], "position or token"),
            ("cut", 0, "position or token"),
            ("outboundBase", 0, "position or token"),
            ("ref", DIGESTS["baseline_worker"], "position or token"),
            ("meterHex", "00", "incomplete saved meter"),
            ("walBytes", 0, "missing WAL"),
        ):
            with self.subTest(field=field):
                rows = observations()
                workload(rows)["cycles"][0]["checkpoint"][field] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify_array_writes(rows, DIGESTS)

    def test_compares_complete_meter_and_canonical_array_payloads(self):
        for field in ("meterHex", "arraySha256"):
            with self.subTest(field=field):
                rows = observations()
                state = workload(rows)["cycles"][0]["checkpoint"]
                if field == "meterHex":
                    # Change the saved counter while preserving the index and table identity.
                    raw = bytearray.fromhex(state[field])
                    raw[23] = 1
                    state[field] = raw.hex()
                else:
                    state[field] = "58" * 32
                with self.assertRaisesRegex(ValueError, "saved checkpoints differ"):
                    verify_array_writes(rows, DIGESTS)

    def test_validates_and_compares_raw_numbered_frames(self):
        for field, value, message in (
            ("sequenceNumber", 89, "noncontiguous frame sequence"),
            ("b64", "x!", "invalid frame bytes"),
            ("b64", "ZA==", "outbound frames differ"),
        ):
            with self.subTest(field=field, value=value):
                rows = observations()
                workload(rows)["cycles"][1]["live"]["outbound"][0][field] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify_array_writes(rows, DIGESTS)

    def test_checks_control_and_counter_continuity_across_windows(self):
        rows = observations()
        rows["reserved"]["control"]["elapsedMs"] = float("inf")
        with self.assertRaisesRegex(ValueError, "control: invalid elapsedMs"):
            verify_array_writes(rows, DIGESTS)
        rows = observations()
        first = workload(rows, "empty")["cycles"][0]["sample"]
        first["sectorsBefore"] = rows["reserved"]["control"]["sectorsBefore"]
        with self.assertRaisesRegex(ValueError, "sectors counter regressed"):
            verify_array_writes(rows, DIGESTS)
        rows = observations()
        sample = workload(rows)["cycles"][1]["sample"]
        sample["writesAfter"] = sample["writesBefore"]
        with self.assertRaisesRegex(ValueError, "inconsistent write sectors"):
            verify_array_writes(rows, DIGESTS)
