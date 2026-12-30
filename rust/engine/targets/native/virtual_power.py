"""Exercise worker recovery and measure writes on an isolated Linux guest disk.

See virtual-power.md for the rootfs, kernel and ARM64 release worker prerequisites.
The host creates every writable image in a private temporary directory.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import secrets
import selectors
import shutil
import signal
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

from power_oracle import (
    PUBLICATION_CUTS,
    verify_checkpoint,
    verify_effects,
    verify_initial_checkpoint,
    verify_published_fold,
)


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
TEST = Path("packages/thixotrope/test/ironhorse")
BENCHMARK = Path("packages/thixotrope/scripts/measure-ironhorse-checkpoints.mjs")
MEASUREMENT_DRIVERS = {
    "writes": BENCHMARK,
    "daemon": BENCHMARK.with_name("measure-ironhorse-daemon.mjs"),
    "arrays": BENCHMARK.with_name("measure-ironhorse-arrays.mjs"),
}
SAMPLER = BENCHMARK.with_name("device-sample.mjs")
DAEMON = "daemon-writes"
SERVICE = "service"
SERVICE_FILES = "service-files"
SERVICE_SIZE = "service-size"
WORKSPACE_ARRAYS = "workspace-arrays"
SERVICE_SUITES = (SERVICE, SERVICE_FILES, SERVICE_SIZE, WORKSPACE_ARRAYS)
STATUS_WRITES = "status-writes"
SERVICE_RUNTIMES = (*SERVICE_SUITES, STATUS_WRITES)
STATUS_DRIVER = TEST / "status-writes.mjs"
SERVICE_WINDOWS = 4
SERVICE_CLI = Path("packages/thixotrope/bin/thix.js")
SERVICE_SAMPLER = BENCHMARK.with_name("sample-ironhorse-service.mjs")
SERVICE_FILE_TRACE = TEST / "service-files.mjs"
WORKSPACE_READER = TEST / "workspace-arrays.mjs"
ARRAY_TRIALS = {"arrays-baseline": "baseline", "arrays-reserved": "reserved"}
QEMU = "qemu-system-aarch64"
CUTS = ("checkpoint-intent", "checkpoint-commit", "promotion-rename", "snapshot")
WAL_CUTS = ("wal-before-sync", "wal-after-sync")
FIRST_CUTS = {"ordinary": "first-rename", "sqlite": "first-fold"}
FLUSH_CUTS = ("wal-released", "wal-inflight")
PUBLISHED_FOLD = "published-fold"
PARTIAL_FOLD = "published-partial-fold"
APPEND = "failed-destination-append"
SHORT_APPENDS = ("effect-no-newline", "effect-partial")
WRITEBACK_ACTIONS = {
    "writeback": ("first-rename", APPEND, "read"),
    "short-append": SHORT_APPENDS,
    "repair-writeback": (*SHORT_APPENDS, "effect-repair-rename"),
}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def image(path, mib, *, root=None):
    with path.open("xb") as out:
        out.truncate(mib * 1024**2)
    options = ["-d", str(root), "-O", "^has_journal"] if root else []
    subprocess.run(["mke2fs", "-q", "-t", "ext4", "-E",
                    "root_owner=0:0,lazy_itable_init=0,lazy_journal_init=0",
                    *options, str(path)], check=True)


def stage_service_dependencies(app):
    """Stage ModuleSource's pure-JavaScript dependencies with their installed versions."""
    module_source = Path("packages/module-source")
    manifest = json.loads((ROOT / module_source / "package.json").read_text())
    pending = [(ROOT / module_source, app / module_source, dep)
               for dep in manifest["dependencies"] if dep != "ses"]
    staged = {}
    while pending:
        importer, importer_target, name = pending.pop()
        for directory in (importer, *importer.parents):
            source = directory / "node_modules" / name
            if (source / "package.json").is_file():
                break
        else:
            raise ValueError(f"service dependency {name} is not installed for {importer}")
        source = source.resolve()
        if source not in staged:
            target = app / "node_modules/.service-dependencies" / str(len(staged))
            staged[source] = target
            manifest = json.loads((source / "package.json").read_text())
            for file in sorted(source.rglob("*")):
                relative = file.relative_to(source)
                if ("node_modules" not in relative.parts and file.is_file()
                        and file.suffix in {".cjs", ".js", ".json", ".mjs"}):
                    out = target / relative
                    out.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(file, out)
            pending.extend((source, target, dep) for dep in manifest.get("dependencies", {}))
        link = importer_target / "node_modules" / name
        link.parent.mkdir(parents=True, exist_ok=True)
        link.symlink_to(os.path.relpath(staged[source], link.parent))


def stage_runtime(app, suite):
    """Copy JS sources and package manifests, never a host node_modules tree."""
    packages = (
        "ascii base64 bytes cache-map cbor-frame common env-options errors eventual-send "
        "far harden hex immutable-arraybuffer init is-well-formed-string lockdown marshal "
        "memoize nat ocapn pass-style promise-kit ses stream syrup-frame thixotrope utf8"
    ).split()
    if suite in SERVICE_RUNTIMES:
        packages.extend(("cjs-module-analyzer compartment-mapper crc32 exo module-source "
                         "path-compare patterns trampoline zip").split())
    for name in packages:
        source = ROOT / "packages" / name
        target = app / "packages" / name
        files = [source / "package.json", *source.glob("*.js"), *source.glob("src/**/*.js")]
        for file in files:
            out = target / file.relative_to(source)
            out.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(file, out)
        link = app / "node_modules" / json.loads((source / "package.json").read_text())["name"]
        link.parent.mkdir(parents=True, exist_ok=True)
        link.symlink_to(os.path.relpath(target, link.parent))
    for name in ("curves", "hashes"):
        location = Path("node_modules/@noble") / name
        source = ROOT / "packages/ocapn" / location
        for file in [source / "package.json", *source.glob("**/*.js")]:
            out = app / location / file.relative_to(source)
            out.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(file, out)
    driver = MEASUREMENT_DRIVERS.get(suite)
    if driver is not None:
        (app / driver).parent.mkdir()
        for path in (driver, SAMPLER):
            shutil.copyfile(ROOT / path, app / path)
        if suite == "writes":
            return
    elif suite in SERVICE_RUNTIMES:
        stage_service_dependencies(app)
        resources = SERVICE_CLI.parent.parent / "resources"
        resource_files = [file.relative_to(ROOT) for name in ("clock", "control")
                          for file in sorted((ROOT / resources / name).glob("*.js"))]
        paths = [SERVICE_CLI, SERVICE_SAMPLER, *resource_files]
        if suite == SERVICE_FILES:
            paths.append(SERVICE_FILE_TRACE)
        if suite == WORKSPACE_ARRAYS:
            paths.append(WORKSPACE_READER)
        if suite == STATUS_WRITES:
            paths.extend([STATUS_DRIVER, SAMPLER])
        for path in paths:
            out = app / path
            out.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / path, out)
    else:
        (app / TEST).mkdir(parents=True)
        for name in ("process-daemon.mjs", "observed-daemon.mjs", "observed-hub.mjs",
                     "effect-replay.js", "virtual-power.mjs", "flush-witness.mjs"):
            shutil.copyfile(ROOT / TEST / name, app / TEST / name)
    bundles = Path("packages/thixotrope/dist-ironhorse")
    (app / bundles).mkdir()
    for name in ("boot.js", "worker-peer.js"):
        shutil.copyfile(ROOT / bundles / name, app / bundles / name)


def system_image(args, scratch):
    root = scratch / "root"
    shutil.copytree(args.rootfs, root, symlinks=True)
    for entry in ("init", "app"):
        if (root / entry).is_symlink():
            raise ValueError(f"guest {entry} must not be a symlink")
    (root / "init").unlink(missing_ok=True)
    shutil.copyfile(HERE / "virtual-power-init.sh", root / "init")
    (root / "init").chmod(0o755)
    app = root / "app"
    if app.exists():
        app.rmdir()  # insist on an empty mount point
    app.mkdir()
    stage_runtime(app, args.suite)
    if args.suite == SERVICE_FILES and args.baseline_workspaces:
        shutil.copyfile(args.baseline_workspaces, app / "packages/thixotrope/src/control/workspaces.js")
    shutil.copyfile(args.worker, app / "worker")
    (app / "worker").chmod(0o755)
    if args.suite == "arrays":
        shutil.copyfile(args.baseline_worker, app / "baseline-worker")
        (app / "baseline-worker").chmod(0o755)
    out = scratch / "system.raw"
    image(out, 512, root=root)
    return out


def serial_lines(process, timeout):
    deadline = time.monotonic() + timeout
    pending = b""
    with selectors.DefaultSelector() as poll:
        poll.register(process.stdout, selectors.EVENT_READ)
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not poll.select(remaining):
                raise TimeoutError("guest did not reach its requested boundary")
            block = os.read(process.stdout.fileno(), 65536)
            if not block:
                raise RuntimeError("guest exited before its requested boundary")
            pending += block
            *lines, pending = pending.split(b"\n")
            for line in lines:
                yield line.rstrip(b"\r").decode("utf8", errors="replace")


def tell_guest(process, command, tag):
    process.stdin.write(f"{command} {tag}\n".encode("ascii"))
    process.stdin.flush()


def boot(args, system, disk, action, report, *, inspect_page=None):
    cut = action in (*CUTS, *WAL_CUTS, *FLUSH_CUTS, *FIRST_CUTS.values(), PUBLISHED_FOLD, PARTIAL_FOLD,
                     *PUBLICATION_CUTS,
                     "checkpoint-recovery", APPEND, "effect-recovery-sync",
                     *SHORT_APPENDS, "effect-repair-rename")
    array_measurement = action in ARRAY_TRIALS
    measuring = array_measurement or action in (DAEMON, *SERVICE_RUNTIMES) or action.startswith("writes-")
    params = f"console=ttyAMA0 loglevel=2 root=/dev/vdb rootfstype=ext4 ro init=/init panic=1 -- {action}"
    if action in WRITEBACK_ACTIONS.get(args.suite, ()):
        params += " writeback"
    if inspect_page is not None:
        # Pass only geometry from the stopped VFS. The new guest must read
        # the actual bytes from this disk before starting the daemon.
        offset, size = inspect_page
        if (args.suite != "partial-fold" or action != "read"
                or type(size) is not int or not 512 <= size <= 65536 or size & (size - 1)
                or type(offset) is not int or offset <= 0 or offset % size or offset + size > (512 << 20)):
            raise ValueError("invalid remount page request")
        params += f" partial-page {offset} {size}"
    gate = None
    state_device = "virtio-blk-pci,drive=state,addr=0x1"
    state_drive = ["-drive", f"file={disk},format=raw,if=none,id=state,cache=writeback"]
    if action in FLUSH_CUTS:
        from flush_gate import FlushGate, drive_args

        path = disk.with_suffix(".qmp")
        state_device += ",id=state-device"
        state_drive = drive_args(disk, path)
        tag = secrets.token_hex(8)
        gate = FlushGate(path, tag, args.timeout)
        events = []
    command = [
        QEMU, "-machine", f"virt,accel={args.accel},gic-version=3",
        "-cpu", "max" if args.accel == "tcg" else "host", "-smp", "2",
        "-m", "2048" if measuring else "1536",
        "-nodefaults", "-display", "none", "-serial", "stdio", "-monitor", "none",
        "-nic", "none", "-no-reboot", "-kernel", str(args.kernel), "-append", params,
        *state_drive,
        "-device", state_device,
        "-drive", f"file={system},format=raw,if=none,id=system,readonly=on",
        "-device", "virtio-blk-pci,drive=system,addr=0x2",
    ]
    print(f"boot {action} on {disk.name}", file=sys.stderr, flush=True)
    records = {}
    stack = None
    stdin = subprocess.PIPE if gate else subprocess.DEVNULL
    with subprocess.Popen(command, stdin=stdin, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT) as process:
        try:
            for line in serial_lines(process, args.timeout):
                if line.startswith("IH-STACK "):
                    stack = line.removeprefix("IH-STACK ")
                elif line == "IH-FLUSH ready":
                    if not gate or events or list(records) != ["before"]:
                        raise ValueError("unexpected flush handshake")
                    events.append("ready")
                    print(f"{action}: arming flush gate", file=sys.stderr, flush=True)
                    gate.arm()
                    events.append("armed")
                    tell_guest(process, "GO", tag)
                    events.append("go")
                elif line == "IH-FLUSH entering":
                    if not gate or events != ["ready", "armed", "go"]:
                        raise ValueError("unexpected sync entry handshake")
                    print(f"{action}: waiting for flush", file=sys.stderr, flush=True)
                    gate.wait_held()
                    print(f"{action}: flush held", file=sys.stderr, flush=True)
                    events.append("held")
                    tell_guest(process, "HELD", tag)
                elif line.startswith("IH-PENDING "):
                    if not gate or events != ["ready", "armed", "go", "held"]:
                        raise ValueError("unexpected pending flush")
                    pending = json.loads(line.removeprefix("IH-PENDING "))
                    if pending.get("tag") != tag:
                        raise ValueError("flush tag mismatch")
                    records["pending"] = pending
                    events.append("pending")
                    if action == "wal-released":
                        gate.release()
                        events.append("released")
                        tell_guest(process, "RESUME", tag)
                elif line.startswith("IH-DAEMON "):
                    if action != DAEMON or "observation" in records:
                        raise ValueError(f"unexpected daemon measurement for {action}")
                    records["observation"] = json.loads(line.removeprefix("IH-DAEMON "))
                elif line.startswith("IH-STATUS "):
                    if action != STATUS_WRITES or "observation" in records:
                        raise ValueError("unexpected status measurement")
                    row = json.loads(line.removeprefix("IH-STATUS "))
                    if not isinstance(row, dict):
                        raise ValueError("status measurement must be an object")
                    records["observation"] = row
                elif line.startswith("IH-SERVICE "):
                    if action not in SERVICE_SUITES:
                        raise ValueError(f"unexpected service measurement for {action}")
                    observations = records.setdefault("observations", [])
                    if len(observations) == SERVICE_WINDOWS:
                        raise ValueError("unexpected extra service observation")
                    observation = json.loads(line.removeprefix("IH-SERVICE "))
                    if not isinstance(observation, dict):
                        raise ValueError("service observation must be an object")
                    observations.append(observation)
                elif line.startswith("IH-WORKSPACE "):
                    windows = len(records.get("observations", []))
                    captures = records.setdefault("captures", [])
                    if (action != WORKSPACE_ARRAYS or len(captures) >= 2
                            or windows != (1, 3)[len(captures)]):
                        raise ValueError("unexpected workspace observation")
                    capture = json.loads(line.removeprefix("IH-WORKSPACE "))
                    if not isinstance(capture, dict):
                        raise ValueError("workspace observation must be an object")
                    captures.append(capture)
                elif line.startswith("IH-INVENTORY "):
                    if (action != WORKSPACE_ARRAYS or "restored" in records
                            or len(records.get("observations", [])) != SERVICE_WINDOWS
                            or len(records.get("captures", [])) != 2 or line != "IH-INVENTORY 42"):
                        raise ValueError("unexpected restored inventory value")
                    records["restored"] = 42
                elif line.startswith("IH-FILES "):
                    if (action != SERVICE_FILES or "files" in records
                            or len(records.get("observations", [])) != SERVICE_WINDOWS):
                        raise ValueError(f"unexpected file trace for {action}")
                    trace = json.loads(line.removeprefix("IH-FILES "))
                    if not isinstance(trace, dict):
                        raise ValueError("file trace must be an object")
                    records["files"] = trace
                elif line.startswith("IH-ARRAYS "):
                    if not array_measurement or "observation" in records:
                        raise ValueError(f"unexpected array measurement for {action}")
                    records["observation"] = json.loads(line.removeprefix("IH-ARRAYS "))
                elif line.startswith("IH-WRITES "):
                    row = json.loads(line.removeprefix("IH-WRITES "))
                    if not measuring or action != f"writes-{row['mode']}-{row['payloadMiB']}":
                        raise ValueError(f"unexpected measurement for {action}")
                    print(f"{action}: {row['workload']}", file=sys.stderr, flush=True)
                    records.setdefault("samples", []).append(row)
                elif line.startswith("IH-POWER "):
                    if measuring:
                        raise ValueError(f"unexpected interruption event during {action}")
                    row = json.loads(line.removeprefix("IH-POWER "))
                    event = row["event"]
                    if event in records:
                        raise ValueError(f"duplicate guest event {event}")
                    records[event] = row
                    if event == "cut":
                        if not cut or row.get("phase") != action:
                            raise ValueError(f"unexpected cut for {action}")
                        if gate:
                            expected = "released" if action == "wal-released" else "pending"
                            if not events or events[-1] != expected:
                                raise ValueError("missing pending flush witness")
                            events.append("cut")
                        process.kill()
                        if process.wait(timeout=10) != -signal.SIGKILL:
                            raise RuntimeError("guest did not die at the requested cut")
                        if gate:
                            events.append("killed")
                            records["gate"] = {"tag": tag, "events": events}
                        break
                elif line == "IH-CLOSED":
                    if cut:
                        raise RuntimeError(f"unexpected shutdown during {action}")
                    # PID 1 reports this only after Node exits and umount succeeds.
                    process.kill()
                    process.wait(timeout=10)
                    break
                else:
                    print(line, file=sys.stderr)
                    if line == "IH-ERROR":
                        raise RuntimeError(f"guest error during {action}")
            else:
                raise RuntimeError(f"missing guest boundary for {action}")
        finally:
            try:
                if process.poll() is None:
                    process.kill()
                    process.wait(timeout=10)
            finally:
                if gate:
                    gate.close()
    if not stack or "/dev/vda /state ext4 rw" not in stack or report.setdefault("stack", stack) != stack:
        raise ValueError(f"unexpected test device or guest configuration: {stack}")
    expected = ["before", "cut"] if cut else ["before", "ready", "done"]
    if gate:
        expected = ["before", "pending", "cut", "gate"]
        if "data=ordered" not in stack or not stack.endswith(" write back"):
            raise ValueError("invalid state disk for pending flush")
    if action in ("seed", "effect-seed", "first-seed", "fold-seed"):
        expected = ["done"]
    if measuring:
        if "noatime" not in stack or "data=ordered" not in stack:
            raise ValueError(f"unexpected measurement mount: {stack}")
        if array_measurement and not stack.endswith(" write back"):
            raise ValueError(f"unexpected array measurement cache: {stack}")
        if action in SERVICE_SUITES:
            expected = ["observations"]
            if len(records.get("observations", [])) != SERVICE_WINDOWS:
                raise ValueError(f"expected {SERVICE_WINDOWS} service observations")
            if action == SERVICE_FILES:
                expected.append("files")
            if action == WORKSPACE_ARRAYS:
                expected.extend(["captures", "restored"])
        else:
            expected = ["observation"] if array_measurement or action in (DAEMON, STATUS_WRITES) else ["samples"]
    if list(records) != expected:
        raise ValueError(f"{action}: expected {expected}, got {list(records)}")
    report["boots"].append({"action": action, "termination": "SIGKILL" if cut else "unmounted"})
    return records


def run(args, scratch):
    if "," in str(scratch):
        raise ValueError("QEMU drive paths require a temporary directory without commas")
    kernel = scratch / "kernel"
    shutil.copyfile(args.kernel, kernel)
    args = argparse.Namespace(**{**vars(args), "kernel": kernel})
    system = system_image(args, scratch)
    app = scratch / "root/app"
    fixtures = []
    driver = MEASUREMENT_DRIVERS.get(args.suite)
    if driver is not None:
        oracle = "array_writes.py" if args.suite == "arrays" else "device_writes.py"
        fixtures.extend([("driver", app / driver), ("sampler", app / SAMPLER),
                         ("oracle", HERE / oracle)])
    elif args.suite in SERVICE_RUNTIMES:
        source = app / "packages/thixotrope/src"
        fixtures.extend([("cli", app / SERVICE_CLI), ("sampler", app / SERVICE_SAMPLER),
                         ("oracle", HERE / "service_window.py"),
                         ("device_writes", HERE / "device_writes.py"),
                         ("supervisor", source / "control/supervisor.js"),
                         ("daemon", source / "core/daemon.js"),
                         ("transport", source / "core/durable-worker-transport.js"),
                         ("store", source / "store/store-fs.js"),
                         ("engine_timing", source / "control/measured-engine.js")])
        if args.suite == STATUS_WRITES:
            fixtures.extend([("status_driver", app / STATUS_DRIVER),
                             ("counter", app / SAMPLER),
                             ("status_checker", HERE / "status_writes.py"),
                             ("control", source / "control/local-control.js"),
                             ("adapter", app / "packages/thixotrope/resources/control/ephemeral.js"),
                             ("sync_files", source / "platform/node/sync-files.js"),
                             ("hub", source / "net/hub.js"),
                             ("hub_state", source / "net/hub-state.js")])
        if args.suite in (SERVICE_FILES, SERVICE_SIZE, WORKSPACE_ARRAYS):
            fixtures.extend([("workspaces", source / "control/workspaces.js"),
                             ("evaluate_source", source / "core/evaluate-source.js")])
        if args.suite in (SERVICE_SIZE, WORKSPACE_ARRAYS):
            fixtures.extend([("size_checker", HERE / "service_sizes.py"),
                             ("engine", source / "ironhorse/ironhorse-engine.js")])
        if args.suite in (SERVICE_FILES, WORKSPACE_ARRAYS):
            fixtures.append(("inventory", source / "observable-map.js"))
        if args.suite == WORKSPACE_ARRAYS:
            fixtures.extend([("workspace_reader", app / WORKSPACE_READER),
                             ("workspace_checker", HERE / "workspace_arrays.py")])
        if args.suite == SERVICE_FILES:
            fixtures.extend([("file_trace", app / SERVICE_FILE_TRACE),
                             ("file_checker", HERE / "service_files.py")])
    else:
        fixtures.extend([("oracle", HERE / "power_oracle.py"),
                         ("daemon_fixture", app / TEST / "process-daemon.mjs"),
                         ("driver", app / TEST / "virtual-power.mjs")])
    if args.suite == "partial-fold":
        fixtures.append(("probe", ROOT / "rust/thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c"))
    if args.suite == "publication":
        experiments = HERE / "experiments"
        fixtures.extend([("probe", experiments / "publication-power.c"),
                         ("candidate", experiments / "first-publication.patch"),
                         ("stages", experiments / "publication-cuts.patch")])
    if args.suite == "flush":
        fixtures.extend([("gate", HERE / "flush_gate.py"),
                         ("witness", HERE / "flush_witness.py"),
                         ("guest_witness", app / TEST / "flush-witness.mjs"),
                         ("probe", ROOT / "rust/thixotrope-ironhorse-worker/tests/sqlite-fault/sqlite-fault.c")])
    if args.suite != "writes":
        bundles = app / "packages/thixotrope/dist-ironhorse"
        fixtures.extend([("boot", bundles / "boot.js"), ("peer", bundles / "worker-peer.js")])
    if args.suite == "arrays":
        fixtures.extend([("baseline_worker", app / "baseline-worker"),
                         ("device_writes", HERE / "device_writes.py"),
                         ("array_results", HERE / "array_results.py")])
    report = {
        "suite": args.suite,
        "machine": "virt / virtio-blk-pci / cache=writeback / guest flushes enabled",
        "host": platform.platform(),
        "qemu": subprocess.check_output([QEMU, "--version"], text=True).splitlines()[0],
        "accel": args.accel,
        "sha256": {name: digest(file) for name, file in (
            ("kernel", args.kernel), ("system", system), ("worker", app / "worker"),
            ("controller", HERE / "virtual_power.py"),
            ("init", scratch / "root/init"),
            *fixtures,
        )},
        "boots": [], "checks": {},
    }

    if args.suite == "arrays":
        from array_writes import array_write_regressions, verify_array_writes

        observations = report["observations"] = {}
        try:
            for action, trial in ARRAY_TRIALS.items():
                disk = scratch / f"{action}.raw"
                image(disk, 2048)
                observations[trial] = boot(args, system, disk, action, report)["observation"]
            report["checks"] = verify_array_writes(observations, report["sha256"])
        except (OSError, RuntimeError, ValueError) as error:
            report["invalid"] = str(error)
        else:
            report["regressions"] = array_write_regressions(report["checks"])
        return report

    if args.suite in SERVICE_SUITES:
        disk = scratch / f"{args.suite}.raw"
        image(disk, 512)
        records = boot(args, system, disk, args.suite, report)
        report["observations"] = records["observations"]
        try:
            if args.suite == SERVICE_FILES:
                from service_files import verify_files

                report["files"] = records["files"]
                report["checks"] = verify_files(report["observations"], report["files"])
            elif args.suite == WORKSPACE_ARRAYS:
                from workspace_arrays import verify_arrays

                report["captures"] = records["captures"]
                report["restored"] = records["restored"]
                report["checks"] = verify_arrays(report["observations"], report["captures"])
            elif args.suite == SERVICE_SIZE:
                from service_sizes import verify_sizes

                report["checks"] = verify_sizes(report["observations"])
            else:
                from service_window import compare_series

                report["checks"] = compare_series(report["observations"])
        except (ValueError, KeyError, TypeError, AttributeError) as error:
            report["invalid"] = str(error)
        return report

    if args.suite == STATUS_WRITES:
        from status_writes import verify_status_writes

        disk = scratch / "status-writes.raw"
        image(disk, 512)
        report["observation"] = boot(args, system, disk, STATUS_WRITES, report)["observation"]
        try:
            report["checks"] = verify_status_writes(report["observation"])
        except (ValueError, KeyError, TypeError, AttributeError) as error:
            report["invalid"] = str(error)
        return report

    if args.suite == "daemon":
        from device_writes import verify_daemon_writes

        disk = scratch / f"{DAEMON}.raw"
        image(disk, 2048)
        report["observation"] = boot(args, system, disk, DAEMON, report)["observation"]
        try:
            report["checks"] = verify_daemon_writes(report["observation"])
        except ValueError as error:
            report["invalid"] = str(error)
        return report

    if args.suite == "writes":
        from device_writes import verify_device_writes, write_regressions

        rows = []
        for size in (16, 100):
            for mode in ("legacy", "incremental"):
                action = f"writes-{mode}-{size}"
                disk = scratch / f"{action}.raw"
                image(disk, 2048)
                rows.extend(boot(args, system, disk, action, report)["samples"])
                disk.unlink()
        report["samples"] = rows
        try:
            report["checks"] = verify_device_writes(rows)
        except ValueError as error:
            report["invalid"] = str(error)
        else:
            report["regressions"] = write_regressions(report["checks"])
        return report

    def start(action):
        return boot(args, system, disk, action, report)

    if args.suite == "partial-fold":
        from power_oracle import verify_partial_fold

        disk = scratch / "partial-fold.raw"
        image(disk, 512)
        observations = report["observations"] = {}
        observations["seed"] = start("fold-seed")
        interrupted = observations["interrupted"] = start(PARTIAL_FOLD)
        trace = interrupted["cut"].get("sqliteTrace")
        if not isinstance(trace, list) or not trace or not isinstance(trace[-1], dict):
            raise ValueError("missing partial fold trace")
        cut = trace[-1]
        if cut.get("op") != "cut" or cut.get("boundary") != PARTIAL_FOLD:
            raise ValueError("wrong partial fold trace")
        observations["recovered"] = boot(
            args, system, disk, "read", report, inspect_page=(cut.get("offset"), cut.get("pageSize")))
        observations["repeated"] = start("read")
        try:
            report["checks"] = verify_partial_fold(**observations)
        except ValueError as error:
            report["invalid"] = str(error)
        return report

    def seed_effects():
        seed_disk = scratch / "effects.raw"
        image(seed_disk, 512)
        seed = boot(args, system, seed_disk, "effect-seed", report)
        control_disk = scratch / "control.raw"
        shutil.copyfile(seed_disk, control_disk)
        control = boot(args, system, control_disk, "effect-control", report)
        return seed_disk, seed, control

    if args.suite == "publication":
        from power_oracle import verify_publication_power

        original = scratch / "private-seed.raw"
        image(original, 512)
        seed = boot(args, system, original, "first-seed", report)
        observations = report["observations"] = {}
        for phase in PUBLICATION_CUTS:
            disk = scratch / f"{phase}.raw"
            shutil.copyfile(original, disk)
            observations[phase] = dict(seed=seed, interrupted=start(phase),
                                       recovered=start("read"), repeated=start("read"))
        try:
            report["checks"] = verify_publication_power(observations)
        except ValueError as error:
            report["invalid"] = str(error)
        return report

    if args.suite == "flush":
        from power_oracle import verify_flushes

        original = scratch / "flush-seed.raw"
        image(original, 512)
        seed = boot(args, system, original, "seed", report)
        observations = report["observations"] = {}
        for phase in FLUSH_CUTS:
            disk = scratch / f"{phase}.raw"
            shutil.copyfile(original, disk)
            observations[phase] = dict(
                seed=seed, interrupted=start(phase), resolved=start("checkpoint-recovery"),
                recovered=start("read"), repeated=start("read"))
        try:
            report["checks"] = verify_flushes(observations)
        except ValueError as error:
            report["invalid"] = str(error)
        return report

    if args.suite in ("short-append", "repair-writeback"):
        from power_oracle import verify_repair_writeback, verify_short_appends

        original, seed, control = seed_effects()
        observations = report["observations"] = {}
        for variant in SHORT_APPENDS:
            disk = scratch / f"{variant}.raw"
            shutil.copyfile(original, disk)
            interrupted = start(variant)
            sync = start("effect-repair-rename")
            recovered = start("effect-read")
            repeated = start("effect-read")
            observations[variant] = dict(seed=seed, control=control, interrupted=interrupted,
                                         sync=sync, recovered=recovered, repeated=repeated)
        try:
            if args.suite == "repair-writeback":
                report["checks"] = verify_repair_writeback(observations)
            else:
                report["checks"] = verify_short_appends(observations)
        except ValueError as error:
            report["invalid"] = str(error)
        return report

    # The first checkpoint never has a published predecessor. Restart from
    # the complete input journal even if a closed, renamed file survived.
    writeback = args.suite == "writeback"
    initial = FIRST_CUTS["ordinary" if writeback else args.suite]
    disk = scratch / f"{initial}.raw"
    image(disk, 512)
    seed = start("first-seed")
    interrupted = start(initial)
    recovered = start("read")
    repeated = start("read")
    first = dict(seed=seed, interrupted=interrupted, recovered=recovered, repeated=repeated)
    if not writeback:
        report["checks"][initial] = verify_initial_checkpoint(initial, **first)

        disk = scratch / "counter.raw"
        image(disk, 512)
        seed = start("seed")
        original = disk
        phases = WAL_CUTS if args.suite == "sqlite" else CUTS
        for phase in phases:
            disk = scratch / f"{phase}.raw"
            shutil.copyfile(original, disk)
            interrupted = start(phase)
            resolved = (start("checkpoint-recovery")
                        if phase in ("checkpoint-intent", "checkpoint-commit", *WAL_CUTS) else None)
            recovered = start("read")
            repeated = start("read")
            report["checks"][phase] = verify_checkpoint(
                phase, seed, interrupted, resolved, recovered, repeated)

        if args.suite == "sqlite":
            # A later fold happens on close, after promotion and trimming. No intent
            # remains for a checkpoint-recovery interruption on the next boot.
            disk = scratch / f"{PUBLISHED_FOLD}.raw"
            image(disk, 512)
            seed = start("fold-seed")
            interrupted = start(PUBLISHED_FOLD)
            recovered = start("read")
            repeated = start("read")
            report["checks"][PUBLISHED_FOLD] = verify_published_fold(
                seed, interrupted, recovered, repeated)
            return report

    disk, seed, control = seed_effects()
    interrupted = start(APPEND)
    sync = start("effect-recovery-sync")
    recovered = start("effect-read")
    repeated = start("effect-read")
    effects = dict(seed=seed, control=control, interrupted=interrupted, sync=sync,
                   recovered=recovered, repeated=repeated)
    if writeback:
        from power_oracle import verify_writeback

        observations = report["observations"] = {initial: first, APPEND: effects}
        try:
            report["checks"] = verify_writeback(observations)
        except ValueError as error:
            report["invalid"] = str(error)
    else:
        report["checks"][APPEND] = verify_effects(**effects)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kernel", type=Path, required=True)
    parser.add_argument("--rootfs", type=Path, required=True)
    parser.add_argument("--worker", type=Path, required=True)
    parser.add_argument("--baseline-worker", type=Path,
                        help="worker built before the array-capacity change (arrays suite)")
    parser.add_argument("--baseline-workspaces", type=Path,
                        help="original workspaces.js for the service-files control")
    parser.add_argument("--suite",
                        choices=(*FIRST_CUTS, "partial-fold", "flush", "publication", *WRITEBACK_ACTIONS,
                                 *MEASUREMENT_DRIVERS, *SERVICE_RUNTIMES),
                        default="ordinary",
                        help="sqlite, partial-fold, flush and publication require the corresponding VFS probe build")
    parser.add_argument("--accel", choices=("hvf", "kvm", "tcg"), required=True)
    parser.add_argument("--timeout", type=int, default=180, help="seconds per guest")
    args = parser.parse_args()
    if args.suite == "arrays" and args.baseline_worker is None:
        parser.error("--suite arrays requires --baseline-worker")
    if args.suite != "arrays" and args.baseline_worker is not None:
        parser.error("--baseline-worker requires --suite arrays")
    if args.suite != SERVICE_FILES and args.baseline_workspaces is not None:
        parser.error("--baseline-workspaces requires --suite service-files")
    with TemporaryDirectory(prefix="ih-power-") as directory:
        report = run(args, Path(directory))
        print(json.dumps(report, indent=2))
        if "invalid" in report:
            raise SystemExit(report["invalid"])
        if report.get("regressions"):
            raise SystemExit("\n".join(report["regressions"]))


if __name__ == "__main__":
    main()
