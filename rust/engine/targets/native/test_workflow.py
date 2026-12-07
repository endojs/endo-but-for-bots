"""Negative controls for the native inventory and evidence observer."""

import copy
import json
import re
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import workflow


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

    def test_unowned_adapter_source(self):
        current = self.current | {"rust/endo/src/ironhorse_unowned.rs"}
        with self.assertRaisesRegex(workflow.GateError, "unowned paths"):
            workflow.audit_inventory(self.inventory, current)

    def test_prospective_source_requires_production_ownership(self):
        path = "rust/engine/ironhorse-vm/src/trial_map.rs"
        stale = copy.deepcopy(self.inventory)
        self.assertIn(path, stale["owned_paths"])
        stale["review_paths"][path] = dict(stale["owned_paths"].pop(path), scope="prospective-source")
        with self.assertRaisesRegex(workflow.GateError, "unowned paths"):
            workflow.audit_inventory(stale, self.current)

    def test_numeric_map_plan_keeps_the_matrix_separate(self):
        for requirement in workflow.MAP_PILOT_REQUIREMENTS:
            obligation = self.recipe["requirements"][requirement]
            self.assertEqual(obligation["map_plan"]["status"], "planned")
            self.assertTrue({"smoke", "pilot", "delivery"}.isdisjoint(obligation))
            self.assertEqual(obligation["map_plan"]["manual_matrix"]["status"], "known-red")
        self.assertEqual(self.recipe["requirements"]["IH-MAP-EDIT-1"]["map_plan"]["status"],
                         "deferred")

    def test_numeric_map_plan_refuses_executable_registration(self):
        read_json = workflow.read_json

        def altered_plan(path):
            recipe = read_json(path)
            if path == workflow.NATIVE / workflow.MAP_PLAN:
                recipe["requirements"]["IH-WAKE-POINT-1"]["pilot"] = ["prospective-case"]
            return recipe

        with patch.object(workflow, "read_json", altered_plan):
            with self.assertRaisesRegex(workflow.GateError, "cannot register a witness"):
                workflow.native_recipe()

    def test_reclamation_impact_includes_native_witnesses(self):
        req = "IH-RECLAIM-ATOMIC-1"
        affected = workflow.impact(req, self.inventory, self.recipe)["requirements"][req]
        self.assertEqual(set(affected["map_controls"]), workflow.RECLAMATION_CASES[req])
        self.assertIn("rust/endo/tests/ironhorse_reclamation_crash.rs", affected["review_paths"])

    def test_numeric_map_plan_impact(self):
        path = "rust/engine/ironhorse-vm/src/value.rs"
        result = workflow.impact(path, self.inventory, self.recipe)
        self.assertIn("IH-WAKE-POINT-1", result["direct"])
        point = result["requirements"]["IH-WAKE-POINT-1"]
        self.assertEqual(point["map_plan"]["status"], "planned")
        self.assertEqual(point["pilot_witness"], {})
        self.assertIn(path, point["owned_paths"])
        self.assertIn("value::dirty_tests::point_slot_fault_isolates_reads_from_neighbor_records",
                      point["map_controls"])
        prospective = "rust/engine/ironhorse-vm/src/trial_map.rs"
        self.assertIn(prospective, point["owned_paths"])

    def test_m5_plan_refuses_wrong_reverse_mapping_or_executable_case(self):
        read_json = workflow.read_json
        for invalid_field in ("reverse_areas", "cases"):
            with self.subTest(invalid_field=invalid_field):
                def altered_plan(path):
                    recipe = read_json(path)
                    if path.name == "native-aot-trial.json":
                        if invalid_field == "reverse_areas":
                            recipe["reverse_areas"]["loader"].remove("A0-literal-wire")
                        else:
                            recipe["cases"]["A0-literal-wire"]["command"] = ["cargo", "test"]
                    return recipe

                with patch.object(workflow, "read_json", altered_plan):
                    with self.assertRaisesRegex(workflow.GateError, "invalid"):
                        workflow.native_recipe()

    def test_m5_plan_refuses_missing_ownership_edge(self):
        inventory = copy.deepcopy(self.inventory)
        path = "rust/engine/ironhorse-vm/src/aot.rs"
        mapping = inventory["owned_paths"].get(path) or inventory["review_paths"][path]
        mapping["requirements"].remove("IH-AOT-VERIFY-1")
        with self.assertRaisesRegex(workflow.GateError, "M5 planning paths"):
            workflow.audit_recipe(self.recipe, inventory["owned_paths"], (),
                                  inventory["review_paths"])

    def test_m5_plan_impact(self):
        loader = "rust/engine/ironhorse-vm/src/aot.rs"
        restart = "native-compartment-restart-trial"
        requirement = "IH-AOT-RESTORE-1"
        result = workflow.impact(requirement, self.inventory, self.recipe)
        obligation = result["requirements"][requirement]
        self.assertIn(loader, obligation["owned_paths"] | obligation["review_paths"])
        self.assertEqual(obligation["pilot_witness"], {})
        self.assertIn("R3-verified-bytes", obligation["m5_plans"][restart]["cases"])
        for path in (loader, "rust/engine/ironhorse-vm/src/opcode.rs"):
            with self.subTest(path=path):
                result = workflow.impact(path, self.inventory, self.recipe)
                self.assertIn(requirement, result["direct"])
                self.assertIn("R3-verified-bytes", result["planned_cases"][restart])
                self.assertNotIn("R3-pending-finally", result["planned_cases"][restart])

    def test_selective_array_restore_and_sqlite_controls_are_mapped(self):
        restart = "native-compartment-restart-trial"
        sqlite = "rust/endo/ironhorse-store-sqlite/src"
        result = workflow.impact(f"{sqlite}/array_projection.rs", self.inventory, self.recipe)
        self.assertIn("IH-AOT-RESTORE-1", result["direct"])
        observation = result["observed_cases"][restart]["R3-selective-arrays"]
        self.assertEqual(observation, {
            "witness": "targets/native/fixtures/native-selective-arrays/run.py",
            "evidence": "targets/native/evidence/m4/selective-arrays.md",
        })
        result = workflow.impact(f"{sqlite}/indexed_array.rs", self.inventory, self.recipe)
        self.assertIn("IH-WAKE-POINT-1", result["direct"])
        self.assertIn("IH-MAP-PUBLISH-1", result["direct"])
        for name in workflow.MAP_CONTROL_SUITES["indexed-array-unit"]:
            witness = self.recipe["map_controls"][name]
            self.assertEqual(witness["source"], f"{sqlite}/indexed_array.rs")
            self.assertEqual(workflow.cargo_test(witness)[-4:], ["--lib", name, "--", "--exact"])

    def test_indexed_matrix_refuses_incomplete_or_scale_dependent_reports(self):
        rows = [dict(case=case, size=size, raw=41, slotReads=8)
                for size in (1024, 1_000_000)
                for case in ("first", "middle", "last", "sample", "gap", "outside", "plain")]

        def check(reports):
            workflow.require_indexed_matrix("\n".join("M4P1 " + json.dumps(r) for r in reports))

        check(rows)
        for altered in ([], rows[:-1], rows + rows[:1], rows[:-1] + rows[:1],
                        [*rows[:-1], dict(rows[-1], raw=42)],
                        [*rows[:-1], dict(rows[-1], slotReads=1_000_000)]):
            with self.assertRaises(workflow.GateError):
                check(altered)

    def test_mutable_matrix_refuses_drift_and_missing_observations(self):
        rows = [
            dict(size=n, case=case, raw=19 + (8 * n if case == "clear" else 0),
                 slotReads=8, logicalBytes=3, steps=2, ordered=0, projections=0, traced=0,
                 scans=0, keys=keys, rows=reads, puts=puts, deletes=deletes,
                 entryWrites=puts + deletes, headerWrites=headers,
                 controlWrites=controls, mapBytes=payload)
            for n in (1024, 1_000_000)
            for case, keys, reads, puts, deletes, headers, controls, payload in (
                ("replace", 1, 1, 1, 0, 0, 0, 65), ("delete", 1, 1, 0, 1, 1, 1, 56),
                ("insert", 1, 0, 1, 0, 1, 1, 97), ("clear", 0, 0, 0, 0, 1, 0, 32),
                ("reuse", 1, 0, 1, 0, 1, 1, 97))
        ]

        def check(reports):
            workflow.require_mutable_matrix("\n".join("M4P2 " + json.dumps(r) for r in reports))

        check(rows)
        for altered in (rows[:-1], rows + rows[:1], rows[:-1] + rows[:1],
                        [*rows[:-2], dict(rows[-2], raw=19), rows[-1]],
                        [dict(rows[0], rows=2), *rows[1:]],
                        [dict(rows[0], traced=True), *rows[1:]],
                        [*rows[:-1], dict(rows[-1], mapBytes=96)],
                        [*rows[:-1], dict(rows[-1], slotReads=999_999)]):
            with self.assertRaises(workflow.GateError):
                check(altered)

    def test_cursor_matrix_checks_seeks_at_both_scales(self):
        rows = [
            dict(size=size, case=case, ordered=ordered, rows=reads, writes=writes,
                 keys=512 if case == "delete" else 0, trace=0, scans=0,
                 projections=1024 if case == "delete" else 0,
                 raw=20 + (8 * size if case == "clear" else 0),
                 slots=50, steps=100, logicalBytes=2000)
            for size in (1024, 1_000_000)
            for case, ordered, reads, writes in (
                ("create", 0, 0, 0), ("first", 2, 2, 0), ("delete", 1025, 513, 512),
                ("gap", 1, 1, 0), ("clear", 0, 0, 1), ("retired", 1, 1, 0),
                ("done", 0, 0, 0))
        ]

        def check(reports):
            workflow.require_cursor_matrix("\n".join("M4C1 " + json.dumps(r) for r in reports))

        check(rows)
        for altered in (rows[:-1], rows + rows[:1], rows[:-1] + rows[:1],
                        [*rows[:-1], dict(rows[-1], ordered=1)],
                        [dict(rows[0], scans=False), *rows[1:]],
                        [*rows[:2], dict(rows[2], projections=1023), *rows[3:]],
                        [*rows[:-1], dict(rows[-1], slots=1_000_000)],
                        [*rows[:-2], dict(rows[-2], raw=1), rows[-1]]):
            with self.assertRaises(workflow.GateError):
                check(altered)

    def test_reference_matrix_checks_bodies_and_alias_only_reopen(self):
        rows = []
        for size in (1024, 1_000_000):
            sample = 0x57461 % size
            for case, index in (("first", 0), ("middle", size // 2), ("last", size - 1),
                                ("sample", sample), ("miss", None), ("plain", None),
                                ("edit", sample), ("alias", sample)):
                hit = index is not None and case != "alias"
                marker = [0] if case == "miss" else []
                if index is not None:
                    n = workflow.reference_marker(index) + int(case in ("edit", "alias"))
                    marker = list((n & 0xffffffff).to_bytes(4, "little"))
                rows.append(dict(size=size, case=case, raw=30, slotReads=80, steps=200,
                                 logicalBytes=2000, keys=int(hit or case == "miss"),
                                 rows=int(hit), kindReads=2 * int(hit), kindRows=2 * int(hit),
                                 order=0, scans=0, headerWrites=0, entryWrites=0, retire=0,
                                 trace=0, puts=0, deletes=0, mapBytes=0, controlWrites=0,
                                 marker=marker,
                                 selected=[index] if hit else [],
                                 referenceKinds=[4 * index, 4 * index + 2] if hit else [],
                                 bodies=[] if index is None else [4 * index + 2, 4 * index + 3]))

        def check(reports):
            workflow.require_reference_matrix("\n".join("M4R1 " + json.dumps(r) for r in reports))

        check(rows)
        for altered in (rows[:-1], rows + rows[:1], rows[:-1] + rows[:1],
                        [dict(rows[0], kindReads=3), *rows[1:]],
                        [dict(rows[0], bodies=[0, 2, 3]), *rows[1:]],
                        [dict(rows[0], referenceKinds=[False, 2]), *rows[1:]],
                        [*rows[:-1], dict(rows[-1], keys=1)],
                        [*rows[:-1], dict(rows[-1], marker=rows[11]["marker"])],
                        [*rows[:-1], dict(rows[-1], slotReads=1000000)]):
            with self.assertRaises(workflow.GateError):
                check(altered)

    def test_map_controls_refuse_missing_case(self):
        recipe = copy.deepcopy(self.recipe)
        del recipe["map_controls"]["conversion_is_explicit_and_records_are_addressable"]
        with self.assertRaisesRegex(workflow.GateError, "required Map controls missing"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_map_controls_refuse_duplicate_suite_membership(self):
        suites = copy.deepcopy(workflow.MAP_CONTROL_SUITES)
        suites["ironhorse_reclamation"].add(workflow.COMBINED_HISTORY_SMALL)
        with patch.object(workflow, "MAP_CONTROL_SUITES", suites):
            with self.assertRaisesRegex(workflow.GateError, "exactly one suite"):
                workflow.audit_recipe(
                    self.recipe, self.inventory["owned_paths"], review=self.inventory["review_paths"]
                )

    def test_map_controls_refuse_feature_drift(self):
        name = "conversion_is_explicit_and_records_are_addressable"
        control = copy.deepcopy(self.recipe["map_controls"][name])
        control["features"] = []
        with self.assertRaisesRegex(workflow.GateError, "Map control configuration changed"):
            workflow.audit_witnesses({"map_controls": {name: control}}, "map_controls")

    def test_historical_map_controls_are_pinned(self):
        name = "conversion_is_explicit_and_records_are_addressable"
        witness = self.recipe["map_controls"][name]
        self.assertEqual(witness["revision"], workflow.V38_REVISION)
        self.assertEqual(workflow.cargo_test(witness)[:5],
                         ["cargo", "+1.91.1", "test", "--locked", "--manifest-path"])
        for revision in (None, workflow.BASELINE):
            with self.subTest(revision=revision):
                altered = dict(witness)
                if revision is None:
                    del altered["revision"]
                else:
                    altered["revision"] = revision
                with self.assertRaisesRegex(workflow.GateError, "Map control configuration changed"):
                    workflow.audit_witnesses({"map_controls": {name: altered}}, "map_controls")
        for name in workflow.V38_READER_CONTROLS:
            with self.subTest(name=name):
                self.assertNotIn("revision", self.recipe["map_controls"][name])

    def test_removed_adapter_from_scan(self):
        missing = "rust/endo/src/ironhorse_engine.rs"
        self.assertIn(missing, self.current)
        with self.assertRaisesRegex(workflow.GateError, "baseline production paths missing"):
            workflow.audit_inventory(self.inventory, self.current - {missing})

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
            if mapping.get("baseline_blob") is not None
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
            workflow.audit_recipe(
                recipe, self.inventory["owned_paths"], review=self.inventory["review_paths"]
            )

    def test_sources_and_helpers_in_fingerprint(self):
        paths = workflow.tracked_inputs()
        self.assertTrue({witness["source"] for witness in self.recipe["smoke"].values()} <= paths)
        self.assertIn("rust/endo/ironhorse-store-sqlite/tests/common/mod.rs", paths)
        for witness in self.recipe["pilot"].values():
            self.assertIn(witness["source"], paths | self.current)
            self.assertTrue(set(witness.get("helpers", [])) <= paths)
        for witness in self.recipe["delivery"].values():
            self.assertTrue(workflow.witness_paths(witness) <= paths | self.current)
        for name, witness in self.recipe["map_controls"].items():
            with self.subTest(case=name):
                self.assertEqual(workflow.witness_paths(witness) - (paths | self.current), set())

    def test_endo_fingerprint_covers_embedded_cross_package_fixtures(self):
        included = {
            path
            for source in (workflow.ROOT / "rust/endo/src").rglob("*.rs")
            for path in re.findall(r'"/\.\./\.\./(packages/[^"\n]+)"', source.read_text())
        }
        self.assertEqual(included, workflow.ENDO_LIB_TEST_FIXTURES)
        tracked = workflow.command(["git", "ls-files", "-z", "--", *sorted(included)]).split("\0")
        self.assertEqual(included, set(tracked) - {""})

    def test_endo_fixture_change_invalidates_only_endo_observations(self):
        fixture = min(workflow.ENDO_LIB_TEST_FIXTURES)
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp) / "checkout"
            output = Path(temp) / "observation"
            output.mkdir()
            for path in workflow.ENDO_LIB_TEST_FIXTURES | workflow.DELIVERY_GENERATED:
                source = root / path
                source.parent.mkdir(parents=True, exist_ok=True)
                source.write_text("input")
            with (
                patch.object(workflow, "ROOT", root),
                patch.object(workflow, "current_sources", return_value=set()),
                patch.object(workflow, "tracked_inputs", return_value=set()),
                patch.object(workflow, "command", return_value=""),
            ):
                modes = ("delivery", "map_controls")
                before = {mode: workflow.fingerprint(output, mode) for mode in workflow.MODES}
                for mode in modes:
                    self.assertEqual(
                        set(before[mode]["files"]),
                        workflow.ENDO_LIB_TEST_FIXTURES | workflow.DELIVERY_GENERATED,
                    )
                for mode in ("smoke", "pilot"):
                    self.assertEqual(before[mode]["files"], {})

                (root / fixture).write_text("changed fixture")
                for mode in modes:
                    with self.subTest(mode=mode):
                        (output / "observation.json").write_text(json.dumps({
                            "inputs": before[mode], mode: {},
                        }))
                        with self.assertRaisesRegex(workflow.GateError, "observation inputs changed"):
                            workflow.verify(output, {mode: {}}, mode)
                (root / fixture).unlink()
                for mode in modes:
                    with self.subTest(mode=mode):
                        missing = f"input missing: {re.escape(fixture)}"
                        with self.assertRaisesRegex(workflow.GateError, missing):
                            workflow.verify(output, {mode: {}}, mode)
                        attempt = output.with_name(mode)
                        with self.assertRaisesRegex(workflow.GateError, missing):
                            workflow.run(attempt, {mode: {}}, mode)
                        self.assertFalse(attempt.exists())
                for mode in ("smoke", "pilot"):
                    self.assertEqual(before[mode], workflow.fingerprint(output, mode))

    def test_missing_pilot_witness(self):
        recipe = copy.deepcopy(self.recipe)
        del recipe["pilot"]["sqlite-large"]
        with self.assertRaisesRegex(workflow.GateError, "required pilot controls missing"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_missing_delivery_witness(self):
        recipe = copy.deepcopy(self.recipe)
        del recipe["delivery"]["prefix_rollback"]
        with self.assertRaisesRegex(workflow.GateError, "required delivery controls missing"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_typed_sort_witness_requires_the_correct_obligation(self):
        recipe = copy.deepcopy(self.recipe)
        recipe["requirements"]["IH-ACC-RECEIPT-1"]["delivery"].remove(
            "typed_sort::price_and_fuel_matrix"
        )
        with self.assertRaisesRegex(workflow.GateError, "incorrect TypedArray sort witness mapping"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_combined_and_intrinsic_witnesses_require_the_correct_obligations(self):
        for req, name, label in (
            ("IH-DLV-ROLLBACK-1", workflow.COMBINED_MIXED_CASE, "combined discovery"),
            ("IH-DLV-IDENTITY-1", "ordinary_restore_checks_final_manifest", "recovery reserve"),
            ("IH-PUB-ATOMIC-1", "consumer_split_publication_crash", "publication crash"),
            ("IH-DLV-IDENTITY-1", sorted(workflow.INTRINSIC_RESTORE_CASES)[0],
             "intrinsic identity"),
        ):
            with self.subTest(name=name):
                recipe = copy.deepcopy(self.recipe)
                recipe["requirements"][req]["delivery"].remove(name)
                with self.assertRaisesRegex(workflow.GateError, f"incorrect {label} witness mapping"):
                    workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_delivery_feature_drift(self):
        recipe = {"delivery": {"prefix_rollback":
                  copy.deepcopy(self.recipe["delivery"]["prefix_rollback"])}}
        recipe["delivery"]["prefix_rollback"]["features"] = []
        with self.assertRaisesRegex(workflow.GateError, "Endo delivery configuration changed"):
            workflow.audit_witnesses(recipe, "delivery")

    def test_boundary_witness_retains_independent_and_runtime_inputs(self):
        for name in ("array_attributes::assignment_survives_publication",
                     workflow.ARRAY_INDEX_CASE,
                     workflow.PENDING_JSON_CASE,
                     workflow.COMBINED_MIXED_CASE,
                     sorted(workflow.COMBINED_CAPTURE_CASES)[0],
                     sorted(workflow.COMBINED_GUARD_CASES)[0],
                     sorted(workflow.INTRINSIC_CASES)[0],
                     "sort_s1::price_matrix",
                     "typed_sort::price_and_fuel_matrix",
                     *workflow.REACTION_PACKETS,
                     *workflow.HOST_ADMISSION_CASES,
                     *workflow.RELINK_CASES, workflow.RELINK_CONSUMER,
                     *workflow.RESTORE_RESERVE_REQUIREMENTS,
                     *workflow.FUNCTION_RESTORE_CASES,
                     "interp::natives::array::sort_s1_tests::scratch_lifetime"):
            witness = copy.deepcopy(self.recipe["delivery"][name])
            witness["helpers"].pop()
            with self.assertRaisesRegex(workflow.GateError, "configuration changed"):
                workflow.audit_witnesses({"delivery": {name: witness}}, "delivery")

    def test_sort_packet_detects_drift(self):
        workflow.audit_sort_packet()
        original = workflow.digest
        for name in ("interface.md", "native-sort-s1.md", "oracle.rs"):
            with self.subTest(name=name), patch.object(
                workflow, "digest", lambda path: "changed" if path.name == name else original(path)
            ), self.assertRaisesRegex(workflow.GateError, "S1 frozen input changed"):
                workflow.audit_sort_packet()

    def test_typed_sort_packet_detects_drift(self):
        workflow.audit_typed_sort_packet()
        original = workflow.digest
        for name in ("native-typed-sort-t1.md", "oracle.rs"):
            with self.subTest(name=name), patch.object(
                workflow, "digest", lambda path: "changed" if path.name == name else original(path)
            ), self.assertRaisesRegex(workflow.GateError, "T1 frozen input changed"):
                workflow.audit_typed_sort_packet()

    def test_combined_packet_detects_drift(self):
        workflow.audit_combined_packet()
        original = workflow.digest
        for name in workflow.COMBINED_DIGESTS:
            with self.subTest(name=name), patch.object(
                workflow, "digest",
                lambda path: "changed" if path == workflow.ROOT / name else original(path)
            ), self.assertRaisesRegex(workflow.GateError, "D1 frozen input changed"):
                workflow.audit_combined_packet()

    def test_array_packet_detects_drift(self):
        workflow.audit_array_packet()
        original = workflow.digest
        for name in ("interface.md", "native-array-item-attributes.md", "oracle.rs"):
            with self.subTest(name=name), patch.object(
                workflow, "digest", lambda path: "changed" if path.name == name else original(path)
            ), self.assertRaisesRegex(workflow.GateError, "Array frozen input changed"):
                workflow.audit_array_packet()

    def test_reaction_packet_detects_drift(self):
        workflow.audit_reaction_packet()
        original = workflow.digest
        for directory, digests in workflow.REACTION_PACKETS.values():
            for name in digests:
                target = workflow.ROOT / directory / name
                with self.subTest(path=target), patch.object(
                    workflow, "digest", lambda path: "changed" if path == target else original(path)
                ), self.assertRaisesRegex(workflow.GateError, "Promise reaction frozen input changed"):
                    workflow.audit_reaction_packet()

    def test_reaction_case_must_belong_to_its_requirements(self):
        for case in workflow.REACTION_PACKETS:
            recipe = copy.deepcopy(self.recipe)
            recipe["requirements"]["IH-DLV-WORK-1"]["delivery"].remove(case)
            with self.subTest(case=case), self.assertRaisesRegex(
                workflow.GateError, "incorrect Promise reaction witness"
            ):
                workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_array_case_must_belong_to_its_requirement(self):
        recipe = copy.deepcopy(self.recipe)
        requirements = recipe["requirements"]
        requirements["IH-DLV-ORDER-1"]["delivery"].extend(
            requirements["IH-ARR-ATTR-1"].pop("delivery")
        )
        with self.assertRaisesRegex(workflow.GateError, "incorrect Array attribute witness"):
            workflow.audit_recipe(recipe, self.inventory["owned_paths"])

    def test_array_source_requires_all_observations(self):
        recipe = copy.deepcopy(self.recipe)
        for requirement in ("IH-ARR-SOURCE-1", "IH-DLV-WORK-1"):
            for case in sorted(workflow.ARRAY_SOURCE_CASES):
                with self.subTest(requirement=requirement, case=case):
                    delivery = recipe["requirements"][requirement]["delivery"]
                    delivery.remove(case)
                    with self.assertRaisesRegex(workflow.GateError,
                                                "incorrect Array source witness"):
                        workflow.audit_recipe(recipe, self.inventory["owned_paths"])
                    delivery.append(case)

    def test_crash_hooks_in_transaction_boundary_cases(self):
        for name in (*workflow.TRANSACTION_CRASH_CASES, "reject_commit_proof_with_missing_batch"):
            witness = copy.deepcopy(self.recipe["delivery"][name])
            if name in workflow.TRANSACTION_CRASH_CASES:
                witness["features"].remove("publication-test-hooks")
            else:
                witness["features"].append("publication-test-hooks")
            with self.assertRaisesRegex(workflow.GateError, "boundary configuration changed"):
                workflow.audit_witnesses({"delivery": {name: witness}}, "delivery")

    def test_delivery_witness_is_reported_in_both_directions(self):
        requirement = "IH-DLV-WORK-1"
        helper = "rust/endo/tests/ironhorse_delivery/checks.rs"
        forward = workflow.impact(requirement, self.inventory, self.recipe)
        paths = forward["requirements"][requirement]["delivery_witness"]["prefix_rollback"]["paths"]
        self.assertIn(helper, paths)
        reverse = workflow.impact(helper, self.inventory, self.recipe)
        self.assertIn(requirement, reverse["direct"])

    def test_shared_resume_requirement_retains_inherited_controls(self):
        resume = self.recipe["requirements"]["IH-U8H-RESUME-1"]
        self.assertEqual(resume["smoke"], ["sqlite-lifecycle"])
        self.assertEqual(resume["pilot"], ["sqlite-small", "sqlite-large"])
        self.assertEqual(resume["delivery"], ["harden_with_prefix"])


class SmokeTests(unittest.TestCase):
    def setUp(self):
        self.recipe = workflow.read_json(workflow.NATIVE / "recipes/uint8array-harden.json")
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
                "features": witness["features"],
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
            artifact["profile"]["test"] = False
            with self.assertRaisesRegex(workflow.GateError, "exact Cargo test artifact"):
                workflow.verdict(witness, json.dumps(artifact) + result, 0)

    def test_historical_verdict_binds_source_profile_and_retained_executable(self):
        name = "conversion_is_explicit_and_records_are_addressable"
        witness = workflow.native_recipe()["map_controls"][name]
        with tempfile.TemporaryDirectory() as temp:
            source_root = Path(temp).resolve() / "legacy"
            executable = source_root / "target/debug/trial_map_format"
            executable.parent.mkdir(parents=True)
            executable.write_bytes(b"historical test executable")
            retained = source_root.parent / "retained" / witness["suite"]
            vm_artifact = {
                "reason": "compiler-artifact", "package_id": "ironhorse-vm",
                "manifest_path": str(source_root / workflow.VM / "Cargo.toml"),
                "features": ["consensus", "default", "deterministic-math"],
                "target": {"name": "ironhorse_vm", "kind": ["lib"]}, "executable": None,
            }
            test_artifact = {
                "reason": "compiler-artifact", "package_id": witness["package"],
                "manifest_path": str(source_root / workflow.SQLITE / "Cargo.toml"),
                "executable": str(executable), "features": [],
                "profile": {
                    "test": True, "opt_level": "0", "debug_assertions": True,
                    "overflow_checks": True,
                },
                "target": {
                    "kind": ["test"], "name": witness["suite"],
                    "src_path": str(source_root / witness["source"]),
                },
            }

            def output(vm=vm_artifact, test=test_artifact):
                return "\n".join([json.dumps(vm), json.dumps(test), "running 1 test",
                                  f"test {name} ... ok",
                                  "test result: ok. 1 passed; 0 failed; 0 ignored;"])

            original = workflow.verdict(witness, output(), 0, source_root, retained, retain=True)
            executable.unlink()
            self.assertEqual(original, workflow.verdict(
                witness, output(), 0, source_root, retained))
            altered = dict(test_artifact, target=dict(
                test_artifact["target"], src_path=str(workflow.ROOT / witness["source"])))
            with self.assertRaisesRegex(workflow.GateError, "exact Cargo test artifact"):
                workflow.verdict(witness, output(test=altered), 0, source_root, retained)
            altered = dict(test_artifact, profile=dict(test_artifact["profile"], opt_level="3"))
            with self.assertRaisesRegex(workflow.GateError, "historical SQLite test build profile"):
                workflow.verdict(witness, output(test=altered), 0, source_root, retained)
            wrong_vm = dict(vm_artifact, features=["default", "deterministic-math"])
            with self.assertRaisesRegex(workflow.GateError, "historical VM feature profile"):
                workflow.verdict(witness, output(vm=wrong_vm), 0, source_root, retained)
            retained.write_bytes(b"replaced executable")
            changed = workflow.verdict(witness, output(), 0, source_root, retained)
            self.assertNotEqual(original["executable_sha256"], changed["executable_sha256"])

    def test_changed_input_digest(self):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp)
            (output / "observation.json").write_text(json.dumps({"inputs": "prior"}))
            with patch.object(workflow, "fingerprint", return_value="changed"):
                with self.assertRaisesRegex(workflow.GateError, "observation inputs changed"):
                    workflow.verify(output, self.recipe)

    def test_delivery_missing_verdicts(self):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp)
            (output / "observation.json").write_text(json.dumps({"inputs": "same"}))
            with patch.object(workflow, "fingerprint", return_value="same"):
                with self.assertRaisesRegex(workflow.GateError, "delivery verdicts missing"):
                    workflow.verify(output, workflow.native_recipe(), "delivery")


if __name__ == "__main__":
    unittest.main()
