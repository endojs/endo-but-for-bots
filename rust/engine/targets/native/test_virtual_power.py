"""Exercise the external controller without requiring QEMU in normal CI."""

from argparse import Namespace
from io import StringIO
import json
from pathlib import Path
from shutil import copyfile
import signal
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import call, patch

from virtual_power import boot, main, run


STACK = "IH-STACK linux node /dev/vda /state ext4 rw,relatime,data=ordered 0 0 write back"
BEFORE = 'IH-POWER {"event":"before"}'
READY = 'IH-POWER {"event":"ready"}'
DONE = 'IH-POWER {"event":"done"}'
WAL = 'IH-POWER {"event":"cut","phase":"wal-after-sync"}'


class ControllerTest(unittest.TestCase):
    def simulate(self, lines, *, exit_code=-signal.SIGKILL, previous=None,
                 action="wal-after-sync", suite="ordinary", guest_args=None):
        args = Namespace(accel="tcg", kernel="kernel", timeout=1, suite=suite)
        report = {"boots": []}
        if previous:
            report["stack"] = previous
        with patch("virtual_power.sys.stderr"), patch("virtual_power.subprocess.Popen") as popen, \
                patch("virtual_power.serial_lines", return_value=iter(lines)):
            guest = popen.return_value.__enter__.return_value
            guest.wait.return_value = exit_code
            guest.poll.return_value = exit_code
            boot(args, Path("system"), Path("state"), action, report)
            guest.kill.assert_called_once()
            command = popen.call_args.args[0]
            params = command[command.index("-append") + 1]
            self.assertEqual(params.split(" -- ", 1)[1], guest_args or action)
        return report["boots"]

    def test_exact_guest_cut(self):
        self.assertEqual(self.simulate([STACK, BEFORE, WAL]),
                         [{"action": "wal-after-sync", "termination": "SIGKILL"}])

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
        for failure in (None, ValueError("unexpected repaired journal")):
            with self.subTest(failure=failure), TemporaryDirectory() as directory:
                scratch = Path(directory)
                input_kernel = scratch / "input-kernel"
                input_kernel.touch()
                args = Namespace(suite="short-append", accel="tcg", kernel=input_kernel)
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
                    patch("power_oracle.verify_short_appends", return_value=checks,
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

    def test_baseline_worker_is_an_arrays_only_argument(self):
        argv = ["virtual_power.py", "--kernel", "unused", "--rootfs", "unused",
                "--worker", "unused", "--accel", "tcg"]
        for arguments, diagnostic in (
            (["--suite", "arrays"], "--suite arrays requires --baseline-worker"),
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
        ):
            with self.subTest(report=report), patch("sys.argv", [*argv, suite]), \
                    patch("virtual_power.run", return_value=report), \
                    patch("sys.stdout", new_callable=StringIO) as output:
                with self.assertRaises(SystemExit) as error:
                    main()
                self.assertTrue(error.exception.code)
                self.assertEqual(json.loads(output.getvalue()), report)
