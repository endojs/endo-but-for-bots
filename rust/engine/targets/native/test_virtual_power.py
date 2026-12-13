"""Exercise the external controller without requiring QEMU in normal CI."""

from argparse import Namespace
from io import StringIO
import json
from pathlib import Path
from shutil import copyfile
import signal
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, call, patch

from power_oracle import PUBLICATION_CUTS
from virtual_power import boot, main, run


STACK = "IH-STACK linux node /dev/vda /state ext4 rw,relatime,data=ordered 0 0 write back"
BEFORE = 'IH-POWER {"event":"before"}'
READY = 'IH-POWER {"event":"ready"}'
DONE = 'IH-POWER {"event":"done"}'
WAL = 'IH-POWER {"event":"cut","phase":"wal-after-sync"}'
FLUSH_TAG = "0123456789abcdef"
FLUSH_STAGES = ["IH-FLUSH ready", "IH-FLUSH entering"]
PENDING = 'IH-PENDING {"tag":"' + FLUSH_TAG + '"}'


class ControllerTest(unittest.TestCase):
    def simulate(self, lines, *, exit_code=-signal.SIGKILL, previous=None,
                 action="wal-after-sync", suite="ordinary", guest_args=None, inspect_page=None):
        args = Namespace(accel="tcg", kernel="kernel", timeout=1, suite=suite)
        report = {"boots": []}
        if previous:
            report["stack"] = previous
        with patch("virtual_power.sys.stderr"), patch("virtual_power.subprocess.Popen") as popen, \
                patch("virtual_power.serial_lines", return_value=iter(lines)):
            guest = popen.return_value.__enter__.return_value
            guest.wait.return_value = exit_code
            guest.poll.return_value = exit_code
            boot(args, Path("system"), Path("state"), action, report, inspect_page=inspect_page)
            guest.kill.assert_called_once()
            command = popen.call_args.args[0]
            params = command[command.index("-append") + 1]
            self.assertEqual(params.split(" -- ", 1)[1], guest_args or action)
        return report["boots"]

    def test_exact_guest_cut(self):
        self.assertEqual(self.simulate([STACK, BEFORE, WAL]),
                         [{"action": "wal-after-sync", "termination": "SIGKILL"}])

    def simulate_flush(self, lines, *, action="wal-inflight", failure=None,
                       wait_error=None, release_error=None):
        args = Namespace(accel="tcg", kernel="kernel", timeout=1, suite="flush")
        report = {"boots": []}
        records = None
        with (
            patch("virtual_power.sys.stderr"),
            patch("virtual_power.subprocess.Popen") as popen,
            patch("virtual_power.serial_lines", return_value=iter(lines)),
            patch("virtual_power.secrets.token_hex", return_value=FLUSH_TAG),
            patch("flush_gate.FlushGate") as make_gate,
        ):
            guest = popen.return_value.__enter__.return_value
            guest.poll.return_value = None
            guest.wait.return_value = -signal.SIGKILL
            guest.kill.side_effect = lambda: setattr(guest.poll, "return_value", -signal.SIGKILL)
            gate = make_gate.return_value
            gate.wait_held.side_effect = wait_error
            gate.release.side_effect = release_error
            sequence = Mock()
            sequence.attach_mock(gate.arm, "arm")
            sequence.attach_mock(gate.wait_held, "wait_held")
            sequence.attach_mock(gate.release, "release")
            sequence.attach_mock(gate.close, "close")
            sequence.attach_mock(guest.stdin.write, "send")
            sequence.attach_mock(guest.stdin.flush, "flush")
            sequence.attach_mock(guest.kill, "kill")
            sequence.attach_mock(guest.wait, "wait")
            if failure is None:
                records = boot(args, Path("system"), Path("state.raw"), action, report)
            else:
                with self.assertRaisesRegex(*failure):
                    boot(args, Path("system"), Path("state.raw"), action, report)
                self.assertEqual(report["boots"], [])
        make_gate.assert_called_once_with(Path("state.qmp"), FLUSH_TAG, 1)
        self.assertEqual(popen.call_args.kwargs["stdin"], subprocess.PIPE)
        command = popen.call_args.args[0]
        self.assertIn("-qmp", command)
        self.assertIn("virtio-blk-pci,drive=state,addr=0x1,id=state-device", command)
        self.assertTrue(command[command.index("-append") + 1].endswith(f" -- {action}"))
        self.assertEqual(sequence.mock_calls[-3:], [call.kill(), call.wait(timeout=10), call.close()])
        return records, report, sequence.mock_calls

    def test_wal_flush_held_and_released_boots_have_distinct_handshakes(self):
        for action in ("wal-inflight", "wal-released"):
            with self.subTest(action=action):
                cut = WAL.replace("wal-after-sync", action)
                records, report, sequence = self.simulate_flush(
                    [STACK, BEFORE, *FLUSH_STAGES, PENDING, cut], action=action,
                )
                expected = [
                    call.arm(), call.send(f"GO {FLUSH_TAG}\n".encode("ascii")), call.flush(),
                    call.wait_held(), call.send(f"HELD {FLUSH_TAG}\n".encode("ascii")), call.flush(),
                ]
                events = ["ready", "armed", "go", "held", "pending"]
                if action == "wal-released":
                    expected.extend((call.release(), call.send(f"RESUME {FLUSH_TAG}\n".encode("ascii")),
                                     call.flush()))
                    events.append("released")
                self.assertEqual(sequence[:-3], expected)
                self.assertEqual(records, {
                    "before": {"event": "before"},
                    "pending": {"tag": FLUSH_TAG},
                    "cut": {"event": "cut", "phase": action},
                    "gate": {"tag": FLUSH_TAG, "events": [*events, "cut", "killed"]},
                })
                self.assertEqual(report["boots"], [{"action": action, "termination": "SIGKILL"}])

    def test_malformed_flush_handshakes_do_not_release_or_record_a_boot(self):
        cut = WAL.replace("wal-after-sync", "wal-inflight")
        for lines, message in (
            ([STACK, FLUSH_STAGES[0]], "unexpected flush handshake"),
            ([STACK, BEFORE, FLUSH_STAGES[1]], "unexpected sync entry"),
            ([STACK, BEFORE, FLUSH_STAGES[0], PENDING], "unexpected pending flush"),
            ([STACK, BEFORE, *FLUSH_STAGES, PENDING.replace(FLUSH_TAG, "wrong")], "flush tag mismatch"),
            ([STACK, BEFORE, *FLUSH_STAGES, PENDING, PENDING], "unexpected pending flush"),
            ([STACK, BEFORE, *FLUSH_STAGES, cut], "missing pending flush witness"),
            ([STACK, BEFORE, *FLUSH_STAGES, PENDING, WAL], "unexpected cut"),
            ([STACK.replace("write back", "write through"), BEFORE, *FLUSH_STAGES, PENDING, cut],
             "invalid state disk"),
        ):
            with self.subTest(message=message):
                _, _, sequence = self.simulate_flush(lines, failure=(ValueError, message))
                self.assertNotIn(call.release(), sequence)

    def test_gate_timeout_and_release_failure_kill_before_closing(self):
        lines = [STACK, BEFORE, *FLUSH_STAGES, PENDING]
        _, _, sequence = self.simulate_flush(
            lines, action="wal-released", wait_error=TimeoutError("gate timed out"),
            failure=(TimeoutError, "gate timed out"),
        )
        self.assertNotIn(call.send(f"HELD {FLUSH_TAG}\n".encode("ascii")), sequence)
        self.assertNotIn(call.release(), sequence)
        _, _, sequence = self.simulate_flush(
            lines, action="wal-released", release_error=RuntimeError("release failed"),
            failure=(RuntimeError, "release failed"),
        )
        self.assertIn(call.release(), sequence)
        self.assertNotIn(call.send(f"RESUME {FLUSH_TAG}\n".encode("ascii")), sequence)

    def test_writeback_flag_only_reaches_delayed_cuts_and_heap_reads(self):
        append = "failed-destination-append"
        sync = "effect-recovery-sync"
        for action, events in (
            ("first-seed", [DONE, "IH-CLOSED"]),
            ("first-rename", [BEFORE, WAL.replace("wal-after-sync", "first-rename")]),
            ("read", [BEFORE, READY, DONE, "IH-CLOSED"]),
            ("effect-seed", [DONE, "IH-CLOSED"]),
            ("effect-control", [BEFORE, READY, DONE, "IH-CLOSED"]),
            (append, [BEFORE, WAL.replace("wal-after-sync", append)]),
            (sync, [BEFORE, WAL.replace("wal-after-sync", sync)]),
            ("effect-read", [BEFORE, READY, DONE, "IH-CLOSED"]),
        ):
            with self.subTest(action=action):
                self.simulate([STACK, *events], action=action)
                guest_args = (f"{action} writeback"
                              if action in ("first-rename", append, "read") else action)
                self.simulate([STACK, *events], action=action, suite="writeback",
                              guest_args=guest_args)

    def test_short_append_waits_only_at_the_short_write_cuts(self):
        for action in ("effect-no-newline", "effect-partial", "effect-repair-rename"):
            with self.subTest(action=action):
                cut = WAL.replace("wal-after-sync", action)
                expected = f"{action} writeback" if action != "effect-repair-rename" else action
                boots = self.simulate([STACK, BEFORE, cut], action=action,
                                      suite="short-append", guest_args=expected)
                self.assertEqual(boots, [{"action": action, "termination": "SIGKILL"}])
                self.simulate([STACK, BEFORE, cut], action=action, suite="ordinary")
                with self.assertRaisesRegex(ValueError, "unexpected cut"):
                    wrong = WAL.replace("wal-after-sync", "effect-recovery-sync")
                    self.simulate([STACK, BEFORE, wrong], action=action, suite="short-append")
                with self.assertRaisesRegex(RuntimeError, "unexpected shutdown"):
                    self.simulate([STACK, BEFORE, "IH-CLOSED"], action=action,
                                  suite="short-append")
        for action, events in (
            ("effect-seed", [DONE]),
            ("effect-control", [BEFORE, READY, DONE]),
            ("effect-read", [BEFORE, READY, DONE]),
        ):
            with self.subTest(action=action):
                self.simulate([STACK, *events, "IH-CLOSED"], action=action, suite="short-append")

    def test_delayed_repair_waits_at_both_and_only_both_cuts(self):
        suite = "repair-writeback"
        for action in ("effect-no-newline", "effect-partial", "effect-repair-rename"):
            with self.subTest(action=action):
                cut = WAL.replace("wal-after-sync", action)
                boots = self.simulate([STACK, BEFORE, cut], action=action, suite=suite,
                                      guest_args=f"{action} writeback")
                self.assertEqual(boots, [{"action": action, "termination": "SIGKILL"}])
        for action, events in (
            ("effect-seed", [DONE]),
            ("effect-control", [BEFORE, READY, DONE]),
            ("effect-read", [BEFORE, READY, DONE]),
        ):
            with self.subTest(action=action):
                self.simulate([STACK, *events, "IH-CLOSED"], action=action, suite=suite)

    def test_publication_cuts_require_the_requested_boundary(self):
        for phase in PUBLICATION_CUTS:
            with self.subTest(phase=phase):
                cut = WAL.replace("wal-after-sync", phase)
                self.assertEqual(self.simulate([STACK, BEFORE, cut], action=phase, suite="publication"),
                                 [{"action": phase, "termination": "SIGKILL"}])
                with self.assertRaisesRegex(ValueError, "unexpected cut"):
                    self.simulate([STACK, BEFORE, WAL], action=phase, suite="publication")

    def test_publication_restarts_use_each_interrupted_disk(self):
        with TemporaryDirectory() as directory:
            scratch = Path(directory)
            kernel = scratch / "input-kernel"
            kernel.touch()
            args = Namespace(suite="publication", accel="tcg", kernel=kernel)

            def observe(_args, _system, disk, action, _report):
                if action == "first-seed":
                    disk.write_text("unpublished")
                elif action in PUBLICATION_CUTS:
                    self.assertEqual(disk.read_text(), "unpublished")
                    disk.write_text(action)
                else:
                    self.assertEqual(action, "read")
                return {"disk": disk.read_text(), "action": action}

            with (
                patch("virtual_power.system_image", return_value=scratch / "system"),
                patch("virtual_power.platform.platform", return_value="host"),
                patch("virtual_power.subprocess.check_output", return_value="QEMU\n"),
                patch("virtual_power.digest", side_effect=lambda path: path.name),
                patch("virtual_power.image") as create,
                patch("virtual_power.boot", side_effect=observe) as guest,
                patch("power_oracle.verify_publication_power", side_effect=ValueError("bad header")),
            ):
                report = run(args, scratch)
            create.assert_called_once_with(scratch / "private-seed.raw", 512)
            self.assertEqual(guest.call_count, 1 + 3 * len(PUBLICATION_CUTS))
            self.assertEqual(report["invalid"], "bad header")
            self.assertEqual(report["checks"], {})
            self.assertEqual(report["sha256"]["probe"], "publication-power.c")
            for phase in PUBLICATION_CUTS:
                trial = report["observations"][phase]
                self.assertEqual(trial["seed"]["disk"], "unpublished")
                self.assertEqual(trial["interrupted"], {"disk": phase, "action": phase})
                for key in ("recovered", "repeated"):
                    self.assertEqual(trial[key], {"disk": phase, "action": "read"})

    def test_partial_fold_passes_only_page_geometry_to_remount(self):
        phase = "published-partial-fold"
        cut = WAL.replace("wal-after-sync", phase)
        self.simulate([STACK, BEFORE, cut], action=phase, suite="partial-fold")
        with self.assertRaisesRegex(ValueError, "unexpected cut"):
            self.simulate([STACK, BEFORE, cut.replace(phase, "published-fold")],
                          action=phase, suite="partial-fold")
        lines = [STACK, BEFORE, READY, DONE, "IH-CLOSED"]
        self.simulate(lines, action="read", suite="partial-fold",
                      guest_args="read partial-page 8192 4096", inspect_page=(8192, 4096))
        for page in ((1, 4096), (-512, 512), (0, 0), (0, 1536), (False, 4096),
                     (0, "4096"), (512 << 20, 4096)):
            with self.subTest(page=page), self.assertRaisesRegex(ValueError, "remount page"):
                self.simulate(lines, action="read", suite="partial-fold", inspect_page=page)

    def test_published_fold_requires_its_own_cut(self):
        action = "published-fold"
        cut = WAL.replace("wal-after-sync", action)
        self.assertEqual(self.simulate([STACK, BEFORE, cut], action=action),
                         [{"action": action, "termination": "SIGKILL"}])
        for other in ("first-fold", "wal-after-sync", "snapshot"):
            with self.subTest(other=other), self.assertRaisesRegex(ValueError, "unexpected cut"):
                self.simulate([STACK, BEFORE, cut.replace(action, other)], action=action)

    def test_missing_or_unrelated_cut(self):
        for lines in (
            [STACK, BEFORE, "IH-CLOSED"],
            [STACK, BEFORE, "IH-ERROR"],
            [STACK, BEFORE, WAL.replace("after", "before")],
            [STACK, BEFORE, BEFORE, WAL],
            [STACK, WAL],
            [BEFORE, WAL],
            [STACK.replace("vda", "vdb"), BEFORE, WAL],
        ):
            with self.subTest(lines=lines), self.assertRaises((ValueError, RuntimeError)):
                self.simulate(lines)

    def test_unexpected_guest_exit(self):
        for code in (0, 1, -signal.SIGTERM):
            with self.subTest(code=code), self.assertRaisesRegex(RuntimeError, "did not die"):
                self.simulate([STACK, BEFORE, WAL], exit_code=code)

    def test_changed_guest_stack(self):
        with self.assertRaisesRegex(ValueError, "guest configuration"):
            self.simulate([STACK, BEFORE, WAL], previous="different kernel")

    def test_write_sample_requires_matching_guest_and_volume(self):
        mount = STACK.replace("relatime", "noatime")
        row = 'IH-WRITES {"mode":"legacy","payloadMiB":16,"workload":"clean"}'
        action = "writes-legacy-16"
        boots = self.simulate([mount, row, "IH-CLOSED"], action=action)
        self.assertEqual(boots, [{"action": action, "termination": "unmounted"}])
        for lines in (
            [STACK, row, "IH-CLOSED"],
            [mount, row.replace("legacy", "incremental"), "IH-CLOSED"],
            [mount, row.replace("16", "100"), "IH-CLOSED"],
            [mount, "IH-CLOSED"],
            [mount, WAL],
        ):
            with self.subTest(lines=lines), self.assertRaises(ValueError):
                self.simulate(lines, action=action)

    def test_daemon_measurement_is_one_report_on_the_quiet_volume(self):
        mount = STACK.replace("relatime", "noatime")
        observation = 'IH-DAEMON {"samples":[]}'
        action = "daemon-writes"
        self.assertEqual(self.simulate([mount, observation, "IH-CLOSED"], action=action),
                         [{"action": action, "termination": "unmounted"}])
        for lines in ([STACK, observation], [mount], [mount, observation, observation],
                      [mount, BEFORE], [mount, WAL]):
            with self.subTest(lines=lines), self.assertRaises(ValueError):
                self.simulate([*lines, "IH-CLOSED"], action=action)
        with self.assertRaisesRegex(ValueError, "unexpected daemon"):
            self.simulate([mount, observation, "IH-CLOSED"], action="writes-legacy-16")

    def test_status_probe_requires_one_observation_and_unmount(self):
        mount = STACK.replace("relatime", "noatime")
        name = "status-writes"
        event = 'IH-STATUS {"samples":[]}'
        self.assertEqual(
            self.simulate([mount, event, "IH-CLOSED"], action=name, suite=name),
            [{"action": name, "termination": "unmounted"}],
        )
        for invalid in ([], [event, event], ["IH-STATUS []"], ["IH-SERVICE {}"]):
            with self.subTest(events=invalid), self.assertRaises(ValueError):
                self.simulate([mount, *invalid, "IH-CLOSED"], action=name, suite=name)
        with self.assertRaisesRegex(ValueError, "unexpected status"):
            self.simulate([mount, event, "IH-CLOSED"], action="service", suite="service")

    def test_service_measurement_requires_four_json_objects_and_clean_unmount(self):
        mount = STACK.replace("relatime", "noatime")
        observations = [f'IH-SERVICE {{"window":{index}}}' for index in range(4)]
        self.assertEqual(
            self.simulate([mount, *observations, "IH-CLOSED"], action="service", suite="service"),
            [{"action": "service", "termination": "unmounted"}],
        )
        for lines, message in (
            ([mount, "IH-CLOSED"], "expected 4 service observations"),
            ([mount, *observations[:-1], "IH-CLOSED"], "expected 4 service observations"),
            ([mount, *observations, observations[-1], "IH-CLOSED"], "unexpected extra service"),
            ([mount, "IH-SERVICE []", "IH-CLOSED"], "must be an object"),
            ([mount, *observations, BEFORE, "IH-CLOSED"], "unexpected interruption event"),
        ):
            with self.subTest(lines=lines), self.assertRaisesRegex(ValueError, message):
                self.simulate(lines, action="service", suite="service")
        with self.assertRaisesRegex(RuntimeError, "guest error"):
            self.simulate([mount, *observations, "IH-ERROR"], action="service", suite="service")

    def test_service_suite_preserves_ordered_observations_on_comparison_failure(self):
        self.check_service_failure("service", "service_window.compare_series")

    def test_size_trial_preserves_observations_on_comparison_failure(self):
        self.check_service_failure("service-size", "service_sizes.verify_sizes")

    def check_service_failure(self, suite, checker):
        with TemporaryDirectory() as directory:
            scratch = Path(directory)
            input_kernel = scratch / "input-kernel"
            input_kernel.touch()
            args = Namespace(suite=suite, accel="tcg", kernel=input_kernel)
            system = scratch / "system.raw"
            disk = scratch / f"{suite}.raw"
            observations = [{"window": index} for index in range(4)]
            with (
                patch("virtual_power.system_image", return_value=system),
                patch("virtual_power.platform.platform", return_value="host"),
                patch("virtual_power.subprocess.check_output", return_value="QEMU\n"),
                patch("virtual_power.digest", side_effect=lambda path: path.name),
                patch("virtual_power.image") as format_disk,
                patch("virtual_power.boot", return_value={"observations": observations}) as start,
                patch(checker,
                      side_effect=ValueError("service window identity changed")) as compare,
            ):
                report = run(args, scratch)
            format_disk.assert_called_once_with(disk, 512)
            self.assertEqual(start.call_args.args[1:4], (system, disk, suite))
            compare.assert_called_once_with(observations)
            self.assertIs(report["observations"], observations)
            self.assertEqual(report["invalid"], "service window identity changed")
            self.assertEqual(report["sha256"]["cli"], "thix.js")
            self.assertEqual(report["sha256"]["sampler"], "sample-ironhorse-service.mjs")
            if suite == "service-size":
                self.assertEqual(report["sha256"]["size_checker"], "service_sizes.py")
                self.assertEqual(report["sha256"]["engine"], "ironhorse-engine.js")

    def test_workspace_captures_straddle_edit_and_verify_restore(self):
        mount = STACK.replace("relatime", "noatime")
        action = "workspace-arrays"
        a, b, c, d = [f'IH-SERVICE {{"window":{i}}}' for i in range(4)]
        capture = 'IH-WORKSPACE {"rows":[]}'
        restored = 'IH-INVENTORY 42'
        events = [a, capture, b, c, capture, d, restored]
        self.assertEqual(
            self.simulate([mount, *events, "IH-CLOSED"], action=action, suite=action),
            [{"action": action, "termination": "unmounted"}],
        )
        for invalid in (
            [a, b, c, d], [a, b, capture, c, capture, d, restored],
            [a, capture, capture, b, c, d, restored], [a, capture, b, c, d, restored],
            [a, "IH-WORKSPACE []", b, c, capture, d, restored],
            [a, capture, b, c, capture, restored, d],
            events[:-1], [*events[:-1], "IH-INVENTORY 43"], [*events, restored],
        ):
            with self.subTest(events=invalid), self.assertRaises(ValueError):
                self.simulate([mount, *invalid, "IH-CLOSED"], action=action, suite=action)
        with self.assertRaisesRegex(ValueError, "unexpected workspace"):
            self.simulate([mount, *events, "IH-CLOSED"], action="service-size", suite="service-size")

    def test_workspace_checks_retain_inputs_on_failure(self):
        with TemporaryDirectory() as directory:
            scratch = Path(directory)
            kernel = scratch / "input-kernel"
            kernel.touch()
            args = Namespace(suite="workspace-arrays", accel="tcg", kernel=kernel)
            observations = [{"window": i} for i in range(4)]
            captures = [{"rows": []}, {"rows": []}]
            raw = {"observations": observations, "captures": captures, "restored": 42}
            compare = Mock(side_effect=ValueError("workspace changed"))
            with (
                patch("virtual_power.system_image", return_value=scratch / "system.raw"),
                patch("virtual_power.platform.platform", return_value="host"),
                patch("virtual_power.subprocess.check_output", return_value="QEMU\n"),
                patch("virtual_power.digest", side_effect=lambda path: path.name),
                patch("virtual_power.image"),
                patch("virtual_power.boot", return_value=raw),
                patch.dict("sys.modules", {"workspace_arrays": Mock(verify_arrays=compare)}),
            ):
                report = run(args, scratch)
            compare.assert_called_once_with(observations, captures)
            for key, value in raw.items():
                self.assertEqual(report[key], value)
            self.assertEqual(report["invalid"], "workspace changed")
            self.assertEqual(report["sha256"]["workspace_reader"], "workspace-arrays.mjs")
            self.assertEqual(report["sha256"]["workspace_checker"], "workspace_arrays.py")

    def test_file_trace_requires_the_four_service_windows_and_clean_unmount(self):
        mount = STACK.replace("relatime", "noatime")
        action = "service-files"
        observations = [f'IH-SERVICE {{"window":{index}}}' for index in range(4)]
        trace = 'IH-FILES {"trace":[]}'
        self.assertEqual(
            self.simulate([mount, *observations, trace, "IH-CLOSED"], action=action, suite=action),
            [{"action": action, "termination": "unmounted"}],
        )
        for lines, message in (
            ([mount, *observations, "IH-CLOSED"], "expected.*files"),
            ([mount, trace, *observations, "IH-CLOSED"], "unexpected file trace"),
            ([mount, *observations, trace, trace, "IH-CLOSED"], "unexpected file trace"),
            ([mount, *observations, "IH-FILES []", "IH-CLOSED"], "file trace must be an object"),
        ):
            with self.subTest(lines=lines), self.assertRaisesRegex(ValueError, message):
                self.simulate(lines, action=action, suite=action)
        with self.assertRaisesRegex(ValueError, "unexpected file trace"):
            self.simulate([mount, *observations, trace, "IH-CLOSED"],
                          action="service", suite="service")

    def test_file_trace_suite_hashes_inputs_and_keeps_raw_records_on_rejection(self):
        for failure in (None, ValueError("trace lost events")):
            with self.subTest(failure=failure), TemporaryDirectory() as directory:
                scratch = Path(directory)
                input_kernel = scratch / "input-kernel"
                input_kernel.touch()
                args = Namespace(suite="service-files", accel="tcg", kernel=input_kernel)
                system = scratch / "system.raw"
                disk = scratch / "service-files.raw"
                observations = [{"window": index} for index in range(4)]
                files = {"trace": []}
                records = {"observations": observations, "files": files}
                checks = {"fileActivity": "verified"}
                verify = Mock(return_value=checks, side_effect=failure)
                with (
                    patch("virtual_power.system_image", return_value=system),
                    patch("virtual_power.platform.platform", return_value="host"),
                    patch("virtual_power.subprocess.check_output", return_value="QEMU\n"),
                    patch("virtual_power.digest", side_effect=lambda path: path.name),
                    patch("virtual_power.image") as format_disk,
                    patch("virtual_power.boot", return_value=records) as start,
                    patch.dict("sys.modules", {"service_files": Mock(verify_files=verify)}),
                ):
                    report = run(args, scratch)
                format_disk.assert_called_once_with(disk, 512)
                self.assertEqual(start.call_args.args[1:4], (system, disk, "service-files"))
                verify.assert_called_once_with(observations, files)
                self.assertIs(report["observations"], observations)
                self.assertIs(report["files"], files)
                self.assertEqual(report["sha256"]["workspaces"], "workspaces.js")
                self.assertEqual(report["sha256"]["inventory"], "observable-map.js")
                self.assertEqual(report["sha256"]["file_trace"], "service-files.mjs")
                self.assertEqual(report["sha256"]["file_checker"], "service_files.py")
                self.assertEqual(report["sha256"]["oracle"], "service_window.py")
                if failure is None:
                    self.assertEqual(report["checks"], checks)
                    self.assertNotIn("invalid", report)
                else:
                    self.assertEqual(report["checks"], {})
                    self.assertEqual(report["invalid"], str(failure))

    def test_array_measurement_requires_one_report_and_clean_unmount(self):
        mount = STACK.replace("relatime", "noatime")
        observation = 'IH-ARRAYS {"workloads":[]}'
        for action in ("arrays-baseline", "arrays-reserved"):
            with self.subTest(action=action):
                self.assertEqual(
                    self.simulate([mount, observation, "IH-CLOSED"], action=action),
                    [{"action": action, "termination": "unmounted"}],
                )
        for lines in (
            [mount],
            [mount, observation, observation],
            [mount, BEFORE, observation],
            [STACK, observation],
            [mount.replace("write back", "write through"), observation],
        ):
            with self.subTest(lines=lines), self.assertRaises(ValueError):
                self.simulate([*lines, "IH-CLOSED"], action="arrays-baseline")
        with self.assertRaisesRegex(RuntimeError, "guest error"):
            self.simulate([mount, observation, "IH-ERROR"], action="arrays-reserved")
        with self.assertRaisesRegex(RuntimeError, "missing guest boundary"):
            self.simulate([mount, observation], action="arrays-reserved")
        with self.assertRaisesRegex(ValueError, "unexpected array measurement"):
            self.simulate([mount, observation, "IH-CLOSED"], action="daemon-writes")

    def test_array_pair_keeps_failed_comparison_and_uses_fresh_volumes(self):
        with TemporaryDirectory() as directory:
            scratch = Path(directory)
            input_kernel = scratch / "input-kernel"
            input_kernel.touch()
            args = Namespace(suite="arrays", accel="tcg", kernel=input_kernel)
            system = scratch / "system.raw"
            baseline = {"workerSha256": "baseline"}
            reserved = {"workerSha256": "reserved"}
            observations = [{"observation": baseline}, {"observation": reserved}]
            with (
                patch("virtual_power.system_image", return_value=system) as stage,
                patch("virtual_power.platform.platform", return_value="host"),
                patch("virtual_power.subprocess.check_output", return_value="QEMU\n"),
                patch("virtual_power.digest", side_effect=lambda path: path.name),
                patch("virtual_power.image") as format_disk,
                patch("virtual_power.boot", side_effect=observations) as boot_guest,
                patch(
                    "array_writes.verify_array_writes", side_effect=ValueError("bad comparison")
                ) as verify,
            ):
                report = run(args, scratch)
            stage.assert_called_once()
            disks = [scratch / "arrays-baseline.raw", scratch / "arrays-reserved.raw"]
            self.assertEqual(format_disk.call_args_list, [call(disk, 2048) for disk in disks])
            self.assertEqual(
                [request.args[1:4] for request in boot_guest.call_args_list],
                [(system, disk, disk.stem) for disk in disks],
            )
            self.assertEqual(report["observations"], {"baseline": baseline, "reserved": reserved})
            self.assertEqual(report["sha256"]["baseline_worker"], "baseline-worker")
            self.assertEqual(report["sha256"]["worker"], "worker")
            self.assertEqual(report["invalid"], "bad comparison")
            verify.assert_called_once_with(report["observations"], report["sha256"])

    def test_writeback_uses_fresh_volumes_and_keeps_unverified_observations(self):
        for failure in (None, ValueError("survivor missing")):
            with self.subTest(failure=failure), TemporaryDirectory() as directory:
                scratch = Path(directory)
                input_kernel = scratch / "input-kernel"
                input_kernel.touch()
                args = Namespace(suite="writeback", accel="tcg", kernel=input_kernel)
                system = scratch / "system.raw"
                first_disk = scratch / "first-rename.raw"
                effects_disk = scratch / "effects.raw"
                control_disk = scratch / "control.raw"
                schedule = [
                    (first_disk, "first-seed"),
                    (first_disk, "first-rename"),
                    (first_disk, "read"),
                    (first_disk, "read"),
                    (effects_disk, "effect-seed"),
                    (control_disk, "effect-control"),
                    (effects_disk, "failed-destination-append"),
                    (effects_disk, "effect-recovery-sync"),
                    (effects_disk, "effect-read"),
                    (effects_disk, "effect-read"),
                ]
                records = [{"record": index} for index in range(len(schedule))]
                checks = {"first-rename": {"expected": "verified"}}
                with (
                    patch("virtual_power.system_image", return_value=system),
                    patch("virtual_power.platform.platform", return_value="host"),
                    patch("virtual_power.subprocess.check_output", return_value="QEMU\n"),
                    patch("virtual_power.digest", side_effect=lambda path: path.name),
                    patch("virtual_power.image", side_effect=lambda disk, _: disk.touch()) as format_disk,
                    patch("virtual_power.shutil.copyfile", wraps=copyfile) as copy,
                    patch("virtual_power.boot", side_effect=records) as boot_guest,
                    patch("power_oracle.verify_writeback", return_value=checks, side_effect=failure) as verify,
                ):
                    report = run(args, scratch)
                self.assertEqual(format_disk.call_args_list, [call(first_disk, 512), call(effects_disk, 512)])
                self.assertEqual(copy.call_args_list, [call(input_kernel, scratch / "kernel"),
                                                       call(effects_disk, control_disk)])
                self.assertEqual(
                    [request.args[1:4] for request in boot_guest.call_args_list],
                    [(system, disk, action) for disk, action in schedule],
                )
                observations = {
                    "first-rename": dict(zip(("seed", "interrupted", "recovered", "repeated"), records[:4])),
                    "failed-destination-append": dict(zip(
                        ("seed", "control", "interrupted", "sync", "recovered", "repeated"), records[4:]
                    )),
                }
                self.assertEqual(report["observations"], observations)
                verify.assert_called_once_with(observations)
                if failure is None:
                    self.assertEqual(report["checks"], checks)
                    self.assertNotIn("invalid", report)
                else:
                    self.assertEqual(report["checks"], {})
                    self.assertEqual(report["invalid"], str(failure))

    def test_short_append_clones_one_seed_and_preserves_rejected_observations(self):
        for suite, checker in (("short-append", "verify_short_appends"),
                               ("repair-writeback", "verify_repair_writeback")):
            for failure in (None, ValueError("unexpected repaired journal")):
                with self.subTest(suite=suite, failure=failure), TemporaryDirectory() as directory:
                    self.check_short_append_schedule(suite, checker, failure, Path(directory))

    def check_short_append_schedule(self, suite, checker, failure, scratch):
        input_kernel = scratch / "input-kernel"
        input_kernel.touch()
        args = Namespace(suite=suite, accel="tcg", kernel=input_kernel)
        system = scratch / "system.raw"
        seed_disk = scratch / "effects.raw"
        control_disk = scratch / "control.raw"
        variants = ("effect-no-newline", "effect-partial")
        schedule = [(seed_disk, "effect-seed"), (control_disk, "effect-control")]
        for variant in variants:
            volume = scratch / f"{variant}.raw"
            schedule.extend((volume, action) for action in (
                variant, "effect-repair-rename", "effect-read", "effect-read",
            ))
        records = [{"record": index} for index in range(len(schedule))]
        remaining = iter(records)

        def observe(_args, _system, disk, action, _report):
            if action == "effect-seed":
                disk.write_text("closed seed")
            elif action in ("effect-control", *variants):
                self.assertEqual(disk.read_text(), "closed seed")
                disk.write_text(action)
            return next(remaining)

        checks = {variant: {"expected": "verified"} for variant in variants}
        with (
            patch("virtual_power.system_image", return_value=system),
            patch("virtual_power.platform.platform", return_value="host"),
            patch("virtual_power.subprocess.check_output", return_value="QEMU\n"),
            patch("virtual_power.digest", side_effect=lambda path: path.name),
            patch("virtual_power.image") as format_disk,
            patch("virtual_power.boot", side_effect=observe) as boot_guest,
            patch(f"power_oracle.{checker}", return_value=checks,
                  side_effect=failure) as verify,
        ):
            report = run(args, scratch)
        format_disk.assert_called_once_with(seed_disk, 512)
        self.assertEqual(seed_disk.read_text(), "closed seed")
        self.assertEqual(
            [request.args[1:4] for request in boot_guest.call_args_list],
            [(system, disk, action) for disk, action in schedule],
        )
        observations = report["observations"]
        self.assertEqual(list(observations), list(variants))
        for variant, start in zip(variants, (2, 6)):
            values = observations[variant]
            self.assertIs(values["seed"], records[0])
            self.assertIs(values["control"], records[1])
            self.assertEqual(values, {
                "seed": records[0], "control": records[1],
                "interrupted": records[start], "sync": records[start + 1],
                "recovered": records[start + 2], "repeated": records[start + 3],
            })
        verify.assert_called_once_with(observations)
        if failure is None:
            self.assertEqual(report["checks"], checks)
            self.assertNotIn("invalid", report)
        else:
            self.assertEqual(report["checks"], {})
            self.assertEqual(report["invalid"], str(failure))

    def test_flush_recovery_schedule_reuses_the_closed_seed_independently(self):
        with TemporaryDirectory() as directory:
            scratch = Path(directory)
            input_kernel = scratch / "input-kernel"
            input_kernel.touch()
            args = Namespace(suite="flush", accel="tcg", kernel=input_kernel)
            system = scratch / "system.raw"
            seed_disk = scratch / "flush-seed.raw"
            phases = ("wal-released", "wal-inflight")
            schedule = [(system, seed_disk, "seed")]
            for phase in phases:
                disk = scratch / f"{phase}.raw"
                schedule.extend((system, disk, action) for action in (
                    phase, "checkpoint-recovery", "read", "read",
                ))
            records = [{"boot": index} for index in range(len(schedule))]
            remaining = iter(records)

            def observe(_args, _system, disk, action, _report):
                if action == "seed":
                    disk.write_text("closed seed")
                elif action in phases:
                    self.assertEqual(disk.read_text(), "closed seed")
                    disk.write_text(action)
                return next(remaining)

            with (
                patch("virtual_power.system_image", return_value=system),
                patch("virtual_power.platform.platform", return_value="host"),
                patch("virtual_power.subprocess.check_output", return_value="QEMU\n"),
                patch("virtual_power.digest", side_effect=lambda path: path.name),
                patch("virtual_power.image") as format_disk,
                patch("virtual_power.boot", side_effect=observe) as boot_guest,
                patch("power_oracle.verify_flushes", side_effect=ValueError("wrong WAL")) as verify,
            ):
                report = run(args, scratch)
            format_disk.assert_called_once_with(seed_disk, 512)
            self.assertEqual(seed_disk.read_text(), "closed seed")
            self.assertEqual([request.args[1:4] for request in boot_guest.call_args_list], schedule)
            observations = report["observations"]
            self.assertEqual(list(observations), list(phases))
            for phase, start in zip(phases, (1, 5)):
                self.assertIs(observations[phase]["seed"], records[0])
                self.assertEqual(observations[phase], {
                    "seed": records[0], "interrupted": records[start],
                    "resolved": records[start + 1], "recovered": records[start + 2],
                    "repeated": records[start + 3],
                })
            verify.assert_called_once_with(observations)
            self.assertEqual(report["checks"], {})
            self.assertEqual(report["invalid"], "wrong WAL")

    def test_baseline_arguments_are_suite_specific(self):
        argv = ["virtual_power.py", "--kernel", "unused", "--rootfs", "unused",
                "--worker", "unused", "--accel", "tcg"]
        for arguments, diagnostic in (
            (["--suite", "arrays"], "--suite arrays requires --baseline-worker"),
            (["--suite", "service", "--baseline-workspaces", "unused"],
             "--baseline-workspaces requires --suite service-files"),
            (["--baseline-worker", "unused"], "--baseline-worker requires --suite arrays"),
        ):
            with self.subTest(arguments=arguments), patch("sys.argv", argv + arguments), \
                    patch("sys.stderr", new_callable=StringIO) as output:
                with self.assertRaises(SystemExit) as error:
                    main()
                self.assertEqual(error.exception.code, 2)
                self.assertIn(diagnostic, output.getvalue())

    def test_failed_comparison_preserves_observations(self):
        argv = ["virtual_power.py", "--kernel", "unused", "--rootfs", "unused",
                "--worker", "unused", "--accel", "tcg", "--suite"]
        for suite, report in (
            ("writes", {"samples": [{"payloadMiB": 16}], "invalid": "bad sample"}),
            ("writes", {"samples": [{"payloadMiB": 16}], "regressions": ["more writes"]}),
            ("writeback", {"observations": {"first-rename": {"seed": {}}},
                           "invalid": "survivor missing"}),
            ("short-append", {"observations": {"effect-partial": {"seed": {}}},
                              "invalid": "unexpected repaired journal"}),
            ("flush", {"observations": {"wal-inflight": {"seed": {}}}, "invalid": "wrong WAL"}),
            ("service-files", {"observations": [], "files": {}, "invalid": "lost trace events"}),
        ):
            with self.subTest(report=report), patch("sys.argv", [*argv, suite]), \
                    patch("virtual_power.run", return_value=report), \
                    patch("sys.stdout", new_callable=StringIO) as output:
                with self.assertRaises(SystemExit) as error:
                    main()
                self.assertTrue(error.exception.code)
                self.assertEqual(json.loads(output.getvalue()), report)
