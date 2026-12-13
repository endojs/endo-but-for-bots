"""Trace the retained Rust worker and host across the SQLite publication boundary."""

import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from array_results import verify_arrays
from device_writes import verify_heap_copies

NATIVE = Path(__file__).resolve().parent
ROOT = NATIVE.parents[3]
WORKER = "rust/thixotrope-ironhorse-worker"
PACKAGE = ["corepack", "yarn", "workspace", "@endo/thixotrope"]
BUNDLES = {"packages/thixotrope/dist-ironhorse/" + name for name in ("boot.js", "worker-peer.js")}


def load():
    return json.loads((NATIVE / "recipes/worker-recovery.json").read_text())


def anchors(paths):
    """Expand each recovery path into all its independently checked locations."""
    for path, value in paths.items():
        names = value if isinstance(value, list) else [value]
        if (not names or any(not isinstance(name, str) or not name.strip() for name in names)
                or len(set(names)) != len(names)):
            raise ValueError(f"invalid recovery anchors for {path}")
        for name in names:
            yield path, name


def audit(recipe, built=False):
    """Check unique anchors, both bundle outputs and coverage of all Rust worker sources."""
    node = (NATIVE.parents[1] / "spec/nodes/worker-checkpoint-recovery.md").read_text()
    ids = set(re.findall(r"^- \*\*(IH-RECOVERY-[A-Z0-9-]+-[0-9]+)\*\*", node, re.MULTILINE))
    if (recipe["node"] != "worker-checkpoint-recovery" or not ids
            or ids != recipe["requirements"].keys()):
        raise ValueError("recovery requirement inventory disagrees with graph")
    policy = (NATIVE.parents[1] / "spec/nodes/checkpoint-policy.md").read_text()
    ids = set(re.findall(r"^- \*\*(IH-POLICY-[A-Z0-9-]+-[0-9]+)\*\*", policy, re.MULTILINE))
    if not ids or ids != recipe.get("callers", {}).keys():
        raise ValueError("checkpoint policy caller inventory disagrees with graph")
    sources, bundles = set(), set()
    for req, groups in (recipe["requirements"] | recipe["callers"]).items():
        if not groups.get("sources") or not groups.get("checks"):
            raise ValueError(f"{req} needs source and witness mappings")
        if req in ("IH-RECOVERY-BOOT-1", "IH-RECOVERY-EFFECT-1",
                   "IH-RECOVERY-FRAME-1", "IH-RECOVERY-TEXT-1", "IH-RECOVERY-IDLE-1",
                   "IH-RECOVERY-INVENTORY-1", "IH-RECOVERY-ARRAYS-1"):
            if set(groups.get("bundles", {})) != BUNDLES:
                raise ValueError(f"{req}: incorrect boot bundles")
        if req in ids:
            if WORKER + "/src/main.rs" not in groups["sources"]:
                raise ValueError(f"{req}: missing worker caller")
        else:
            sources.update(groups["sources"])
        bundles.update(groups.get("bundles", {}))
        for kind, paths in groups.items():
            for path, anchor in anchors(paths):
                if kind == "bundles" and not built:
                    continue
                source = ROOT / path
                if (source.is_symlink() or not source.is_file()
                        or source.read_text().count(anchor) != 1):
                    raise ValueError(f"{req}: expected one {kind} anchor {anchor!r} in {path}")
    worker = {str(p.relative_to(ROOT)) for p in (ROOT / WORKER / "src").rglob("*.rs")}
    worker.add(WORKER + "/Cargo.toml")
    if worker - sources or bundles != BUNDLES:
        raise ValueError(f"unmapped worker sources {worker - sources} or incorrect boot bundles")


def check():
    """Run the real worker and both boot bundles, rejecting filtered-out checks."""
    # Always execute the artifacts built here, even in a shell configured for
    # a different worker, bundle directory or Cargo output directory.
    env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target"))
    env.pop("THIXOTROPE_IRONHORSE_WORKER", None)
    env.pop("THIXOTROPE_BOOT_DIR", None)
    for name in ("IH_SQLITE_TEST_WORKER", "IH_SQLITE_FAULT", "IH_SQLITE_HEAP", "IH_SQLITE_TRACE",
                 "IH_SQLITE_READS", "IH_PUBLICATION_TEST_WORKER", "IH_PUBLICATION_CONTROL_WORKER"):
        env.pop(name, None)
    # The isolated SES test otherwise permits both a missing bundle and
    # an exploratory mode that suppresses its performance assertions.
    env["IRONHORSE_SES_SHIM_REQUIRED"] = "1"
    env.pop("IRONHORSE_HARDEN_BYTES_REPORT", None)
    recipe = load()
    audit(recipe)
    graph = str(NATIVE.parents[1] / "spec/specgraph")
    status = json.loads(subprocess.check_output([graph, "status", "--json"], cwd=ROOT, env=env))
    policy = [node for node in status["nodes"] if node["id"] == "checkpoint-policy"]
    if len(policy) != 1 or policy[0]["status"] != "fresh":
        raise ValueError("production checkpoint policy needs a current SpecGraph lock")
    subprocess.run([graph, "check", "checkpoint-policy"], cwd=ROOT, env=env, check=True)
    crate = "thixotrope-ironhorse-worker"
    cargo = ["cargo", "build", "--locked", "--release", "-p", crate]
    subprocess.run(cargo, cwd=ROOT, env=env, check=True)
    subprocess.run([*PACKAGE, "build:ironhorse-bundles"], cwd=ROOT, env=env, check=True)
    audit(recipe, built=True)
    links = recipe["requirements"] | recipe["callers"]
    inputs = {path for groups in links.values()
              for paths in groups.values() for path in paths}
    leaf = "rust/engine/gen/checkpoint-policy"
    lock = json.loads((ROOT / leaf / "lock.json").read_text())
    inputs.update(f"{leaf}/{path}" for path in [*lock["files"], "lock.json"])
    inputs.update(["rust/engine/spec/nodes/checkpoint-policy.md", "Cargo.toml", "Cargo.lock", "yarn.lock", "rust-toolchain.toml",
                   "rust/engine/Cargo.toml", "rust/engine/Cargo.lock",
                   "rust/engine/targets/native/recipes/worker-recovery.json",
                   "rust/engine/spec/nodes/worker-checkpoint-recovery.md",
                   "rust/engine/spec/decisions/worker-crash-consistency.md",
                   "rust/engine/spec/registries/worker-recovery-vectors.md",
                   "rust/engine/spec/registries/worker-wake-vectors.md",
                   "rust/engine/spec/registries/worker-array-encoding-vectors.md",
                   "rust/engine/spec/registries/worker-device-write-vectors.md",
                   "rust/engine/spec/registries/worker-status-write-vectors.md",
                   "rust/engine/spec/registries/worker-journal-append-vectors.md",
                   "rust/engine/targets/native/measure_sparse_checkpoint.py",
                   "rust/engine/spec/registries/worker-storage-fault-vectors.md",
                   "rust/engine/spec/registries/worker-virtual-power-vectors.md",
                   "rust/engine/spec/registries/worker-effect-replay-vectors.md",
                   "packages/thixotrope/ava.ironhorse.config.mjs"])
    binary = ROOT / "target/release" / crate

    def hashes():
        return {path: hashlib.sha256((ROOT / path).read_bytes()).hexdigest()
                for path in sorted(inputs | {str(binary.relative_to(ROOT))})}

    before = hashes()
    rust = subprocess.check_output(["cargo", "test", *cargo[2:]], cwd=ROOT, env=env, text=True)
    print(rust, flush=True)
    sqlite = subprocess.check_output([
        "cargo", "test", "--locked", "--release", "-p", "ironhorse-store-sqlite",
        "--lib", "--test", "writer_exclusion", "--test", "engine_lifecycle",
        "--test", "query_gc",
    ], cwd=ROOT, env=env, text=True)
    print(sqlite, flush=True)
    verify_rust(sqlite, "array_reserve_preserves_old_sql_and_rolls_back_schema_creation")
    verify_rust(sqlite, "array_reserve_reuses_capacity_until_a_bound_is_crossed")
    verify_rust(sqlite, "page_edge_changes_survive_retry_and_shrink")
    verify_rust(sqlite, "commit_clears_pairs_when_a_page_loses_all_edges")
    verify_rust(sqlite, "edge_pairs_agree_with_dense_reachability")
    verify_rust(sqlite, "edge_pairs_backfill_for_a_store_that_predates_the_table")
    verify_rust(sqlite, "an_open_store_excludes_other_writers")
    verify_rust(sqlite, "second_opener_of_an_existing_store_fails_closed")
    verify_rust(sqlite, "recovers_a_committed_wal_from_a_previous_shared_memory_writer")
    subprocess.run([
        sys.executable, "-B", str(NATIVE / "test_worker_io.py"), "--worker", str(binary),
    ], cwd=ROOT, env=env, check=True)
    resume = json.loads(subprocess.check_output([
        sys.executable, "-B", str(NATIVE / "test_worker_resume.py"), "--worker", str(binary),
    ], cwd=ROOT, env=env, text=True))
    if (resume["delivery_pass_budget"] != resume["delivery_fail_budget"] + 1
            or resume["missing_extent"] < 1):
        raise ValueError("missing adjacent delivery budgets or interior extent")
    vm = subprocess.check_output([
        "cargo", "test", "--locked", "--release", "--manifest-path", "rust/engine/Cargo.toml",
        "-p", "ironhorse-vm", "--features", "consensus", "--lib", "buffer_checkpoint::",
    ], cwd=ROOT, env=env, text=True)
    print(vm, flush=True)
    frames = subprocess.check_output([
        "cargo", "test", "--locked", "--release", "--manifest-path", "rust/engine/Cargo.toml",
        "-p", "ironhorse-vm", "--features", "consensus", "--test", "harden_large_bytes",
    ], cwd=ROOT, env=env, text=True)
    print(frames, flush=True)
    snapshot = subprocess.check_output([
        "cargo", "test", "--locked", "--release", "--manifest-path", "rust/engine/Cargo.toml",
        "-p", "ironhorse-snapshot", "--lib", "--", "eager_restore_", "extraction_counts::",
    ], cwd=ROOT, env=env, text=True)
    print(snapshot, flush=True)
    for output, names in [
        (vm, ["lazy_buffer_checkpoint_preserves_bytes_beside_boundary_write",
              "buffer_forward_copy_keeps_overlap_order_and_dirties_only_its_destination"]),
        (snapshot, ["eager_restore_rejects_an_invalid_free_entry"]),
    ]:
        for name in names:
            verify_rust(output, name)
    for groups in links.values():
        for source, anchor in anchors(groups["checks"]):
            if source.endswith(".rs"):
                name = anchor.removeprefix("fn ").removesuffix("(")
                if source.startswith(WORKER + "/"):
                    output = rust
                elif source.startswith("rust/endo/ironhorse-store-sqlite/"):
                    output = sqlite
                elif source == "rust/engine/ironhorse-vm/tests/harden_large_bytes.rs":
                    output = frames
                elif source.startswith("rust/engine/ironhorse-snapshot/"):
                    output = snapshot
                else:
                    output = vm
                verify_rust(output, name)
    # Match TAP verdicts, independent of the test order or AVA's file prefixes.
    cases = [
        "observable inventory crosses a persistent guest and ephemeral views without retaining closed subscriptions",
        "runtime is pinned during use and incompatible restart preserves stored state",
        "acknowledged mutations survive crash replay without duplication",
        "multi-frame worker effects replay across SIGKILL boundaries",
        "a failed intent write leaves the journal recoverable",
        "native deferred heap read failure preserves the input for replay",
        "native legacy snapshot preserves recovery state when WAL stat fails",
        "native first sleep publishes without relaunch and restores the published heap directly",
        "native worker decodes repeated 23000-byte text arguments at default limits",
        *[f"native host {phase} recovers after {step} fails"
          for phase, steps in (
              ("intent", ("scratch-write", "scratch-sync", "directory-sync")),
              ("first publication", ("heap-sync", "rename", "directory-sync")),
              ("promotion", ("scratch-sync", "directory-sync")),
              ("journal replacement", ("scratch-sync", "directory-sync")),
          ) for step in steps],
        *[f"native delivery includes cleanup frames and restores ({kind})"
          for kind in ("combined", "legacy handshake")],
        *[f"SIGKILL recovery at {phase} preserves exactly one increment"
          for phase in ("journal", "heap", "output", "snapshot")],
        *[f"repeated SIGKILL recovery at {phase} selects the matching heap token"
          for phase in ("checkpoint-intent", "checkpoint-commit")],
    ]
    tap = subprocess.run([*PACKAGE, "test:ironhorse", "--tap",
                          "test/ironhorse/delivery.js", "test/ironhorse/reliability.js",
                          "test/ironhorse/scenarios.js", "test/ironhorse/storage-faults.js",
                          "test/ironhorse/supervisor.js",
                          *["--match=" + case for case in cases]],
                         cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE)
    print(tap.stdout, flush=True)
    tap.check_returncode()
    verify_tap(tap.stdout, cases)
    # Use a separate VFS build for sync injection and read accounting.
    # The main integration tests and timings run the ordinary release binary.
    sync_cases = [
        "native SQLite WAL sync error recovers the token SQLite actually exposes",
        "native SQLite WAL stop before sync recovers the surviving commit",
        "native SQLite first close fold sync error retains the unpublished journal",
        "native legacy snapshot rejects a WAL left by a failed SQLite fold",
    ]
    with TemporaryDirectory(prefix="worker-sync-check-") as scratch:
        probe = Path(scratch) / crate
        subprocess.run([
            sys.executable, "-B", f"{WORKER}/tests/sqlite-fault/build.py", "--output", str(probe),
        ], cwd=ROOT, env=env, check=True)
        probe_hash = hashlib.sha256(probe.read_bytes()).hexdigest()
        if probe_hash == before[str(binary.relative_to(ROOT))]:
            raise ValueError("expected a distinct SQLite VFS worker")
        faults = subprocess.run([
            *PACKAGE, "test:ironhorse", "--tap", "test/ironhorse/storage-faults.js",
            *["--match=" + case for case in sync_cases],
        ], cwd=ROOT, env=dict(env, IH_SQLITE_TEST_WORKER=str(probe)),
            text=True, stdout=subprocess.PIPE)
        print(faults.stdout, flush=True)
        faults.check_returncode()
        verify_tap(faults.stdout, sync_cases)
        observations = subprocess.check_output([
            sys.executable, "-B", str(NATIVE / "test_worker_reads.py"), "--worker", str(probe),
        ], cwd=ROOT, env=env, text=True)
        reads = [json.loads(line) for line in observations.splitlines()]
        verify_reads(reads)
        observations = subprocess.check_output([
            sys.executable, "-B", str(NATIVE / "test_worker_objects.py"), "--worker", str(probe),
        ], cwd=ROOT, env=env, text=True)
        object_reads = [json.loads(line) for line in observations.splitlines()]
        verify_objects(object_reads)
        if hashlib.sha256(probe.read_bytes()).hexdigest() != probe_hash:
            raise ValueError("SQLite VFS worker changed during testing")
    subprocess.run([
        "node", "--test", "packages/thixotrope/scripts/sample-ironhorse-service.test.mjs",
        "packages/thixotrope/test/ironhorse/workspace-arrays.test.mjs",
    ], cwd=ROOT, env=env, check=True)
    transport = subprocess.run(
        [*PACKAGE, "test", "--tap", "test/incremental-checkpoint-transport.test.js",
         "test/durable-worker-crash-loop.test.js", "test/start-notice.test.js", "test/worker-store-journal.test.js",
         "test/worker-journal-append.test.js", "test/daemon-journal-recovery.test.js",
         "test/workspaces.test.js"],
        cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE)
    print(transport.stdout, flush=True)
    transport.check_returncode()
    verify_transport(transport.stdout)
    benchmark = subprocess.check_output([
        "node", "packages/thixotrope/scripts/measure-ironhorse-checkpoints.mjs",
    ], cwd=ROOT, env=env, text=True)
    print(benchmark, flush=True)
    verify_measurements(benchmark)
    arrays = json.loads(subprocess.check_output([
        sys.executable, "-B", str(NATIVE / "worker_arrays.py"), "--worker", str(binary),
    ], cwd=ROOT, env=env, text=True))
    if arrays["checks"] != verify_arrays(arrays):
        raise ValueError("outbound batch comparisons disagree with worker observations")
    if arrays["workerSha256"] != before[str(binary.relative_to(ROOT))] or (
            arrays["bootSha256"] != [before[path] for path in sorted(BUNDLES)]):
        raise ValueError("array workload used a different worker or boot bundle")
    print(json.dumps({"outbound_arrays": arrays["checks"]}), flush=True)
    after = hashes()
    changed = [path for path in before if before[path] != after[path]]
    if changed:
        raise ValueError(f"worker inputs or artifacts changed during the run: {changed}")
    print(json.dumps({"worker": before, "passed": cases,
                      "resume": resume,
                      "sqlite_vfs": {"sha256": probe_hash, "passed": sync_cases,
                                     "reads": reads, "object_reads": object_reads}}, indent=2))


def verify_queries(phases, *, eager=False, reopened=False):
    """Keep manifest checks independent of the number of rows faulted."""
    tables = {"manifest", "slot_pages", "chunk_exts", "free_segs"}
    for name, phase in phases.items():
        queries = phase.get("queries")
        if (not isinstance(queries, dict) or set(queries) != tables or
                any(type(n) is not int or n < 0 for n in queries.values())):
            raise ValueError(f"invalid SQLite query counts for {name}")
        if name == "ready":
            # Open, session manifest, small state and first point read.
            # Standalone workers also look for migrations.
            if not 0 < queries["manifest"] <= (5 if eager else 4):
                raise ValueError("missing or repeated manifest queries at ready")
            if not queries["slot_pages"] or not queries["chunk_exts"] or (
                    not reopened and not queries["free_segs"]):
                raise ValueError("missing point read control at ready")
        elif name != "checkpoint" and queries["manifest"]:
            raise ValueError(f"repeated manifest query during {name}")


def verify_reads(rows):
    """Reject missing observations or an apparent gain from deferring a full scan."""
    if [row["payload_bytes"] for row in rows] != [16 * 1024**2, 100 * 1024**2]:
        raise ValueError("expected 16 and 100 MiB SQLite read controls")
    for row in rows:
        payload = row["payload_bytes"]
        if row["standalone"]["ready"]["requested_bytes"] < payload:
            raise ValueError("missing eager read control")
        verify_queries(row["standalone"], eager=True)
        for cycle, phases in (
            ("idle", {"ready", "close"}),
            ("small_update", {"ready", "scalar_delivery", "sparse_edit", "checkpoint", "close"}),
            ("reopen", {"ready", "verify_bytes", "close"}),
        ):
            actual = row[cycle]
            if set(actual) != phases or actual["ready"]["requested_bytes"] <= 0:
                raise ValueError(f"missing read observations for {cycle}")
            counts = [phase["requested_bytes"] for phase in actual.values()]
            if min(counts) < 0 or sum(counts) >= payload // 8:
                raise ValueError(f"excess or inconsistent reads for {cycle}")
            verify_queries(actual, reopened=cycle == "reopen")


def verify_objects(rows):
    """Require read measurements for both object shapes and restore modes."""
    if [row.get("shape") if isinstance(row, dict) else None for row in rows] != ["head", "array"]:
        raise ValueError("expected head and array SQLite object read controls")
    for row in rows:
        shape = row["shape"]
        count = row.get("count")
        database_bytes = row.get("database_bytes")
        if type(count) is not int or count != 100_000:
            raise ValueError(f"expected 100,000 objects for {shape}")
        if type(database_bytes) is not int or database_bytes <= 0:
            raise ValueError(f"missing database size for {shape}")
        for mode in ("standalone", "supervised"):
            actual = row.get(mode)
            if not isinstance(actual, dict) or set(actual) != {"ready", "marker", "close"}:
                raise ValueError(f"missing object read observations for {shape} {mode}")
            for name, phase in actual.items():
                if (not isinstance(phase, dict) or set(phase) != {"calls", "requested_bytes", "queries"}
                        or any(type(phase[key]) is not int or phase[key] < 0
                               for key in ("calls", "requested_bytes"))):
                    raise ValueError(f"invalid object read counts for {shape} {mode} {name}")
            verify_queries(actual, eager=mode == "standalone")
            if not actual["ready"]["calls"] or not actual["ready"]["requested_bytes"]:
                raise ValueError(f"missing object reads at ready for {shape} {mode}")


def verify_measurements(output):
    """Require both workloads and legacy controls without gating on wall time."""
    rows = [json.loads(line) for line in output.splitlines() if line.startswith("{")]
    expected = [(size, mode, "scalar") for size in (1, 16, 100)
                for mode in ("legacy", "incremental")]
    expected.extend((size, "incremental", "idle") for size in (16, 100))
    observed = [(row["payloadMiB"], row["mode"], row["workload"]) for row in rows]
    if sorted(observed) != sorted(expected):
        raise ValueError("missing or duplicate sleep/wake measurements")
    for row, (size, mode, workload) in zip(rows, observed):
        label = f"{size} MiB {mode} {workload}"
        verify_heap_copies(row, label, pairs=5 if mode == "legacy" else 0, device=False)


def verify_rust(output, name):
    if not re.search(rf"^test (?:\w+::)*{re.escape(name)} \.\.\. ok$", output, re.M):
        raise ValueError(f"missing Rust verdict: {name}")


def verify_transport(output):
    cases = [
        "inventory source chunks preserve UTF-16 boundaries",
        "workspace inventory bootstrap preserves identity and entries across restart",
        "workspace mailbox placement and history survive an ordinary restart",
        "journalLength counts in memory rather than rereading the journal",
        "reopening an intact journal syncs the file and directory once",
        "a failed journal file sync blocks a reopened journal until retry",
        "a failed journal directory sync blocks a reopened journal until retry",
        *[f"reopening {tail} retries after failed {phase} sync"
          for tail in ("partial object", "closing brace") for phase in ("scratch", "directory")],
        "a failed append blocks journal use until the acknowledged prefix is durable",
        "reconciles the journal base after failed truncate scratch sync",
        "reconciles the journal base after failed truncate directory sync",
        *[f"numbered journal append {scenario} ({tail})"
          for scenario in ("retries under the same lease", "recovers after restart")
          for tail in ("no write", "partial object", "closing brace", "complete line")],
        "per-worker timings measure settled operations without queue wait",
        "per-worker timings count each failed attempt and retry",
        "a detached worker remains pending until termination succeeds",
        "a crash that clears before the bound is retried, delivered and forgotten",
        "a host that stands down forgives the crash whose retry it cancels",
        "worker timing rows follow transport lifetime across retirement and restart",
        "incremental sleep preserves a clean cut-zero snapshot and checkpoints deliveries",
        "incremental sleep preserves the checkpoint promoted on wake",
        "startup resumes healthy journal work despite a newly quarantined worker",
        "incremental cadence advances the cut with the same incarnation",
        "closing the transport leaves the journal for in-flight output it dropped",
        "the first snapshot publishes only after success",
        "restart before commit selects the matching cut before replay",
        "restart after commit selects the matching cut before replay",
        "uncertain metadata publication waits for exit before reopening",
        "a failed intent write never asks the worker to commit",
        "an unknown checkpoint token fails closed before replay",
        *[f"restart rejects a checkpoint intent with a {invalid}" for invalid in (
            "repeated predecessor token", "different heap reference",
            "malformed successor token", "missing published predecessor",
        )],
    ]
    reports = re.split(r"^TAP version 13$", output, flags=re.M)[1:]
    if len(reports) != 3:
        raise ValueError("expected a TAP report for each of the three SES configurations")
    for report in reports:
        verify_tap(report, cases)


def verify_tap(output, cases):
    for case in cases:
        matches = re.findall(rf"^ok \d+ - (?:.* › )?{re.escape(case)}$", output, re.M)
        if len(matches) != 1:
            raise ValueError(f"expected one passing integration verdict: {case}")
