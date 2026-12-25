"""Negative controls for the native inventory and evidence observer."""

import copy
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import recovery
import workflow


def query_counts(ready=False):
    return {"manifest": 4 if ready else 0, "slot_pages": 7 if ready else 0,
            "chunk_exts": 3 if ready else 0, "free_segs": 1 if ready else 0}


def checkpoint_measurements():
    rows = []
    cases = [(size, mode, "scalar") for size in (1, 16, 100)
             for mode in ("legacy", "incremental")]
    cases.extend((size, "incremental", "idle") for size in (16, 100))
    for size, mode, workload in cases:
        image_bytes = size * 1024**2 + 4096
        samples = []
        if mode == "legacy":
            for delta in (4096, 8192, 4096, 0, 16384):
                samples.extend([
                    {"phase": "snapshot", "bytes": str(image_bytes + delta)},
                    {"phase": "wake", "bytes": str(image_bytes + delta)},
                ])
        rows.append({
            "payloadMiB": size, "mode": mode, "workload": workload, "imageBytes": image_bytes,
            "heapCopies": len(samples), "heapHashes": len(samples), "heapCopySamples": samples,
        })
    return rows


class InventoryTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.inventory = workflow.read_json(workflow.NATIVE / "ownership.json")
        cls.recipe = workflow.native_recipe()
        cls.current = workflow.current_sources()

    def test_unowned_source(self):
        current = self.current | {"rust/engine/ironhorse-vm/src/unowned.rs"}
        with self.assertRaisesRegex(workflow.GateError, "unowned paths"):
            workflow.audit_inventory(self.inventory, current)

    def test_missing_owned_source(self):
        owned = next(iter(self.inventory["owned_paths"]))
        with self.assertRaisesRegex(workflow.GateError, "baseline production paths missing"):
            workflow.audit_inventory(self.inventory, self.current - {owned})

    def test_narrowed_baseline(self):
        inventory = copy.deepcopy(self.inventory)
        omitted = next(iter(inventory["owned_paths"]))
        del inventory["owned_paths"][omitted]
        with self.assertRaisesRegex(workflow.GateError, "narrowed baseline"):
            workflow.audit_inventory(inventory, self.current - {omitted})

    def test_changed_inherited_file(self):
        changed = next(iter(self.inventory["inherited_unmapped"]))
        read_bytes = Path.read_bytes

        def changed_read(path):
            return b"changed" if path == workflow.ROOT / changed else read_bytes(path)

        with patch.object(Path, "read_bytes", changed_read):
            with self.assertRaisesRegex(workflow.GateError, "changed unmapped production"):
                workflow.audit_inventory(self.inventory, self.current)

    def test_zero_mapped_paths(self):
        inventory = copy.deepcopy(self.inventory)
        inventory["inherited_unmapped"].update({
            path: mapping["baseline_blob"] for path, mapping in inventory["owned_paths"].items()
            if "baseline_blob" in mapping
        })
        inventory["owned_paths"].clear()
        with self.assertRaisesRegex(workflow.GateError, "ownership mapping disagree"):
            workflow.audit_recipe(self.recipe, inventory["owned_paths"])

    def test_empty_recipe(self):
        recipe = copy.deepcopy(self.recipe)
        recipe["smoke"].clear()
        for obligation in recipe["requirements"].values():
            if "smoke" in obligation:
                obligation["smoke"].clear()
        with self.assertRaisesRegex(workflow.GateError, "required inherited smoke"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_missing_named_test(self):
        recipe = copy.deepcopy(self.recipe)
        recipe["smoke"]["native-semantics"]["case"] = "missing_test_name"
        with self.assertRaisesRegex(workflow.GateError, "named smoke test missing"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_sources_and_helpers_in_fingerprint(self):
        paths = workflow.tracked_inputs()
        self.assertTrue({witness["source"] for witness in self.recipe["smoke"].values()} <= paths)
        self.assertIn("rust/endo/ironhorse-store-sqlite/tests/common/mod.rs", paths)
        self.assertIn("rust/engine/workflow/tools/specgraph.ts", paths)
        for mode in workflow.MODES:
            for witness in self.recipe[mode].values():
                self.assertTrue(workflow.witness_paths(witness) <= paths | self.current)

    def test_missing_pilot_witness(self):
        recipe = copy.deepcopy(self.recipe)
        del recipe["pilot"]["sqlite-large"]
        with self.assertRaisesRegex(workflow.GateError, "required pilot controls missing"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_missing_primitive_witness(self):
        recipe = copy.deepcopy(self.recipe)
        del recipe["primitives"]["sqlite-rollback"]
        with self.assertRaisesRegex(workflow.GateError, "required primitives controls missing"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_primitive_witness_mapping(self):
        recipe = copy.deepcopy(self.recipe)
        recipe["requirements"]["IH-NATIVE-ROLLBACK-1"]["primitives"] = ["sqlite-rollback"]
        with self.assertRaisesRegex(workflow.GateError, "mapped differently"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_mismatched_primitive_witness(self):
        recipe = copy.deepcopy(self.recipe)
        recipe["primitives"]["sqlite-rollback"] = recipe["primitives"]["memory-rollback"]
        with self.assertRaisesRegex(workflow.GateError, "primitive witness configuration changed"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])


class RecoveryTests(unittest.TestCase):
    def test_worker_source_is_required(self):
        recipe = recovery.load()
        for groups in recipe["requirements"].values():
            groups["sources"].pop("rust/thixotrope-ironhorse-worker/src/main.rs", None)
        with self.assertRaisesRegex(ValueError, "unmapped worker sources"):
            recovery.audit(recipe)

    def test_both_bundles_are_required(self):
        recipe = recovery.load()
        recipe["requirements"]["IH-RECOVERY-BOOT-1"]["bundles"].clear()
        with self.assertRaisesRegex(ValueError, "incorrect boot bundles"):
            recovery.audit(recipe)

    def test_frame_and_text_require_both_bundles(self):
        for req in ("IH-RECOVERY-FRAME-1", "IH-RECOVERY-TEXT-1"):
            for bundle in ("boot.js", "worker-peer.js"):
                with self.subTest(req=req, bundle=bundle):
                    recipe = recovery.load()
                    del recipe["requirements"][req]["bundles"][
                        f"packages/thixotrope/dist-ironhorse/{bundle}"]
                    with self.assertRaisesRegex(ValueError, "incorrect boot bundles"):
                        recovery.audit(recipe)

    def test_every_location_in_a_recovery_file_is_checked(self):
        recipe = recovery.load()
        sources = recipe["requirements"]["IH-RECOVERY-INPUT-1"]["sources"]
        path = "packages/thixotrope/src/store/store-fs.js"
        first, second = "appendJournal: entry =>", "const reopenJournal ="
        self.assertEqual(list(recovery.anchors({path: [first, second]})),
                         [(path, first), (path, second)])
        for invalid in ([], [first, first], [first, None], [first, "  "], [first, [second]]):
            with self.subTest(invalid=invalid), self.assertRaisesRegex(ValueError, "invalid recovery anchors"):
                sources[path] = invalid
                recovery.audit(recipe)
        for bad in ("const noSuchJournalOperation =", "journalPath"):
            sources[path] = [first, bad]
            with self.subTest(bad=bad), self.assertRaisesRegex(ValueError, "expected one sources anchor"):
                recovery.audit(recipe)

    def test_stale_anchor(self):
        recipe = recovery.load()
        recipe["requirements"]["IH-RECOVERY-CUT-1"]["sources"][
            "rust/thixotrope-ironhorse-worker/src/main.rs"] = "fn missing_anchor("
        with self.assertRaisesRegex(ValueError, "expected one sources anchor"):
            recovery.audit(recipe)

    def test_policy_needs_production_callers(self):
        recipe = recovery.load()
        del recipe["callers"]["IH-POLICY-STOP-1"]
        with self.assertRaisesRegex(ValueError, "policy caller inventory"):
            recovery.audit(recipe)

    def test_scalar_results_cannot_substitute_for_idle_wakes(self):
        output = "\n".join(json.dumps(row) for row in checkpoint_measurements()
                           if row["workload"] == "scalar")
        with self.assertRaisesRegex(ValueError, "missing or duplicate"):
            recovery.verify_measurements(output)

    def test_host_snapshots_may_change_heap_length(self):
        rows = checkpoint_measurements()
        recovery.verify_measurements("\n".join(map(json.dumps, rows)))

    def test_host_wakes_must_match_the_preceding_snapshot(self):
        for index, update, message in (
            (0, {"phase": "wake"}, "expected phase snapshot"),
            (1, {"bytes": str(1024**2 + 4096)}, "wake must copy the published heap length"),
            (9, {"bytes": str(1024**2 + 8192)}, "wake must copy the published heap length"),
        ):
            with self.subTest(index=index, update=update):
                rows = checkpoint_measurements()
                rows[0]["heapCopySamples"][index].update(update)
                with self.assertRaisesRegex(ValueError, message):
                    recovery.verify_measurements("\n".join(map(json.dumps, rows)))

    def test_host_copy_controls_and_counts(self):
        for index, field, invalid, message in (
            (0, "heapHashes", 9, "expected heapHashes=10"),
            (0, "heapCopySamples", [], "expected 10 heap copy samples"),
            (1, "heapCopies", 1, "expected heapCopies=0"),
            (-1, "heapCopySamples", [{"phase": "wake", "bytes": "104865792"}],
             "expected 0 heap copy samples"),
        ):
            with self.subTest(index=index, field=field):
                rows = checkpoint_measurements()
                rows[index][field] = invalid
                with self.assertRaisesRegex(ValueError, message):
                    recovery.verify_measurements("\n".join(map(json.dumps, rows)))

    def test_read_gate_rejects_a_deferred_scan_or_a_missing_control(self):
        def cycle(*operations):
            return {key: {"requested_bytes": 4096 if key == "ready" else 0,
                          "queries": query_counts(key == "ready")}
                    for key in ("ready", *operations, "close")}

        rows = [{
            "payload_bytes": size,
            "standalone": {"ready": {"requested_bytes": size, "queries": query_counts(True)}},
            "idle": cycle(),
            "small_update": cycle("scalar_delivery", "sparse_edit", "checkpoint"),
            "reopen": cycle("verify_bytes"),
        } for size in (16 * 1024**2, 100 * 1024**2)]
        recovery.verify_reads(rows)
        with self.assertRaisesRegex(ValueError, "16 and 100"):
            recovery.verify_reads(rows[:1])
        for cycle_name, operation in (("small_update", "sparse_edit"), ("idle", "close"),
                                      ("reopen", "verify_bytes")):
            changed = copy.deepcopy(rows)
            changed[1][cycle_name][operation]["requested_bytes"] = changed[1]["payload_bytes"]
            with self.assertRaisesRegex(ValueError, "excess or inconsistent"):
                recovery.verify_reads(changed)
        del rows[0]["small_update"]["scalar_delivery"]
        with self.assertRaisesRegex(ValueError, "missing read observations"):
            recovery.verify_reads(rows)

    def test_query_gate_rejects_missing_trace_and_repeated_lookups(self):
        for field, count, phase in (
                ("manifest", 0, "ready"), ("manifest", 1185, "ready"),
                ("manifest", 1, "marker"), ("slot_pages", 0, "ready"),
                ("chunk_exts", 0, "ready"), ("free_segs", 0, "ready"),
                ("free_segs", True, "marker"), ("slot_pages", -1, "marker")):
            phases = {"ready": {"queries": query_counts(True)}, "marker": {"queries": query_counts()}}
            phases[phase]["queries"][field] = count
            with self.subTest(field=field, count=count, phase=phase):
                with self.assertRaisesRegex(ValueError, "manifest|point read|query counts"):
                    recovery.verify_queries(phases)
        with self.assertRaisesRegex(ValueError, "query counts"):
            recovery.verify_queries({"ready": {}})

    def test_object_read_gate_requires_both_shapes_and_complete_counts(self):
        rows = [{
            "shape": shape,
            "count": 100_000,
            "database_bytes": 4096,
            **{mode: {
                "ready": {"calls": 9, "requested_bytes": 36_864, "queries": query_counts(True)},
                "marker": {"calls": 0, "requested_bytes": 0, "queries": query_counts()},
                "close": {"calls": 0, "requested_bytes": 0, "queries": query_counts()},
            } for mode in ("standalone", "supervised")},
        } for shape in ("head", "array")]
        recovery.verify_objects(rows)
        with self.assertRaisesRegex(ValueError, "head and array"):
            recovery.verify_objects(rows[:1])
        bad = copy.deepcopy(rows)
        del bad[0]["supervised"]["marker"]
        with self.assertRaisesRegex(ValueError, "missing object read observations"):
            recovery.verify_objects(bad)
        bad = copy.deepcopy(rows)
        del bad[1]["standalone"]["close"]["requested_bytes"]
        with self.assertRaisesRegex(ValueError, "invalid object read counts"):
            recovery.verify_objects(bad)
        rows[1]["standalone"]["close"]["calls"] = -1
        with self.assertRaisesRegex(ValueError, "invalid object read counts"):
            recovery.verify_objects(rows)
        rows[1]["standalone"]["close"]["calls"] = 0
        rows[1]["supervised"]["ready"]["calls"] = 0
        with self.assertRaisesRegex(ValueError, "missing object reads at ready"):
            recovery.verify_objects(rows)

    def test_missing_transport_verdict(self):
        with self.assertRaisesRegex(ValueError, "expected a TAP report"):
            recovery.verify_transport("TAP version 13\n" * 2)
        with self.assertRaisesRegex(ValueError, "expected one passing"):
            recovery.verify_transport("TAP version 13\n" * 3)

    def test_worker_verdict(self):
        passing = "ok 1 - reliability › lost reply"
        recovery.verify_tap(passing, ["lost reply"])
        for output in ("", "not " + passing, passing + " # SKIP", passing + "\n" + passing):
            with self.assertRaisesRegex(ValueError, "expected one passing"):
                recovery.verify_tap(output, ["lost reply"])


class ObservationTests(unittest.TestCase):
    def setUp(self):
        self.recipe = workflow.native_recipe()
        self.witness = self.recipe["smoke"]["native-semantics"]

    def test_filtered_test(self):
        output = "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored;"
        with self.assertRaisesRegex(workflow.GateError, "exactly one test"):
            workflow.verdict(self.witness, output, 0)

    def test_ignored_test(self):
        output = f"running 1 test\ntest {self.witness['case']} ... ignored"
        with self.assertRaisesRegex(workflow.GateError, "passing test verdict missing"):
            workflow.verdict(self.witness, output, 0)

    def test_wrong_test(self):
        output = "running 1 test\ntest different_name ... ok"
        with self.assertRaisesRegex(workflow.GateError, "passing test verdict missing"):
            workflow.verdict(self.witness, output, 0)

    def test_pilot_library_artifact_requires_test_profile(self):
        witness = self.recipe["pilot"]["vm-work"]
        args = workflow.cargo_test(witness)
        self.assertIn("--lib", args)
        self.assertIn("--release", args)
        self.assertEqual(args[-3:], ["--exact", "--ignored", "--show-output"])
        with tempfile.TemporaryDirectory() as temp:
            executable = Path(temp) / "ironhorse_vm"
            executable.write_bytes(b"test executable")
            artifact = {
                "reason": "compiler-artifact",
                "package_id": "ironhorse-vm",
                "executable": str(executable),
                "manifest_path": str(workflow.ROOT / workflow.VM / "Cargo.toml"),
                "features": ["consensus", "deterministic-math"],
                "profile": {"test": True},
                "target": {
                    "kind": ["lib"],
                    "name": witness["suite"],
                    "src_path": str(workflow.ROOT / witness["target_source"]),
                },
            }
            result = (f"\nrunning 1 test\ntest {witness['case']} ... ok\n"
                      "test result: ok. 1 passed; 0 failed; 0 ignored;")
            observed = workflow.verdict(witness, json.dumps(artifact) + result, 0)
            self.assertEqual(observed["executable_sha256"], workflow.digest(executable))
            artifact["features"] = []
            with self.assertRaisesRegex(workflow.GateError, "native consensus profile"):
                workflow.verdict(witness, json.dumps(artifact) + result, 0)
            artifact["profile"]["test"] = False
            with self.assertRaisesRegex(workflow.GateError, "exact Cargo test artifact"):
                workflow.verdict(witness, json.dumps(artifact) + result, 0)

    def test_changed_input_digest(self):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp)
            (output / "observation.json").write_text(json.dumps({"inputs": "prior"}))
            with patch.object(workflow, "fingerprint", return_value="changed"):
                with self.assertRaisesRegex(workflow.GateError, "observation inputs changed"):
                    workflow.verify(output, self.recipe)


if __name__ == "__main__":
    unittest.main()
