#!/usr/bin/env python3
"""Audit the native IronHorse inventory and record provisional observations."""

import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from contextlib import nullcontext
from functools import cache
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
NATIVE = Path(__file__).resolve().parent
ENGINE = ROOT / "rust/engine"
SQLITE = "rust/endo/ironhorse-store-sqlite"
VM = "rust/engine/ironhorse-vm"
DELIVERY_TEST = "rust/endo/tests/ironhorse_delivery.rs"
DELIVERY_GENERATED = {
    f"rust/endo/xsnap/src/{name}.js" for name in (
        "ses_boot", "worker_bootstrap", "archive_text_endowments", "daemon_bootstrap",
    )
}
# Endo's lib test binary embeds these fixtures through src/execute.rs even
# when Cargo filters the run to a single native-delivery test.
COMPARTMENT_MAPPER_TEST = "packages/compartment-mapper/test"
ENDO_LIB_TEST_FIXTURES = {
    f"{COMPARTMENT_MAPPER_TEST}/fixtures/node-modules/nested-package-json/node_modules/apackage/{path}"
    for path in (
        "package.json", "afolder/package.json", "afolder/file.js", "afolder/anotherfolder/file2.js",
    )
} | {
    f"{COMPARTMENT_MAPPER_TEST}/fixtures-package-imports-exports/node_modules/{path}"
    for path in (
        "patterns-lib/package.json", "patterns-lib/src/main.js",
        "patterns-lib/src/features/alpha.js", "patterns-lib/src/features/beta/exact-target.js",
        "patterns-lib/src/features/beta/gamma.js", "patterns-lib/src/internal/helper.js",
        "patterns-lib/src/private/thing.js", "app/assert-main.js", "app/main.js",
    )
}
SORT_ORACLE = "rust/engine/targets/native/fixtures/native-sort-s1/oracle.rs"
# Schedule and independent prices frozen at 9656ec82d.
TYPED_SORT_ORACLE = "rust/engine/targets/native/fixtures/native-typed-sort-t1/oracle.rs"
TYPED_SORT_CONTRACT = "registries/native-typed-sort-t1"
ARRAY_ORACLE = "rust/engine/targets/native/fixtures/native-array-item-attributes/oracle.rs"
REACTION_CASE = "reaction_work::frozen_promise_reaction_price_survives_replay_and_reopen"
REACTION_FIXTURES = "rust/engine/targets/native/fixtures/native-reaction-work"
# Executed source and independent prices frozen at ca7967870.
REACTION_DIGESTS = {
    "expected.json": "9f842ff1f7a1a250d10589e94e9f2a5b23b79324823a19b310e774fb1c5c3b18",
    "input.js": "b3486b324eddfc9380fbb43f19143696df971608393343b267a56754b1e31a94",
    "setup-false.js": "89f03d50faef805251db2cc7d3a81580eac6d4dc0943ff88fdd83dc91d476f58",
    "setup-true.js": "078ed31c0e7344d864c1d3075090c5a797d280ab9612cab99e4dda2e1c818210",
}
NESTED_REACTION_CASE = "async_prices::frozen_nested_promise_price_survives_replay_and_reopen"
RESUMED_AWAIT_CASE = "async_prices::frozen_resumed_await_price_survives_replay_and_reopen"
# The nested and resumed predictions were frozen at c9b1e0309.
REACTION_PACKETS = {
    REACTION_CASE: (REACTION_FIXTURES, REACTION_DIGESTS),
    NESTED_REACTION_CASE: ("rust/engine/targets/native/fixtures/native-nested-reaction", {
        "expected.json": "261a8646c2c06f0e75600cac3a15c253510d4c5e68f6602929d702a2b8d4d41a",
        "input.js": "027ee79c0281b8f4e694a260dd50b301e75c0749349cfccb19ea737da96daf80",
        "setup-false.js": "89f03d50faef805251db2cc7d3a81580eac6d4dc0943ff88fdd83dc91d476f58",
        "setup-true.js": "078ed31c0e7344d864c1d3075090c5a797d280ab9612cab99e4dda2e1c818210",
    }),
    RESUMED_AWAIT_CASE: ("rust/engine/targets/native/fixtures/native-resumed-await", {
        "expected.json": "54c6d3d6cf2800eca914da30b218fb110035ae70b2f554da4efc58ffa8434b6c",
        "input.js": "57229af6567222b12ab7692ae4a31e389426bf55bb8bc1cde37dcefff090d591",
        "probe.js": "953d83ae3f29bf7f4c00fd876e7375c3643486198324053292c07b5dafb6b2aa",
        "setup.js": "8ce6dcbfc2865f3f8d74dd95854b77d5ab1699029a3fa0ce904351d0a3137000",
    }),
}
ARRAY_INDEX_CASE = "interp::tests::canonical_array_index_key_ids_use_agreeing_symbol_tables"
PENDING_JSON_CASE = "array_sources::pending_json_names_preserve_conversion_receipts"
ARRAY_SOURCE_BOUNDARY_CASES = {
    "array_sources::inherited_data_preserves_sparse_admission",
    PENDING_JSON_CASE,
    "array_sources::constructor_reads_every_index",
    "array_sources::push_creates_ordinary_items",
}
PENDING_DEPENDENCY_PREFIX = "interp::link::pending_dependency_tests::"
DUPLICATE_NAME_SOURCES = {
    PENDING_DEPENDENCY_PREFIX + "dependency_vocabulary_fits_the_byte_limit_and_has_one_group_per_name":
        f"{VM}/src/interp/link.rs",
    PENDING_DEPENDENCY_PREFIX + "repeated_suffix_that_exhausts_during_expansion_preserves_legacy_installation":
        f"{VM}/src/interp/link.rs",
    "interp::tests::repeated_pending_names::repeated_pending_names_match_legacy_positional_installation":
        f"{VM}/src/interp/tests/repeated_pending_names.rs",
}
PENDING_NAME_CASES = {
    *DUPLICATE_NAME_SOURCES,
    "interp::tests::pending_names_install_the_same_descriptors_as_a_full_link",
    "interp::tests::restored_duplicate_trigger_still_installs_its_implicit_dependency",
    "interp::tests::pending_names_repair_omitted_history_for_an_existing_ordinary_global",
}
PREPARED_ITERATOR_CASES = {"interp::link::prepared_iterator_tests::" + case for case in (
    "shared_reference_machine_skips_standalone_iterator_preparation",
    "certified_suffix_updates_the_same_floor_and_global_cache_without_installer_lookup",
    "append_only_relink_retains_certificate_but_general_binding_invalidates_it",
    "iterator_surface_rechecks_cached_ids_and_allows_legacy_repairs",
)}
PREPARED_ITERATOR_HELPERS = [f"{VM}/src/interp/{path}" for path in (
    "realm.rs", "restore.rs", "persist.rs", "iterable.rs", "natives/array.rs",
)] + ["rust/engine/spec/registries/native-iterator-ready-surface.md"]
COMPUTED_KEY_UNITS = {"interp::link::prepared_iterator_tests::" + name for name in (
    "computed_name_proof_matches_ordered_install_and_fuel",
    "computed_name_without_proof_installs_pending_method",
)}
COMPUTED_KEY_GUEST = {
    "locked_computed_key_readiness_crossstore", "computed_key_coercion_and_accessor_order_crossstore",
}
COMPUTED_KEY_HELPERS = [
    f"{VM}/src/interp/property/keys.rs", "rust/engine/spec/registries/native-iterator-ready-surface.md",
]
PENDING_NAME_HELPERS = [f"{VM}/src/{path}" for path in (
    "interp/link.rs", "interp/realm.rs", "interp/shared_persist.rs", "symbols.rs",
)]
INTRINSIC_PREFIX = "interp::tests::intrinsic_identity::intrinsic_identity_"
INTRINSIC_RESTORE_CASES = {
    INTRINSIC_PREFIX + "full_link_aliases_and_accessors_survive_restore_and_partial_edits",
    INTRINSIC_PREFIX + "restore_rejects_pruned_or_reused_metadata",
}
INTRINSIC_CASES = INTRINSIC_RESTORE_CASES | {
    INTRINSIC_PREFIX + "boot_tags_are_unique_and_have_a_live_relation",
    INTRINSIC_PREFIX + "lookup_requests_bound_full_and_sparse_pending_paths",
}
INTRINSIC_HELPERS = [f"{VM}/src/interp/{path}" for path in (
    "tests.rs", "boot.rs", "intrinsic_order.rs", "link.rs", "natives/array.rs",
    "persist.rs", "roots.rs", "state.rs",
)]
SPARSE_CHUNK_HELPERS = [
    f"{VM}/src/value.rs", f"{VM}/src/value/sparse_chunks.rs",
    "rust/engine/spec/registries/native-sparse-chunk-storage.md",
]
SPARSE_VIEW_HELPERS = SPARSE_CHUNK_HELPERS + [
    f"{VM}/src/interp/{path}" for path in ("delivery.rs", "natives/buffer.rs", "natives/base64.rs")
]
SPARSE_VIEW_SOURCE = f"{VM}/tests/fixtures/delivery_buffer_ranges.rs"
SPARSE_VIEW_CASES = {"interp::delivery::buffer_range_tests::" + name for name in (
    "short_buffer_views_fault_only_the_header_and_selected_ranges",
    "short_emit_refuses_before_reading_the_selected_cold_extents",
)}
HOST_ADMISSION_CASES = {
    "interp::delivery::host_admission_tests::delivery_host_admission_" + case for case in (
        "matches_with_retained_guest_closures", "restored_and_reserved_owners",
    )
}
HOST_ADMISSION_SOURCE = f"{VM}/tests/fixtures/delivery_host_admission.rs"
HOST_ADMISSION_HELPERS = [
    *(f"{VM}/src/interp/{name}.rs" for name in ("delivery", "host", "realm", "shared_persist", "state")),
    "rust/engine/spec/registries/native-recovery-admission-work.md",
]
RELINK_LINK_UNITS = {"interp::link::prepared_iterator_tests::" + name for name in (
    "native_relink_prepares_only_certified_suffixes",
    "native_relink_installs_pending_method_before_guest_dispatch",
    "positional_relink_repairs_special_ids_and_keeps_template_order",
)}
RELINK_CASES = RELINK_LINK_UNITS | {"interp::tests::delivery_relink::generic_crank_keeps_positional_relink_receipts"} | {
    "interp::tests::delivery_relink::relink_" + case for case in (
        "work_is_independent_of_retained_names_for_known_artifacts",
        "preserves_positional_ids_and_preflight_refusals",
    )
}
RELINK_CONSUMER = "relink_admission::known_and_novel_names_keep_their_prices_through_replay"
RELINK_SOURCE = f"{VM}/tests/fixtures/delivery_relink.rs"
RELINK_HELPERS = [f"{VM}/src/interp/link.rs", f"{VM}/src/symbols.rs",
                  "rust/engine/spec/registries/native-recovery-relink-work.md"]
RESTORE_RESERVE_SUITE = "ironhorse_recovery_reserve"
RESTORE_RESERVE_REQUIREMENTS = {
    "ordinary_restore_reuses_small_state_length": {
        "IH-ACC-RECEIPT-1", "IH-DLV-ROLLBACK-1", "IH-DLV-WORK-1",
    },
    "ordinary_restore_checks_final_manifest": {"IH-DLV-IDENTITY-1", "IH-DLV-ROLLBACK-1"},
}
SHARED_EVALUATOR_CASES = {
    "evaluators_bound_wrappers_and_accessors_restore_before_their_users",
    "shared_admission_reports_specific_schema_and_queue_errors",
}
SHARED_EVALUATOR_SOURCE = "rust/engine/ironhorse-snapshot/tests/shared_machine.rs"
SHARED_EVALUATOR_HELPERS = [
    f"{VM}/src/interp/restore.rs", f"{VM}/src/interp/shared_persist.rs",
    "rust/engine/spec/registries/native-recovery-admission-work.md",
]
RESTORE_RESERVE_HELPERS = [
    "rust/endo/src/ironhorse_delivery.rs",
    "rust/engine/ironhorse-snapshot/src/machine.rs",
    "rust/engine/ironhorse-snapshot/src/store.rs",
    *SHARED_EVALUATOR_HELPERS,
    *(f"rust/engine/targets/native/fixtures/native-recovery-reserve/{name}.js"
      for name in ("a", "b", "probe", "seed-0", "seed-32", "seed-512")),
]
FUNCTION_RESTORE_CASES = {
    "shared_ranges_keep_distinct_captures_and_segments_across_eager_restore",
    "shared_range_rows_still_validate_later_owners",
}
FUNCTION_RESTORE_HELPERS = [
    "rust/engine/ironhorse-snapshot/tests/common/twin.rs",
    "rust/engine/ironhorse-snapshot/src/snapshot_roster.rs",
    f"{VM}/src/interp/persist.rs",
    "rust/engine/spec/registries/native-recovery-admission-work.md",
]
COMBINED_FIXTURES = "rust/engine/targets/native/fixtures/native-combined-discovery"
COMBINED_CONTRACT = "rust/engine/spec/registries/native-combined-discovery-trial"
# The executed scripts and prices were frozen before D1 at 9ff1e9acf.
COMBINED_DIGESTS = {
    f"{COMBINED_FIXTURES}/mixed.js": "673ba4216319ef989efd32714266034703108d861e498fba8f9157293bc2717a",
    f"{COMBINED_FIXTURES}/receipts.json": "159cebdb1363bec351a4a2963e3fb99dc76a94b9f15c2464dd79fc1e21525ad8",
    f"{COMBINED_FIXTURES}/seed.js": "537bd6c31c7cbcc62a5bd213a5e4c20c908c5766faf32af5f1a2b111146440a0",
    f"{COMBINED_CONTRACT}.json": "d575c6af3c356ce90270a190efbafe05452a408477cc1c2785f9e8f34e93fc3d",
    f"{COMBINED_CONTRACT}.md": "87dead7af07b9c2c7716879214fdc32018eac03d18b6e42ab06d42658894a9ff",
}
COMBINED_GUARD_PREFIX = "interp::natives::array::array_discovery_d1_tests::"
COMBINED_CAPTURE_PREFIX = "interp::natives::array_source_capture::tests::"
COMBINED_GUARD_CASES = {
    COMBINED_GUARD_PREFIX + case for case in (
        "d1_guard_counts_shadow_searches_with_cold_and_warm_property_lookup",
        "d1_guard_short_circuits_on_a_next_accessor_and_checks_each_visit",
        "d1_iteration_observes_the_getter_result_and_receiver_mutation",
    )
}
COMBINED_CAPTURE_CASES = {
    COMBINED_CAPTURE_PREFIX + case for case in (
        "capture_work_keeps_first_values_and_charges_sorted_insertions",
        "capture_growth_admits_old_and_new_capacity_together",
        "capture_cancellation_between_move_blocks_releases_scratch",
        "capture_starts_only_after_backing_admission",
        "capture_and_sorts_share_nested_scratch",
    )
}
COMBINED_VM_CASES = COMBINED_GUARD_CASES | COMBINED_CAPTURE_CASES
COMBINED_RUNTIME_HELPERS = [f"{VM}/src/interp/{path}" for path in (
    "admission.rs", "delivery.rs", "natives/array.rs", "natives/dispatch.rs", "natives/mod.rs",
    "property/indexed.rs",
)]
COMBINED_CAPTURE_SOURCE = f"{VM}/src/interp/natives/array_source_capture.rs"
COMBINED_MIXED_CASE = "combined_discovery::mixed_prices_rollback_and_replay"
COMBINED_CATALOG_CASE = "combined_discovery::combined_catalog_isolation"
COMBINED_BOUNDARY_CASES = {COMBINED_MIXED_CASE, COMBINED_CATALOG_CASE}
COMBINED_REQUIREMENTS = {
    "IH-ACC-PROFILE-1": {COMBINED_CATALOG_CASE},
    "IH-ACC-RECEIPT-1": COMBINED_VM_CASES | {COMBINED_MIXED_CASE},
    "IH-ARR-SOURCE-1": COMBINED_VM_CASES | {COMBINED_MIXED_CASE},
    "IH-DLV-IDENTITY-1": {COMBINED_CATALOG_CASE},
    "IH-DLV-ROLLBACK-1": {COMBINED_MIXED_CASE},
    "IH-DLV-WORK-1": COMBINED_VM_CASES | {COMBINED_MIXED_CASE},
}
ITERATOR_LOOKUP_UNIT_PREFIX = "interp::property::tests_d2::"
ITERATOR_LOOKUP_UNITS = {ITERATOR_LOOKUP_UNIT_PREFIX + case for case in (
    "cancellation_precedes_the_first_ordinary_owner_load",
    "fuel_exhaustion_precedes_the_unfunded_named_record_load",
    "first_matching_raw_id_wins_even_with_an_internal_flag",
)}
ITERATOR_LOOKUP_RECEIPT = "ordinary_iterator_lookup_prices_and_replay"
ITERATOR_LOOKUP_PROFILE = "combined_lookup_rejects_cross_profile_resume"
ITERATOR_LOOKUP_GUEST = {
    ITERATOR_LOOKUP_RECEIPT, "intrinsic_iterator_path_keeps_its_combined_price",
    "static_typed_array_from_keeps_its_combined_price", "proxy_handoff_preserves_receivers_and_effect_order",
}
ITERATOR_LOOKUP_WORK = ITERATOR_LOOKUP_GUEST | ITERATOR_LOOKUP_UNITS
ITERATOR_LOOKUP_HELPERS = ["rust/engine/spec/registries/native-iterator-lookup-trial.md"] + [
    f"{VM}/src/interp/{name}" for name in (
        "delivery.rs", "property.rs", "property/ordinary.rs", "iterable.rs", "natives/dispatch.rs",
    )
]
ARRAY_SOURCE_CASES = (
    ARRAY_SOURCE_BOUNDARY_CASES | PENDING_NAME_CASES | INTRINSIC_CASES | ITERATOR_LOOKUP_WORK
    | PREPARED_ITERATOR_CASES | COMBINED_REQUIREMENTS["IH-ARR-SOURCE-1"] | {ARRAY_INDEX_CASE}
)
TYPED_SORT_EXTENTS = "value::dirty_tests::typed_sort_subrange_loads_and_dirties_only_covering_extents"
TYPED_SORT_UNIT_PREFIX = "interp::natives::buffer::typed_sort_t1::typed_sort_t1_tests::"
TYPED_SORT_UNIT_CASES = {
    TYPED_SORT_UNIT_PREFIX + case for case in (
        "scheduled_work", "first_refused_charge", "linear_block_cancellation",
        "scratch_ceiling_after_fuel", "raw_record_order_and_nan_bytes",
    )
}
TYPED_SORT_UNIT_SOURCES = {
    TYPED_SORT_EXTENTS: f"{VM}/src/value.rs",
    **dict.fromkeys(TYPED_SORT_UNIT_CASES, f"{VM}/tests/fixtures/typed_sort_t1.rs"),
}
TYPED_SORT_UNIT_HELPERS = [f"{VM}/src/{path}" for path in (
    "interp/natives/buffer.rs", "interp/natives/typed_sort_t1.rs", "interp/admission.rs",
    "interp/delivery.rs", "value.rs",
)]
TYPED_SORT_REQUIREMENTS = {
    "IH-ACC-PROFILE-1": {"typed_sort::profile_isolation"},
    "IH-ACC-RECEIPT-1": {
        "typed_sort::price_and_fuel_matrix", "typed_sort::callable_comparator_control",
        TYPED_SORT_UNIT_PREFIX + "scheduled_work", TYPED_SORT_UNIT_PREFIX + "first_refused_charge",
        TYPED_SORT_UNIT_PREFIX + "scratch_ceiling_after_fuel",
    },
    "IH-DLV-IDENTITY-1": {"typed_sort::profile_isolation"},
    "IH-DLV-ROLLBACK-1": {"typed_sort::staged_replay_commit_and_abort"},
    "IH-DLV-WORK-1": {
        "typed_sort::price_and_fuel_matrix", "typed_sort::element_bytes_views_and_aliases",
        "typed_sort::callable_comparator_control", "typed_sort::staged_replay_commit_and_abort",
        TYPED_SORT_EXTENTS,
    } | TYPED_SORT_UNIT_CASES,
}
TYPED_SORT_CASES = set().union(*TYPED_SORT_REQUIREMENTS.values())
TYPED_SORT_BOUNDARY_CASES = TYPED_SORT_CASES - TYPED_SORT_UNIT_SOURCES.keys()
AUTHORIZED_CHILD_SUITE = "ironhorse_authorized_child_delivery"
AUTHORIZED_CHILD_SOURCE = f"rust/endo/tests/{AUTHORIZED_CHILD_SUITE}.rs"
AUTHORIZED_CHILD_ADMISSION = f"rust/endo/tests/{AUTHORIZED_CHILD_SUITE}/admission.rs"
AUTHORIZED_CHILD_WRITER = f"rust/endo/tests/{AUTHORIZED_CHILD_SUITE}/writer_exit.rs"
AUTHORIZED_CHILD_REJECT_THROW = f"rust/endo/tests/{AUTHORIZED_CHILD_SUITE}/reject_throw.rs"
AUTHORIZED_CHILD_REGISTERED_WEAK = f"rust/endo/tests/{AUTHORIZED_CHILD_SUITE}/registered_weak.rs"
AUTHORIZED_CHILD_MODULES = {
    "admission": AUTHORIZED_CHILD_ADMISSION,
    "writer_exit": AUTHORIZED_CHILD_WRITER,
    "reject_throw": AUTHORIZED_CHILD_REJECT_THROW,
    "explicit_root_throw": f"rust/endo/tests/{AUTHORIZED_CHILD_SUITE}/explicit_root_throw.rs",
    "scale": f"rust/endo/tests/{AUTHORIZED_CHILD_SUITE}/scale.rs",
    "scale::physical": f"rust/endo/tests/{AUTHORIZED_CHILD_SUITE}/scale/physical.rs",
    "scale::rejection": f"rust/endo/tests/{AUTHORIZED_CHILD_SUITE}/scale/rejection.rs",
    "scale::writer": f"rust/endo/tests/{AUTHORIZED_CHILD_SUITE}/scale/writer.rs",
}
AUTHORIZED_CHILD_REGISTRY = "rust/engine/spec/registries/native-authorized-child-consumer.md"
AUTHORIZED_CHILD_EVIDENCE = "rust/engine/targets/native/evidence/m7/authorized-consumer.md"
AUTHORIZED_CHILD_FIXTURES = [
    f"rust/engine/targets/native/fixtures/{path}" for path in (
        "native-aot-trial/combined-inputs.json",
        "native-aot-indexed-closure/inputs.json",
        "native-aot-indexed-closure-objects/inputs.json",
        "native-aot-indexed-closure-live/inputs.json",
        "native-aot-indexed-closure-pruning/inputs.json",
        "native-aot-indexed-closure-live-history/inputs.json",
    )
]
OWNED_ROOT_SOURCE = f"{VM}/tests/native_owned_root.rs"
OWNED_ROOT_HELPERS = [f"{VM}/src/{path}" for path in ("aot.rs", "aot/catalog.rs", "aot/combined.rs")]
AUTHORIZED_CHILD_HELPERS = [
    "rust/endo/src/ironhorse_delivery.rs", "rust/engine/ironhorse-snapshot/src/machine.rs",
    *OWNED_ROOT_HELPERS, AUTHORIZED_CHILD_REGISTRY, *AUTHORIZED_CHILD_FIXTURES,
]
EXPLICIT_ROOT_THROW_SUITE = "native_explicit_root_throw"
EXPLICIT_ROOT_THROW_SOURCE = f"{VM}/tests/{EXPLICIT_ROOT_THROW_SUITE}.rs"
EXPLICIT_ROOT_THROW_REGISTRY = "rust/engine/spec/registries/native-explicit-root-throw.md"
EXPLICIT_ROOT_THROW_HELPERS = [
    *OWNED_ROOT_HELPERS, f"{VM}/src/aot/rooted.rs", EXPLICIT_ROOT_THROW_REGISTRY,
]
EXPLICIT_ROOT_THROW_VM_CASES = {
    "offline_terminal_throw_admission_is_distinct_from_profile_five": {
        "IH-ACC-PROFILE-1", "IH-DLV-IDENTITY-1",
    },
    "terminal_throw_rejects_bad_operands_boundaries_and_epilogues": {"IH-DLV-IDENTITY-1"},
    "terminal_throw_root_binding_cannot_grant_child_authority": {"IH-DLV-IDENTITY-1"},
}
CHILD_REGISTERED_WEAK_SUITE = "native_child_catalog"
CHILD_REGISTERED_WEAK_SOURCE = f"{VM}/tests/{CHILD_REGISTERED_WEAK_SUITE}.rs"
CHILD_REGISTERED_WEAK_HELPERS = [
    *OWNED_ROOT_HELPERS, f"{VM}/src/interp/delivery.rs",
    f"{VM}/src/interp/natives/collection.rs",
    "rust/engine/spec/registries/native-registered-weak-constructor.md",
]
CHILD_REGISTERED_WEAK_VM_CASES = {
    "registered_weak_constructors::rooted_v1_refuses_dense_weak_constructors_in_mapped_child": {
        "IH-ACC-PROFILE-1",
    },
    "registered_weak_constructors::rooted_v2_completes_dense_weak_constructors_in_mapped_child": {
        "IH-ACC-RECEIPT-1", "IH-DLV-QUIESCENCE-1",
    },
    "registered_weak_constructors::rooted_v2_uncaught_weak_constructor_throw_drains_jobs": {
        "IH-ACC-RECEIPT-1", "IH-DLV-QUIESCENCE-1",
    },
    "registered_weak_constructors::rooted_v2_retains_weak_constructor_rules_for_other_keys": {
        "IH-ACC-PROFILE-1",
    },
    "registered_weak_constructors::rooted_catalog_versions_refuse_crossed_and_sloppy_delivery": {
        "IH-ACC-PROFILE-1", "IH-DLV-IDENTITY-1",
    },
}
CHILD_REGISTERED_WEAK_PUBLIC_CASES = {
    "registered_weak::mapped_registered_symbol_v1_refuses_both_dense_constructors": {
        "IH-ACC-PROFILE-1", "IH-DLV-STAGE-1",
    },
    "registered_weak::mapped_registered_symbol_v2_retries_and_reopens": {
        "IH-ACC-RECEIPT-1", "IH-DLV-QUIESCENCE-1", "IH-DLV-ROLLBACK-1",
        "IH-DLV-STAGE-1", "IH-PUB-ATOMIC-1", "IH-PUB-OUTBOX-1",
    },
    "registered_weak::mapped_registered_symbol_catalog_versions_refuse_crossed_reopen": {
        "IH-ACC-PROFILE-1", "IH-DLV-IDENTITY-1",
    },
}
AUTHORIZED_CHILD_CASES = {
    **CHILD_REGISTERED_WEAK_PUBLIC_CASES,
    "explicit_root_throw::explicit_root_throw_profiles_refuse_cross_history_reopen": {
        "IH-ACC-PROFILE-1", "IH-DLV-IDENTITY-1",
    },
    "explicit_root_throw::explicit_root_throw_retries_and_replays_through_public_adapter": {
        "IH-ACC-RECEIPT-1", "IH-DLV-IDENTITY-1", "IH-DLV-QUIESCENCE-1",
        "IH-DLV-ROLLBACK-1", "IH-DLV-STAGE-1", "IH-PUB-ATOMIC-1", "IH-PUB-OUTBOX-1",
    },
    "authorized_child_group_retries_and_reconciles_through_the_public_adapter": {
        "IH-ACC-RECEIPT-1", "IH-DLV-IDENTITY-1", "IH-DLV-ROLLBACK-1", "IH-DLV-STAGE-1",
        "IH-DLV-WORK-1", "IH-PUB-ATOMIC-1", "IH-PUB-OUTBOX-1", "IH-PUB-RECONCILE-1",
    },
    "authorized_child_collection_leaves_cleanup_for_a_later_published_input": {
        "IH-ACC-PROFILE-1", "IH-DLV-IDENTITY-1", "IH-DLV-QUIESCENCE-1", "IH-DLV-STAGE-1",
        "IH-PUB-OUTBOX-1",
    },
    "admission::authorized_child_program_admits_one_packet_even_with_separately_verified_handles": {
        "IH-DLV-IDENTITY-1",
    },
    "admission::unauthorized_route_and_seed_leave_no_bootstrap_or_resume_write": {
        "IH-DLV-IDENTITY-1",
    },
    "admission::child_staging_respects_existing_group_limit_and_leaves_prefix_publishable": {
        "IH-DLV-STAGE-1",
    },
    "admission::mapped_relink_reserve_has_an_exact_public_capacity_boundary": {
        "IH-DLV-ROLLBACK-1", "IH-DLV-STAGE-1",
    },
    "reject_throw::authorized_child_reject_throw_jobs_and_cleanup_survive_reopen": {
        "IH-ACC-RECEIPT-1", "IH-DLV-QUIESCENCE-1", "IH-DLV-ROLLBACK-1", "IH-DLV-STAGE-1",
        "IH-PUB-ATOMIC-1", "IH-PUB-OUTBOX-1",
    },
    "reject_throw::profile_five_refuses_an_explicit_uncaught_throw": {
        "IH-DLV-IDENTITY-1",
    },
    "scale::physical::public_pruning_preserves_populated_object_key_history": {
        "IH-ACC-RECEIPT-1", "IH-DLV-IDENTITY-1", "IH-DLV-QUIESCENCE-1", "IH-DLV-ROLLBACK-1",
        "IH-DLV-STAGE-1", "IH-DLV-WORK-1", "IH-PUB-ATOMIC-1", "IH-PUB-OUTBOX-1",
    },
    "scale::physical::public_pruning_preserves_populated_root_throw_rejection": {
        "IH-ACC-RECEIPT-1", "IH-DLV-IDENTITY-1", "IH-DLV-QUIESCENCE-1", "IH-DLV-ROLLBACK-1",
        "IH-DLV-STAGE-1", "IH-DLV-WORK-1", "IH-PUB-ATOMIC-1", "IH-PUB-OUTBOX-1",
    },
    "scale::writer::public_authorized_child_writer_exit_preserves_1024_live_values": {
        "IH-ACC-RECEIPT-1", "IH-PUB-ATOMIC-1", "IH-PUB-OUTBOX-1", "IH-PUB-RECONCILE-1",
    },
    "scale::public_authorized_child_group_preserves_1024_live_values": {
        "IH-ACC-RECEIPT-1", "IH-DLV-IDENTITY-1", "IH-DLV-QUIESCENCE-1", "IH-DLV-ROLLBACK-1",
        "IH-DLV-STAGE-1", "IH-DLV-WORK-1", "IH-PUB-ATOMIC-1", "IH-PUB-OUTBOX-1",
        "IH-PUB-RECONCILE-1",
    },
    "scale::rejection::public_authorized_child_rejected_await_preserves_1024_live_values": {
        "IH-ACC-RECEIPT-1", "IH-DLV-IDENTITY-1", "IH-DLV-QUIESCENCE-1", "IH-DLV-ROLLBACK-1",
        "IH-DLV-STAGE-1", "IH-DLV-WORK-1", "IH-PUB-ATOMIC-1", "IH-PUB-OUTBOX-1",
        "IH-PUB-RECONCILE-1",
    },
    "writer_exit::authorized_child_writer_exit_before_and_after_atomic_commit": {
        "IH-PUB-ATOMIC-1", "IH-PUB-OUTBOX-1", "IH-PUB-RECONCILE-1",
    },
}
OWNED_ROOT_CASES = {
    "owned_root_matches_borrowed_relink_output_and_fuel_boundaries": {
        "IH-ACC-RECEIPT-1", "IH-DLV-IDENTITY-1", "IH-DLV-WORK-1",
    },
    "mapped_grants_and_mismatched_sources_cannot_confer_root_authority": {
        "IH-DLV-IDENTITY-1",
    },
}
TRANSACTION_CRASH_CASES = {"consumer_transaction_crash", "consumer_split_publication_crash"}
BOUNDARY_CASES = ARRAY_SOURCE_BOUNDARY_CASES | TYPED_SORT_BOUNDARY_CASES | COMBINED_BOUNDARY_CASES | {
    *TRANSACTION_CRASH_CASES,
    *REACTION_PACKETS,
    RELINK_CONSUMER,
    "array_attributes::assignment_survives_publication",
    "sort_s1::price_matrix", "sort_s1::observable_coercions",
    "sort_s1::profile_isolation", "sort_s1::staged_sort_replay",
    "interruption_and_restore_failures",
    "write_and_restore_failures",
    "recovery_read_failure_preserves_both_causes",
    "sqlite_silent_publication_reconciles_without_retiring_an_older_batch",
    "unexpected_batch_at_the_selected_revision_keeps_attempt_unresolved",
    "sqlite_late_failure_then_lost_publication_and_disposition_replies",
    "process_exits_after_sqlite_commit_before_delivery_adapter_reply",
    "reject_commit_proof_with_missing_batch",
    "matched_emit::matched_emit_margins_survive_memory_resume",
    "matched_emit::matched_emit_margins_survive_sqlite_reopen",
    "relink_admission::a_relink_admission_refusal_keeps_the_staged_prefix_and_its_reservation",
}
REGISTERED_WEAK_CASES = {
    "invalid_registered_symbols_complete_through_catch_and_finally": {"IH-DLV-QUIESCENCE-1"},
    "uncaught_registered_symbol_type_error_still_drains_jobs": {"IH-DLV-QUIESCENCE-1", "IH-ACC-RECEIPT-1"},
    "only_registry_membership_selects_the_new_completion": {"IH-ACC-PROFILE-1"},
    "custom_iterable_closes_at_failed_adder_and_object_keys_are_admitted": {"IH-DLV-QUIESCENCE-1"},
    "shared_child_catalog_retains_its_historical_symbol_refusal": {"IH-ACC-PROFILE-1"},
    "unmetered_execution_retains_its_historical_symbol_refusal": {"IH-ACC-PROFILE-1"},
    "persisted_registered_symbol_throws_after_reopen_and_replay": {
        "IH-DLV-STAGE-1", "IH-DLV-ROLLBACK-1", "IH-ACC-RECEIPT-1",
    },
}
REGISTERED_WEAK_STORED = "persisted_registered_symbol_throws_after_reopen_and_replay"
REGISTERED_WEAK_INPUTS = [
    f"{VM}/src/interp/delivery.rs", f"{VM}/src/interp/natives/collection.rs",
    "rust/engine/spec/registries/native-registered-weak-constructor.md",
]
DELIVERY_CASES = {
    *AUTHORIZED_CHILD_CASES, *OWNED_ROOT_CASES, *EXPLICIT_ROOT_THROW_VM_CASES,
    *REGISTERED_WEAK_CASES, *CHILD_REGISTERED_WEAK_VM_CASES,
    *ITERATOR_LOOKUP_WORK, ITERATOR_LOOKUP_PROFILE, *PREPARED_ITERATOR_CASES,
    *COMPUTED_KEY_GUEST, *COMPUTED_KEY_UNITS,
    *RESTORE_RESERVE_REQUIREMENTS, *RELINK_CASES, *HOST_ADMISSION_CASES, *SPARSE_VIEW_CASES,
    *BOUNDARY_CASES, *TYPED_SORT_CASES, *PENDING_NAME_CASES, *INTRINSIC_CASES,
    *COMBINED_VM_CASES, *FUNCTION_RESTORE_CASES, *SHARED_EVALUATOR_CASES,
    ARRAY_INDEX_CASE,
    "interp::natives::array::sort_s1_tests::interruption_points",
    "interp::natives::array::sort_s1_tests::native_prices",
    "interp::natives::array::sort_s1_tests::scratch_lifetime",
    "ironhorse_delivery::tests::failed_authoritative_restore_blocks_work",
    "ironhorse_delivery::tests::collection_recovery_reserves_match_catalog_geometry",
    "interp::delivery::q1::q1_publication_refuses_each_in_flight_boundary",
    "ironhorse_delivery::tests::changed_charging_points_refuse_restore_with_identical_weights",
    "native_relink_slot_refusal_is_admission_before_guest_execution",
    "slot_exhaustion_uses_the_slot_limit_and_bypasses_guest_handlers",
    "a_throw_from_a_jobs_custom_capability_does_not_stop_later_jobs",
    "byte_quota_and_fuel_both_refuse_before_copy",
    "fuel_interrupts_regexp_work_before_the_match_completes",
    "input_admission_and_operational_stops_leave_the_machine_untouched",
    "interp::delivery::tests::provisional_credit_settles_once_before_comparing_whole_fuel",
    "interp::delivery::tests::unrepresentable_delivery_debit_keeps_the_last_settled_total",
    "ironhorse_delivery::tests::replay_detects_a_changed_receipt_or_effect",
    "legacy_credit_paths_keep_the_same_settled_bill",
    "outbound_copy_prices_only_the_current_length",
    "outbound_validation_rejects_shared_detached_and_out_of_bounds_views",
    "periodic_and_recovery_dispatch_checks_start_at_the_current_delivery",
    "silent_finalizers_and_pending_await_are_quiescent",
    "accounting_and_identity", "prefix_rollback", "jobs_and_effects", "q1_unpublished_replay",
    "recovery_capacity", "crash_recovery", "disposition",
    "interruptions_discard_the_group", "ambiguous_submission", "harden_with_prefix",
    "throw_drains_fifo_and_current_view_bytes_are_copied",
    "fuel_counts_script_and_jobs_with_a_final_settled_check",
    "empty_views_consume_record_quota_and_invalid_views_do_not",
    "publication_binds_heap_frontier_proof_and_pending_batches",
    "publication::tests::publication_crash_before_and_after_commit",
    "publication::tests::publication_faults_and_disposition",
}
GUEST_ROOT_SMALL = "persisted_guest_root_preserves_indexed_map_identity_after_reopen"
GUEST_ROOT_LARGE = "million_entry_guest_root_preserves_indexed_map_identity_after_reopen"
SPARSE_RANGE_UNITS = {"value::sparse_chunk_ranges_tests::" + name for name in (
    "simultaneous_sparse_ranges_survive_overlap_and_a_disjoint_cold_fault",
    "split_chunk_header_resolves_only_its_rows_and_selected_range",
    "cross_extent_write_fault_preserves_both_rows_and_dirty_state",
    "hundred_mib_suffix_faults_only_header_and_touched_rows",
)}
SPARSE_STORAGE_UNITS = {"value::sparse_chunks::tests::" + name for name in (
    "small_appends_keep_one_tail_and_reserve_geometrically",
    "evicting_a_joined_span_only_splits_its_neighbors_once",
    "final_partial_extent_joins_and_evicts_without_dense_top_address_storage",
    "repeated_resident_reads_reuse_the_active_pin_storage",
    "regional_row_install_preserves_joined_storage_in_place",
    "span_lookup_refuses_an_out_of_range_extent_without_overflow",
)}
SPARSE_PUBLICATION_CASE = "sparse_short_views_replay_and_reopen"
CHUNK_SUMMARY_SOURCE = f"{VM}/src/value/chunk_free_summary_tests.rs"
CHUNK_SUMMARY_SUITE = "ironhorse_chunk_allocation"
CHUNK_SUMMARY_PREFIX = "value::chunk_free_summary_tests::"
CHUNK_SUMMARY_READS = {
    CHUNK_SUMMARY_PREFIX + name for name in (
        "aligned_append_leaves_the_previous_extent_cold",
        "empty_summary_skips_header_reads_but_loads_the_partial_append_extent",
        "interrupted_header_walk_does_not_certify_partial_knowledge",
    )
}
CHUNK_SUMMARY_UNITS = CHUNK_SUMMARY_READS | {
    CHUNK_SUMMARY_PREFIX + "local_compaction_invalidates_empty_summary_and_full_compaction_reestablishes_it",
    CHUNK_SUMMARY_PREFIX + "unproved_holes_keep_smallest_fit_ties_splits_and_exact_reuse",
}
CHUNK_DIRTY_CASES = {
    "value::dirty_tests::chunk_compaction_discards_dirty_extents_past_the_new_tail",
    "value::dirty_tests::chunk_sparse_dirt_survives_refresh_and_controls_eviction",
}
CHUNK_SUMMARY_REPLAY = "empty_chunk_summary_survives_reference_publication_replay"
CHUNK_SUMMARY_CONSUMERS = {
    CHUNK_SUMMARY_REPLAY,
    "sqlite_chunk_summary_falls_back_when_missing_or_mismatched",
}
CHUNK_SUMMARY_REQUIREMENTS = {
    "IH-WAKE-ACCOUNTING-1": CHUNK_SUMMARY_READS | CHUNK_SUMMARY_CONSUMERS,
    "IH-WAKE-QUIET-1": CHUNK_SUMMARY_UNITS | CHUNK_DIRTY_CASES | CHUNK_SUMMARY_CONSUMERS,
    "IH-MAP-PUBLISH-1": {CHUNK_SUMMARY_REPLAY},
}
CHUNK_SUMMARY_CONTRACT = "rust/engine/spec/registries/native-wake-startup.md"
CHUNK_SUMMARY_HELPERS = [
    f"{VM}/src/value.rs",
    "rust/engine/ironhorse-snapshot/src/machine.rs",
    "rust/engine/ironhorse-snapshot/src/store.rs",
    f"{SQLITE}/src/lib.rs",
    "rust/endo/src/ironhorse_delivery.rs",
    CHUNK_SUMMARY_CONTRACT,
]
COMBINED_HISTORY_SUITE = "ironhorse_combined_history"
COMBINED_HISTORY_SMALL = "combined_histories_memory_and_sqlite"
COMBINED_HISTORY_LOST_REPLY = "combined_reopens_after_lost_sqlite_publish_reply"
COMBINED_HISTORY_LARGE = "combined_million_entry_point_then_geometry_refusal"
LARGE_COLLECTION_REPLAY = "large_collection_4097_profiles_replay_and_separate_notification"
LARGE_COLLECTION_WRITE_LIMIT = "large_collection_wide_death_refuses_publication_atomically"
LARGE_COLLECTION_MILLION = "large_collection_million_replays_publishes_and_notifies"
LARGE_COLLECTION_MEMORY = "large_collection_million_memory_uninterrupted"
LARGE_COLLECTION_CHUNK_LIMIT = "large_collection_chunk_geometry_refuses_before_collection"
LARGE_COLLECTION_SIGNATURE = "large_collection_identical_catalog_cross_open_refuses"
LARGE_COLLECTION_RESERVE = "large_collection_exact_host_recovery_admission"
LARGE_COLLECTION_EPHEMERON = "large_collection_ephemeron_late_owner_then_retirement"
LARGE_COLLECTION_CASES = {
    LARGE_COLLECTION_REPLAY, LARGE_COLLECTION_WRITE_LIMIT, LARGE_COLLECTION_MILLION,
    LARGE_COLLECTION_CHUNK_LIMIT, LARGE_COLLECTION_MEMORY, LARGE_COLLECTION_SIGNATURE,
    LARGE_COLLECTION_RESERVE, LARGE_COLLECTION_EPHEMERON,
}
COMBINED_HISTORY_GEOMETRY = {
    "combined_geometry_refuses_row_4097_and_keeps_predecessor", COMBINED_HISTORY_LARGE,
}
COMBINED_HISTORY_REQUIREMENTS = {
    "IH-MAP-TRACE-1": {
        COMBINED_HISTORY_SMALL, LARGE_COLLECTION_REPLAY, LARGE_COLLECTION_MILLION,
        LARGE_COLLECTION_MEMORY, LARGE_COLLECTION_EPHEMERON,
    },
    "IH-RECLAIM-EQUIVALENCE-1": {COMBINED_HISTORY_SMALL, LARGE_COLLECTION_MILLION},
    "IH-MAP-PUBLISH-1": {
        COMBINED_HISTORY_LOST_REPLY, LARGE_COLLECTION_REPLAY, LARGE_COLLECTION_WRITE_LIMIT,
        LARGE_COLLECTION_MILLION, LARGE_COLLECTION_CHUNK_LIMIT, LARGE_COLLECTION_MEMORY,
        LARGE_COLLECTION_RESERVE,
    },
    "IH-MAP-FORMAT-1": {LARGE_COLLECTION_SIGNATURE},
    "IH-WAKE-POINT-1": COMBINED_HISTORY_GEOMETRY,
    "IH-WAKE-ACCOUNTING-1": COMBINED_HISTORY_GEOMETRY,
}
COMBINED_HISTORY_HELPERS = [
    "rust/endo/src/ironhorse_delivery.rs",
    "rust/engine/spec/registries/native-combined-release-vector.md",
]
SHARED_CHILD_COLLECTION = "shared_child_survives_indexed_collection_and_reopen"
SHARED_CHILD_ALLOCATOR = "allocator_checkpoint_serializes_async_state_with_lazy_free_inventory"
SHARED_CHILD_PRUNING = "shared_child_collection_matches_after_pruning_retired_rows"
SHARED_CHILD_COLLECTION_HELPERS = [
    f"{SQLITE}/tests/common/mod.rs",
    "rust/engine/ironhorse-snapshot/src/machine.rs",
    f"{VM}/src/interp/delivery.rs",
    f"{VM}/src/interp/gc.rs",
    f"{VM}/src/interp/roots.rs",
    "rust/engine/spec/registries/native-combined-release-vector.md",
    "rust/engine/targets/native/fixtures/native-aot-indexed-child/inputs.json",
    "rust/engine/targets/native/fixtures/native-aot-trial/combined-inputs.json",
]
LARGE_COLLECTION_CONTRACT = "rust/engine/spec/registries/native-large-collection.md"
ALLOCATOR_CONTRACT = "rust/engine/spec/registries/native-allocator-collection-trial.md"
SELECTIVE_FREE_CONTRACT = "rust/engine/spec/registries/native-selective-free-inventory.md"
ATTACHMENT_MEMBERSHIP_CASE = "machine::tests::attachment_membership_caches_exact_answers_with_bounded_fallback"
SELECTIVE_FREE_CASES = {
    "selective::selective_free_inventory_fresh_process_small",
    "selective::selective_free_inventory_fresh_process_million",
    "selective::selective_free_inventory_rejects_damaged_tail_and_free_owner",
    "selective::selective_free_inventory_small",
    "selective::selective_free_inventory_million",
}
ALLOCATOR_CRASH_SUITE = "ironhorse_allocator_crash"
ALLOCATOR_INTEGRATION_SUITE = "ironhorse_allocator_collection"
ALLOCATOR_MILLION_CRASH = "allocator_million_publication_survives_writer_exit"
ALLOCATOR_MILLION_CASES = {
    "selective::selective_free_inventory_fresh_process_million",
    ALLOCATOR_MILLION_CRASH, "allocator_collection_million_cleared_map",
    "allocator_collection_million_dead_owner",
    "selective::selective_free_inventory_million",
}
ALLOCATOR_POLICY_CASES = {
    "policy::a1_and_g2_refuse_crossed_programs_and_stores",
    "policy::pruning_keeps_allocator_order_and_following_guest_receipts",
    "policy::collection_requires_the_exact_host_recovery_allowance",
}
ALLOCATOR_SQLITE_SWAP = "trial_map::free_membership_tests::sqlite_free_membership_moves_across_segments_atomically"
ALLOCATOR_SQLITE_READ = "trial_map::free_membership_tests::sqlite_exact_free_segment_read_bounds_payload_without_manifest_query"
SELECTIVE_FREE_SEGMENT = "trial_map::free_membership_tests::sqlite_selective_free_segment_preserves_order_and_checks_membership"
SELECTIVE_FREE_AUDIT = "trial_map::free_membership_tests::sqlite_free_inventory_audit_rejects_membership_outside_segment_geometry"
LARGE_GC_FIXTURES = {
    "gc::indexed_owner_order_tests::indexed_owner_radix_matches_historical_slot_order": "order",
    "interp::gc::native_collection_tests::collection_indexed_owner_expands_once_even_after_ephemerons": "geometry",
    "interp::gc::native_collection_tests::collection_indexed_header_and_first_extra_row_limits": "geometry",
}

RECLAMATION_CASES = {
    "IH-RECLAIM-ATOMIC-1": {
        "reclaiming_collection_requires_its_own_format_and_no_attached_vm",
        "maintenance_process_exit_preserves_publication_and_recovers_whole_slices",
    },
    "IH-RECLAIM-EQUIVALENCE-1": {
        COMBINED_HISTORY_SMALL, LARGE_COLLECTION_MILLION, SHARED_CHILD_PRUNING,
        "policy::pruning_keeps_allocator_order_and_following_guest_receipts",
        "production_history_quota_fixture_preserves_refusal_and_delete_credit",
        "prune_schedules_preserve_collection_and_notification_after_owner_slot_reuse",
    },
    "IH-RECLAIM-SLICE-1": {
        SHARED_CHILD_PRUNING,
        "mutable_map::tests::reclamation_seeks_bound_work_even_with_a_large_live_generation",
        "prune_schedules_preserve_collection_and_notification_after_owner_slot_reuse",
    },
}
SPARSE_SLOT_PATCH_CASE = "sparse_slot_pages::non_array_publication_patches_old_pages_and_appends_new_pages_atomically"

MAP_CONTROL_SUITES = {
    ALLOCATOR_CRASH_SUITE: {"allocator_publication_survives_writer_exit", ALLOCATOR_MILLION_CRASH},
    ALLOCATOR_INTEGRATION_SUITE: {
        *ALLOCATOR_POLICY_CASES,
        *SELECTIVE_FREE_CASES,
        "allocator_collection_parity_and_lifo_reuse",
        "allocator_collection_g2_legacy_wide_write_remains_rejected",
        "allocator_collection_in_process_writer_faults",
        "allocator_collection_million_cleared_map", "allocator_collection_million_dead_owner",
    },
    "free-membership-unit": {ALLOCATOR_SQLITE_SWAP, ALLOCATOR_SQLITE_READ, SELECTIVE_FREE_SEGMENT, SELECTIVE_FREE_AUDIT},
    "allocator-delivery-unit": {
        "ironhorse_delivery::tests::allocator_recovery_quotes_match_catalog_geometry",
        "ironhorse_delivery::tests::allocator_attachment_admits_exactly_before_bootstrap",
    },
    COMBINED_HISTORY_SUITE: set().union(*COMBINED_HISTORY_REQUIREMENTS.values()),
    "gc.rs": {name for name, fixture in LARGE_GC_FIXTURES.items() if fixture == "order"},
    "interp/gc.rs": {
        "interp::gc::native_collection_tests::short_mark_leaves_attached_state_unchanged_and_notification_is_explicit",
        *(name for name, fixture in LARGE_GC_FIXTURES.items() if fixture == "geometry"),
    },
    "interp/array_table.rs": {
        "interp::array_table::tests::cold_array_lookup_caches_absence_without_marking_dirt_and_reuse_shadows_the_base",
    },
    "interp/restore.rs": {
        "interp::restore::tests::ordinary_array_installation_refuses_repeats_and_crossed_modes",
        "interp::restore::tests::successor_cursor_restore_checks_issuer_owner_and_live_fence_without_seeking",
    },
    "mutable-unit": {
        "mutable_map::tests::reclamation_seeks_bound_work_even_with_a_large_live_generation",
        "mutable_map::tests::cursor_seeks_use_bounded_generation_ordinal_index_searches",
    },
    "interp/delivery.rs": {
        "interp::delivery::tests::map_cursor_native_debits_are_checked_before_effects",
    },
    "snapshot-unit": {
        ATTACHMENT_MEMBERSHIP_CASE,
        "machine::tests::indexed_array_restore_respects_default_and_persisted_array_prototype",
        "machine::extraction_counts::indexed_resume_reuses_admitted_array_section_length",
        "machine::tests::selective_free_inventory_streams_full_container_identically",
        "machine::tests::invalid_free_inventory_faults_keep_their_corruption_labels",
        "mutable_map::tests::allocator_membership_quote_counts_removed_and_replaced_segments",
        "mutable_map::tests::allocator_membership_quote_rejects_duplicate_segment_indices",
        "store::tests::memory_reference_free_changes_replace_only_touched_memberships",
        "store::tests::collection_refuses_a_reached_header_that_overstates_remaining_rows",
        "store::tests::resident_reference_selection_rejects_invalid_locators",
        "store::tests::resident_reference_seed_and_put_validate_candidate_slots",
        "store_sections::tests::cursor_publication_small_state_requires_its_codec_for_full_and_sparse_writes",
        "image::tests::cursor_publication_iterator_bounds_follow_the_selected_header",
        "image::tests::cursor_publication_iterator_wire_is_profile_scoped",
        "store::tests::sparse_publication_preserves_unchanged_edge_allocations",
        "store::tests::resident_checkpoint_removes_only_rows_beyond_shrunken_geometry",
        "mutable_map::tests::seed_entries_use_canonical_point_slots",
    },
    "ironhorse_reclamation": {
        "production_history_quota_fixture_preserves_refusal_and_delete_credit",
        "prune_schedules_preserve_collection_and_notification_after_owner_slot_reuse",
    },
    "ironhorse_reclamation_crash": {
        "maintenance_process_exit_preserves_publication_and_recovers_whole_slices",
    },
    "ironhorse_collection": {
        "indexed_row_read_failure_leaves_collection_unpublished",
        "collection_reserves_reconstruction_before_admission",
        "collection_and_notification_are_distinct_published_inputs_across_reopen",
        "collection_requires_its_own_program_and_store_profile",
        "collection_that_exceeds_the_page_write_limit_keeps_the_predecessor",
        "owner_retirement_and_slot_reuse_survive_writer_failures",
    },
    "ironhorse_mutable": {
        "mutable_native_loop_replay_reserves_selected_reads",
        "mutable_catalog_and_backings_are_explicit",
        "mutable_group_retries_b_alone_through_reopen",
        "mutable_point_edits_survive_sparse_gaps_and_header_only_clear",
        "mutable_primitive_keys_jobs_and_unsupported_paths",
        "mutable_matched_entries_charge_logical_differences",
        "mutable_writer_failure_reply_loss_and_process_exit",
    },
    "ironhorse_mutable_scale": {
        "mutable_point_matrix",
        "cursor_matrix",
    },
    "native_publication": {
        "reference_publication_requires_matching_mode_even_without_iterator_rows",
        "cursor_publication_requires_matching_mode_even_without_iterator_rows",
        "mutable_seed_partition_and_lease_are_required_for_restore",
    },
    "mutable_map_format": {
        "reclaiming_collection_requires_its_own_format_and_no_attached_vm",
        "collection_format_retires_directory_without_rewriting_inventory",
        "reference_format_fences_hold_with_scalar_rows",
        "reference_seeks_validate_selected_locators_without_bodies",
        "reference_puts_validate_synchronized_slots_and_rollback",
        "cursor_seeks_have_constant_sql_work_over_sparse_and_retired_histories",
        "cursor_format_fences_hold_without_cursor_records",
        "format_gates_refuse_mixed_tuples_without_rewriting_the_file",
        "selected_range_and_neighbor_queries_preserve_wide_ordinals_and_faults",
        "delete_reinsert_and_generation_clear_share_the_publication_rollback_boundary",
    },

    "number_overlay": {
        "reference_mode_preserves_identity_and_cursors",
        "reference_mode_rejects_invalid_selected_rows",
        "durable_cursor_preserves_primitive_gate_and_sparse_successor",
        "malformed_stored_numbers_and_short_inventory_fail_closed",
        "rejected_clear_keeps_the_other_owner_and_replay_matches",
        "sparse_masks_deltas_and_fresh_group_match_an_ordered_model",
        "selected_corruption_and_source_faults_preserve_state",
        "number_keys_undefined_and_reference_projection",
        "terminal_cursor_and_counter_boundaries",
        "aggregate_call_and_delta_byte_caps_and_header_only_update",
        "delta_action_cap_and_long_mask_have_independent_bounds",
        "retained_history_ceiling_and_capacity_are_checked_before_debit",
    },
    "ironhorse_indexed_wake": {"indexed_wake_matrix"},
    "ironhorse_reference_wake": {"reference_wake_matrix", GUEST_ROOT_SMALL, GUEST_ROOT_LARGE},
    "publication-unit": {
        "publication::indexed_tests::indexed_bootstrap_stamp_and_seed_cross_commit_together",
        "publication::indexed_tests::mutable_reattachment_refreshes_geometry_after_an_uncertain_commit",
    },
    "array-owner-proof-unit": {
        "array_owner_proof::tests::sparse_array_successor_preserves_every_canonical_row_across_restarts",
        "array_owner_proof::tests::ordinary_edit_preserves_unrelated_arguments_across_rollback_and_reopen",
        "array_owner_proof::tests::reopened_proof_tracks_canonical_charge_and_owner_reuse",
        "array_owner_proof::tests::cold_array_sole_edge_survives_collection_until_the_item_is_removed",
        "array_owner_proof::tests::keyed_owner_proofs_require_the_new_layout_and_distinguish_deleted_pages",
        "array_owner_proof::tests::invalid_ordinary_array_charge_totals_fail_closed",
    },
    "indexed-array-unit": {
        "indexed_array::tests::fresh_array_owner_registration_batches_exact_slot_body_reads",
        "indexed_array::tests::exact_slot_batch_preserves_scalar_order_repeats_and_missing_records",
        "indexed_array::tests::sparse_reads_and_layout_gate_are_independent_of_other_owners",
        "indexed_array::tests::discard_and_commit_keep_sparse_items_and_owner_summaries_atomic",
        "indexed_array::tests::canonical_delta_writes_only_changed_slot_records",
        "indexed_array::tests::mixed_arguments_and_arrays_survive_projected_publication",
    },
    "current-v38-reader": {
        "historical_m4t1_checkpoint_requires_migration_before_attach",
        "historical_ordinary_checkpoint_requires_migration_before_m4t1_conversion",
    },
    "indexed_publication": {
        SPARSE_SLOT_PATCH_CASE,
        "historical_converter_refuses_a_fresh_ordinary_store_without_writing",
        "only_explicit_creation_initializes_a_fresh_private_file",
        "incompatible_modes_and_damaged_index_admission_leave_clean_files_unchanged",
        "exclusive_owner_publishes_map_and_outbox_then_reopens_the_same_tuple",
    },
    "native_aot_indexed_child": {SHARED_CHILD_COLLECTION, SHARED_CHILD_PRUNING, SHARED_CHILD_ALLOCATOR},
    "ironhorse_delivery": {
        "reference::reused_property_slot_and_proxy_identity",
        "reference::selected_locator_fault_preserves_cursor",
        "reference::identity_and_presence",
        "reference::cycles_and_fresh_objects",
        "reference::ordered_reference_edits",
        "reference::no_key_coercion",
        "reference::failed_suffix_retry",
        "reference::aborted_references",
        "reference::reject_wrong_mode",
        "reference::lost_ack_keeps_identity_and_batch",
        "reference::recovery_projection_boundary",
        "cursor::dropping_private_prefix_leaves_the_original_head",
        "cursor::helper_close_and_job_leave_the_underlying_cursor_live",
        "cursor::brand_survives_a_guest_prototype_change",
        "cursor::selected_row_fault_is_not_exhaustion",
        "cursor::resumed_bound_above_u32_skips_prior_yield",
        "cursor::ordered_edits",
        "cursor::live_and_exhausted",
        "cursor::persisted_result_identity",
        "cursor::iterator_protocol",
        "cursor::suffix_retry_same_group",
        "cursor::suffix_retry_published_prefix",
        "cursor::rolled_back_exhaustion",
        "cursor::reject_wrong_mode_without_iterators",
        "cursor::lost_ack_keeps_cursor_and_batch",
        "cursor::recovery_projection_boundary",
        "indexed_reconcile::indexed_reconciliation_freezes_on_inconsistent_selected_batch",
        "indexed::transaction_limit_refuses_before_publication_or_disposition",
        "indexed::exit_around_publish_preserves_map_and_occurrence",
        "indexed::initializer_and_indexed_domain_are_bound_before_reopen",
        "indexed::map_pub_abort",
        "indexed::map_pub_backlog",
        "indexed::map_pub_emit",
        "indexed::map_pub_rollback",
        "indexed::map_pub_rollback_inspect",
        "indexed::map_pub_wake",
        "indexed::point_publication_leaves_index_rows_clean",
        "indexed::private_initializer_cannot_throw_or_emit",
    },
    "trial_map_format": {
        "conversion_is_explicit_and_records_are_addressable",
        "conversion_refuses_a_historical_map_cursor",
        "corrupt_references_and_order_fail_at_the_adapter",
        "retiring_last_owner_survives_close_and_commit_failure",
        "successor_checkpoint_rejects_another_boot_compatible_signature",
        "dirty_checkpoint_retries_without_faulting_a_cold_sibling",
    },
    "trial_map_session": {
        "a_second_attachment_or_equal_token_copy_cannot_share_a_live_session",
        "same_value_zero_and_identity_survive_cold_resume",
        "collector_refuses_unpublished_indexed_replacement",
        "collector_traces_current_indexed_edges_after_cold_reopen",
        "replacement_append_and_iterator_progress_commit_together_or_rewind",
        "a_corrupt_selected_marker_refuses_instead_of_becoming_a_miss",
    },
    "value.rs": {
        "value::dirty_tests::ordered_free_stages_cross_segment_pops_and_appends_locally",
        *CHUNK_DIRTY_CASES,
        "value::dirty_tests::point_slot_fault_isolates_reads_from_neighbor_records",
        "value::dirty_tests::point_slot_writes_preserve_cold_tail_and_exact_export",
        "value::dirty_tests::point_slot_eviction_waits_for_the_authoritative_checkpoint",
    },
    "value/chunk_free_summary_tests.rs": CHUNK_SUMMARY_UNITS,
    CHUNK_SUMMARY_SUITE: CHUNK_SUMMARY_CONSUMERS,
    "value/sparse_chunk_ranges_tests.rs": SPARSE_RANGE_UNITS,
    "value/sparse_chunks.rs": SPARSE_STORAGE_UNITS,
    "ironhorse_sparse_view": {SPARSE_PUBLICATION_CASE},
    "interp/tests.rs": {"interp::tests::indexed_map_marks_only_current_entries_of_live_owners"},
}
V38_REVISION = "c3475cbfc9c656295c4b435eaec533dd2cc6f82f"
V38_TOOLCHAIN = "1.91.1"
V38_SUITES = {"trial_map_format", "trial_map_session"}
V38_READER_CONTROLS = {
    "historical_m4t1_checkpoint_requires_migration_before_attach": "trial_map_session",
    "historical_ordinary_checkpoint_requires_migration_before_m4t1_conversion": "trial_map_format",
}
V38_FIXTURES = f"{SQLITE}/tests/fixtures/m4t1-v38"
V38_ARCHIVE_INPUTS = ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rust")
MAP_CONTROL_RECIPE = "recipes/native-map-controls.json"
MODES = ("smoke", "pilot", "delivery", "map_controls")
MAP_PLAN = "recipes/native-map-numeric-pilot.json"
MAP_PILOT_REQUIREMENTS = {
    "IH-WAKE-FIXTURE-1", "IH-WAKE-POINT-1", "IH-WAKE-ACCOUNTING-1",
}
M5_PLANS = {
    "native-aot-trial": {
        "A0-literal-wire", "A1-opts-and-early-error", "A1-frame-shapes", "A2-loader-only",
        "C1-numeric-closure-execution",
        "C2-rooted-closure-restart", "A3-explicit-root-throw-admission",
    },
    "native-compartment-restart-trial": {
        "A2-child-delivery", "A3-verified-root-drivers", "R3-ordinary-control", "R3-combined-admission",
        "R3-pending-finally", "R3-verified-bytes", "R3-cold-body", "R2-proxy-and-adoption",
        "F1-inverse-compatibility", "F1-crash-matrix", "F1-resume-job-short", "F1-grouped-profile-5",
        "F1-local-group-commit", "R3-indexed-child", "R3-indexed-closure", "R3-selective-arrays",
        "R3-closure-recovery", "R3-array-construction-scale", "R3-shared-child-collection",
        "R3-shared-child-collection-scale", "R3-shared-child-pruning", "R3-shared-child-pruning-scale",
        "R3-live-staged-recovery", "R3-live-staged-physical", "R3-authorized-child-consumer",
        "R3-authorized-child-consumer-small", "R3-authorized-child-consumer-populated",
        "R3-authorized-child-consumer-pruning-small", "R3-explicit-root-throw-publication",
        "R3-populated-writer-exit", "R3-registered-weak-child-catalog",
    },
}
M5_SUFFIXES = {
    **dict.fromkeys(("IDENTITY", "VERIFY", "AUTHORITY", "RESTORE"), "native-verified-artifact"),
    **dict.fromkeys(("HOME", "FRAME", "JOBS", "PROXY", "FUEL"), "native-compartment-restart"),
}
M5_NODES = {
    f"IH-{'AOT' if node == 'native-verified-artifact' else 'RSM'}-{suffix}-1": node
    for suffix, node in M5_SUFFIXES.items()
}
BASELINE = "372e6adc087e4ca66700caa6380001a5b6cffc73"
BASELINE_DIGEST = "aa893217b4721c7d0f1f9bb8b56a1278fcb29fbc7c4efecc511a25d40386c87b"
BUILD_INPUTS = {
    ".gitmodules",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "rust/engine/Cargo.toml",
    "rust/engine/Cargo.lock",
    "rust/engine/rust-toolchain.toml",
    "rust/endo/Cargo.toml",
    "rust/endo/build.rs",
    "rust/endo/src/lib.rs",
}
CRATE_INPUTS = {"Cargo.toml", "build.rs", "src", "csrc"}


class GateError(Exception):
    """An inventory or smoke control failed."""


def require(condition, message):
    if not condition:
        raise GateError(message)


def command(args, cwd=ROOT):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def read_json(path):
    return json.loads(path.read_text())


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def audit_packet(oracle, contract, label, extras=("interface.md",)):
    directory = (ROOT / oracle).parent
    for manifest, paths in (
        ("packet.sha256", [*extras, f"../../../../spec/{contract}.md"]),
        ("submission.sha256", ["oracle.rs"]),
    ):
        expected = [f"{digest(directory / path)}  {path}" for path in paths]
        require((directory / manifest).read_text().splitlines() == expected,
                f"{label} frozen input changed: {manifest}")


def audit_sort_packet():
    audit_packet(SORT_ORACLE, "registries/native-sort-s1", "S1")


def audit_typed_sort_packet():
    audit_packet(TYPED_SORT_ORACLE, TYPED_SORT_CONTRACT, "T1", extras=())


def audit_array_packet():
    audit_packet(ARRAY_ORACLE, "nodes/native-array-item-attributes", "Array")


def audit_reaction_packet():
    for directory, digests in REACTION_PACKETS.values():
        require("expected.json" in digests, f"missing Promise price oracle: {directory}")
        for name, expected in digests.items():
            path = ROOT / directory / name
            require(path.is_file() and digest(path) == expected,
                    f"Promise reaction frozen input changed: {directory}/{name}")


def audit_combined_packet():
    for name, expected in COMBINED_DIGESTS.items():
        path = ROOT / name
        require(path.is_file() and digest(path) == expected,
                f"D1 frozen input changed: {name}")


def current_sources():
    """Scan source directories directly, including source ignored by Git."""
    paths = set()
    crates = [
        path for path in ENGINE.iterdir()
        if path.name.startswith("ironhorse-") or path.name == "xs-oracle"
    ]
    crates.append(ROOT / SQLITE)
    candidates = [ROOT / name for name in BUILD_INPUTS]
    for path in (ROOT / "rust/endo/src").glob("ironhorse_*"):
        if path.is_dir() and not path.is_symlink():
            candidates.extend(path.rglob("*"))
        else:
            candidates.append(path)
    for crate in crates:
        require(crate.is_dir() and not crate.is_symlink(), f"invalid crate directory: {crate}")
        for name in CRATE_INPUTS:
            path = crate / name
            if path.is_dir() and not path.is_symlink():
                candidates.extend(path.rglob("*"))
            else:
                candidates.append(path)
    for path in candidates:
        if path.exists() or path.is_symlink():
            require(not path.is_symlink(), f"symlink in production inventory: {path}")
            if path.is_file():
                paths.add(path.relative_to(ROOT).as_posix())
    return paths


def audit_inventory(inventory, current):
    owned = inventory["owned_paths"]
    inherited = inventory["inherited_unmapped"]
    require(inventory["baseline"] == BASELINE, "ownership inventory changed baseline")
    require(not owned.keys() & inherited.keys(), "a production path is mapped and inherited")
    baseline = dict(inherited)
    baseline.update({
        path: mapping["baseline_blob"] for path, mapping in owned.items()
        if mapping.get("baseline_blob") is not None
    })
    baseline_digest = hashlib.sha256(json.dumps(baseline, sort_keys=True).encode()).hexdigest()
    require(baseline_digest == BASELINE_DIGEST, "stale or narrowed baseline inventory")
    missing = sorted(baseline.keys() - current)
    require(not missing, f"baseline production paths missing: {missing}")
    declared = owned.keys() | inherited.keys()
    require(declared == current, f"unowned paths: {sorted(current - declared)}; "
            f"stale entries: {sorted(declared - current)}")
    for path, mapping in inventory["review_paths"].items():
        require(path not in declared, f"review path already in production inventory: {path}")
        relative_path = Path(path)
        require(relative_path.parts[:2] in (("rust", "engine"), ("rust", "endo"))
                and ".." not in relative_path.parts, f"invalid review path: {path}")
        source = ROOT / path
        require(not source.is_symlink(), f"symlink in review inventory: {path}")
        scope = mapping["scope"]
        require((scope == "retained-review" and source.is_file())
                or (scope == "prospective-source" and not source.exists()),
                f"review path does not match its scope: {path}")
    changed = []
    for path, blob in inherited.items():
        source = ROOT / path
        payload = source.read_bytes()
        git_blob = hashlib.sha1(f"blob {len(payload)}\0".encode() + payload).hexdigest()
        if blob != git_blob or source.stat().st_mode & 0o111:
            changed.append(path)
    require(not changed, f"changed unmapped production paths: {changed}")


def audit_recipe(recipe, owned, witness_modes=MODES, review=None):
    requirements = recipe["requirements"]
    require(recipe["state"] == "provisional", "this gate has only provisional evidence")
    expected = {
        "smoke": {
            "IH-U8H-SEM-1": ["native-semantics"],
            "IH-U8H-WORK-1": [],
            "IH-U8H-RESUME-1": ["sqlite-lifecycle"],
        },
        "pilot": {
            "IH-U8H-SEM-1": ["sqlite-small", "sqlite-large"],
            "IH-U8H-WORK-1": ["vm-work", "sqlite-small", "sqlite-large"],
            "IH-U8H-RESUME-1": ["sqlite-small", "sqlite-large"],
        },
    }
    for mode, mappings in expected.items():
        names = {name for witnesses in mappings.values() for name in witnesses}
        require({req: obligation[mode] for req, obligation in requirements.items()
                 if mode in obligation} == mappings
                and recipe[mode].keys() == names,
                f"required {'inherited ' if mode == 'smoke' else ''}{mode} "
                "controls missing or mapped differently")
    delivery = {
        req: obligation["delivery"] for req, obligation in requirements.items()
        if "delivery" in obligation
    }
    named = {name for names in delivery.values() for name in names}
    require(named == recipe["delivery"].keys() == DELIVERY_CASES and
            all(delivery.values()), "required delivery controls missing or mapped differently")
    for case, expected in (AUTHORIZED_CHILD_CASES | OWNED_ROOT_CASES).items():
        require({req for req, cases in delivery.items() if case in cases} == expected,
                f"{case}: authorized child consumer requirements changed")
    for case, expected in EXPLICIT_ROOT_THROW_VM_CASES.items():
        require({req for req, cases in delivery.items() if case in cases} == expected,
                f"{case}: explicit root throw requirements changed")
    for case, expected in (REGISTERED_WEAK_CASES | CHILD_REGISTERED_WEAK_VM_CASES).items():
        require({req for req, cases in delivery.items() if case in cases} == expected,
                f"{case}: registered weak constructor requirements changed")
    require(delivery.get("IH-ARR-ATTR-1") ==
            ["array_attributes::assignment_survives_publication"],
            "incorrect Array attribute witness mapping")
    require(set(delivery.get("IH-ARR-SOURCE-1", [])) == ARRAY_SOURCE_CASES and
            ARRAY_SOURCE_CASES <= set(delivery["IH-DLV-WORK-1"]),
            "incorrect Array source witness mapping")
    require({
        req: set(cases) & INTRINSIC_CASES
        for req, cases in delivery.items() if INTRINSIC_CASES.intersection(cases)
    } == {
        "IH-ARR-SOURCE-1": INTRINSIC_CASES,
        "IH-DLV-IDENTITY-1": INTRINSIC_RESTORE_CASES,
        "IH-DLV-WORK-1": INTRINSIC_CASES,
    }, "incorrect intrinsic identity witness mapping")
    combined_cases = COMBINED_VM_CASES | COMBINED_BOUNDARY_CASES
    for case in COMPUTED_KEY_GUEST | COMPUTED_KEY_UNITS:
        expected = {"IH-DLV-WORK-1", "IH-ACC-RECEIPT-1"}
        if case in COMPUTED_KEY_GUEST:
            expected.add("IH-DLV-ROLLBACK-1")
        require({req for req, cases in delivery.items() if case in cases} == expected,
                f"{case}: incorrect computed key mapping")
    require({
        req: set(cases) & combined_cases
        for req, cases in delivery.items() if combined_cases.intersection(cases)
    } == COMBINED_REQUIREMENTS, "incorrect combined discovery witness mapping")
    for case in RELINK_CASES | {RELINK_CONSUMER}:
        expected_requirements = {"IH-DLV-STAGE-1", "IH-DLV-WORK-1"}
        if case == RELINK_CONSUMER:
            expected_requirements.update(["IH-ACC-RECEIPT-1", "IH-DLV-ROLLBACK-1"])
        else:
            expected_requirements.add("IH-DLV-IDENTITY-1")
        require({req for req, cases in delivery.items() if case in cases} == expected_requirements,
                f"incorrect delivery relinking witness mapping: {case}")
    for case, expected_requirements in RESTORE_RESERVE_REQUIREMENTS.items():
        require({req for req, cases in delivery.items() if case in cases} == expected_requirements,
                f"incorrect recovery reserve witness mapping: {case}")
    for case in FUNCTION_RESTORE_CASES | SHARED_EVALUATOR_CASES:
        require({req for req, cases in delivery.items() if case in cases} == {"IH-DLV-IDENTITY-1"},
                f"incorrect retained function witness mapping: {case}")
    for case in TRANSACTION_CRASH_CASES:
        expected_requirements = {"IH-PUB-ATOMIC-1", "IH-PUB-OUTBOX-1"}
        if case == "consumer_transaction_crash":
            expected_requirements.add("IH-PUB-RECONCILE-1")
        require({req for req, cases in delivery.items() if case in cases} == expected_requirements,
                f"incorrect publication crash witness mapping: {case}")
    for case in HOST_ADMISSION_CASES:
        require({req for req, cases in delivery.items() if case in cases} == {
            "IH-DLV-STAGE-1", "IH-DLV-WORK-1",
        }, f"incorrect delivery admission witness mapping: {case}")
    for case in REACTION_PACKETS:
        require({req for req, cases in delivery.items() if case in cases} == {
            "IH-ACC-RECEIPT-1", "IH-DLV-QUIESCENCE-1", "IH-DLV-ROLLBACK-1", "IH-DLV-WORK-1",
        }, f"incorrect Promise reaction witness mapping: {case}")
    require({
        req: set(cases) & TYPED_SORT_CASES
        for req, cases in delivery.items() if TYPED_SORT_CASES.intersection(cases)
    } == TYPED_SORT_REQUIREMENTS, "incorrect TypedArray sort witness mapping")
    map_controls = [
        obligation["map_controls"] for obligation in requirements.values()
        if "map_controls" in obligation
    ]
    map_cases = set().union(*MAP_CONTROL_SUITES.values())
    require(len(map_cases) == sum(map(len, MAP_CONTROL_SUITES.values())),
            "Map controls must belong to exactly one suite")
    require({name for names in map_controls for name in names} ==
            recipe["map_controls"].keys() == map_cases and all(map_controls),
            "required Map controls missing or mapped differently")
    for case in (GUEST_ROOT_SMALL, GUEST_ROOT_LARGE):
        require({req for req, obligation in requirements.items()
                 if case in obligation.get("map_controls", [])} ==
                {"IH-MAP-KEY-1", "IH-WAKE-ACCOUNTING-1", "IH-WAKE-RELEASE-1"},
                f"{case}: incorrect guest root witness mapping")
    for case in SPARSE_RANGE_UNITS | SPARSE_STORAGE_UNITS | {SPARSE_PUBLICATION_CASE}:
        require({req for req, obligation in requirements.items()
                 if case in obligation.get("map_controls", [])} ==
                {"IH-WAKE-ACCOUNTING-1", "IH-WAKE-QUIET-1"},
                f"{case}: incorrect sparse backing witness mapping")
    for case in SPARSE_VIEW_CASES:
        require({req for req, cases in delivery.items() if case in cases}
                == {"IH-ACC-COPY-1", "IH-DLV-WORK-1"}, f"{case}: incorrect range witness mapping")
    chunk_cases = set().union(*CHUNK_SUMMARY_REQUIREMENTS.values())
    require({
        req: set(obligation["map_controls"]) & chunk_cases
        for req, obligation in requirements.items()
        if chunk_cases.intersection(obligation.get("map_controls", []))
    } == CHUNK_SUMMARY_REQUIREMENTS, "incorrect chunk summary witness mapping")
    require({req for req, obligation in requirements.items()
             if SPARSE_SLOT_PATCH_CASE in obligation.get("map_controls", [])}
            == {"IH-WAKE-POINT-1", "IH-WAKE-ACCOUNTING-1", "IH-MAP-PUBLISH-1"},
            "incorrect sparse slot publication witness mapping")
    combined_cases = MAP_CONTROL_SUITES[COMBINED_HISTORY_SUITE]
    require({
        req: set(obligation["map_controls"]) & combined_cases
        for req, obligation in requirements.items()
        if combined_cases.intersection(obligation.get("map_controls", []))
    } == COMBINED_HISTORY_REQUIREMENTS, "incorrect combined history witness mapping")
    require({req for req, obligation in requirements.items()
             if ATTACHMENT_MEMBERSHIP_CASE in obligation.get("map_controls", [])}
            == {"IH-WAKE-ACCOUNTING-1", "IH-WAKE-QUIET-1"},
            "incorrect attachment membership witness mapping")
    require({req for req, obligation in requirements.items()
             if SHARED_CHILD_COLLECTION in obligation.get("map_controls", [])}
            == {"IH-MAP-PUBLISH-1", "IH-MAP-TRACE-1"},
            "incorrect shared child collection witness mapping")
    mappings = {**owned, **(review or {})}
    for path, mapping in mappings.items():
        ids = mapping["requirements"]
        require(mapping["owner"] and ids and set(ids) <= requirements.keys(),
                f"invalid owner or recipe mapping: {path}")
    covered = {item for mapping in mappings.values() for item in mapping["requirements"]}
    require(covered == requirements.keys(), "requirements and ownership mapping disagree")
    for req, obligation in requirements.items():
        node = obligation["node"]
        document = (ENGINE / "spec/nodes" / f"{node}.md").read_text()
        require(re.search(rf"\b{re.escape(req)}\b", document),
                f"requirement missing from graph node: {req}")
        require(obligation["pending"], f"pending witness missing: {req}")
    audit_m5_ownership(recipe, mappings)
    for mode in witness_modes:
        audit_witnesses(recipe, mode)


def witness_paths(witness):
    return {witness["source"], *witness.get("helpers", [])}


def audit_map_control(name, witness):
    suite = next(suite for suite, cases in MAP_CONTROL_SUITES.items() if name in cases)
    if name == SPARSE_PUBLICATION_CASE:
        expected = {
            "case": name, "features": ["native-delivery"], "helpers": SPARSE_VIEW_HELPERS,
            "lock": "Cargo.lock", "manifest": "Cargo.toml", "package": "endo",
            "source": f"rust/endo/tests/{suite}.rs", "suite": suite, "ignored": True, "release": True,
        }
    elif suite in (ALLOCATOR_CRASH_SUITE, ALLOCATOR_INTEGRATION_SUITE):
        expected = {
            "case": name, "features": ["native-delivery"],
            "helpers": ["rust/endo/src/ironhorse_delivery.rs", ALLOCATOR_CONTRACT],
            "lock": "Cargo.lock", "manifest": "Cargo.toml", "package": "endo",
            "source": f"rust/endo/tests/{suite}.rs", "suite": suite,
        }
        if suite == ALLOCATOR_CRASH_SUITE or name == "allocator_collection_in_process_writer_faults":
            expected["features"].append("publication-test-hooks")
        if name in ALLOCATOR_POLICY_CASES | SELECTIVE_FREE_CASES:
            expected["target_source"] = expected["source"]
            expected["helpers"] = [*expected["helpers"], expected["target_source"]]
            module = name.split("::")[0]
            expected["source"] = f"rust/endo/tests/{suite}/{module}.rs"
            if name in SELECTIVE_FREE_CASES:
                expected["helpers"].append(SELECTIVE_FREE_CONTRACT)
        if name in ALLOCATOR_MILLION_CASES:
            expected.update(ignored=True, release=True)
    elif suite == "free-membership-unit":
        expected = {
            "case": name, "features": ["ironhorse-vm/consensus"], "kind": "lib",
            "helpers": [f"{SQLITE}/src/trial_map.rs", ALLOCATOR_CONTRACT],
            "lock": "Cargo.lock", "manifest": "Cargo.toml", "package": "ironhorse-store-sqlite",
            "source": f"{SQLITE}/tests/fixtures/free_membership.rs", "suite": "ironhorse_store_sqlite",
            "target_source": f"{SQLITE}/src/lib.rs",
        }
        if name in (SELECTIVE_FREE_SEGMENT, SELECTIVE_FREE_AUDIT):
            expected["helpers"].append(SELECTIVE_FREE_CONTRACT)
    elif suite == "allocator-delivery-unit":
        expected = {
            "case": name, "features": ["native-delivery"], "kind": "lib",
            "helpers": [ALLOCATOR_CONTRACT], "lock": "Cargo.lock", "manifest": "Cargo.toml",
            "package": "endo", "source": "rust/endo/src/ironhorse_delivery.rs",
            "suite": "endo", "target_source": "rust/endo/src/lib.rs",
        }
    elif suite == COMBINED_HISTORY_SUITE:
        expected = {
            "case": name, "features": ["native-delivery"], "helpers": COMBINED_HISTORY_HELPERS,
            "lock": "Cargo.lock", "manifest": "Cargo.toml", "package": "endo",
            "source": f"rust/endo/tests/{suite}.rs", "suite": suite,
        }
        if name in LARGE_COLLECTION_CASES:
            expected["helpers"] = [*COMBINED_HISTORY_HELPERS, LARGE_COLLECTION_CONTRACT]
        if name in (COMBINED_HISTORY_LOST_REPLY, LARGE_COLLECTION_MILLION):
            expected["features"].append("publication-test-hooks")
        if name in (COMBINED_HISTORY_LARGE, LARGE_COLLECTION_MILLION, LARGE_COLLECTION_MEMORY):
            expected.update(ignored=True, release=True)
    elif suite == CHUNK_SUMMARY_SUITE:
        expected = {
            "case": name, "features": ["native-delivery"], "helpers": CHUNK_SUMMARY_HELPERS,
            "lock": "Cargo.lock", "manifest": "Cargo.toml", "package": "endo",
            "source": f"rust/endo/tests/{suite}.rs", "suite": suite,
        }
    elif suite == "number_overlay":
        expected = {
            "case": name, "cwd": "rust/engine", "features": ["consensus"],
            "lock": "rust/engine/Cargo.lock", "manifest": "rust/engine/Cargo.toml",
            "package": "ironhorse-vm", "source": f"{VM}/tests/number_overlay.rs",
            "suite": suite,
        }
    elif suite == "snapshot-unit":
        module = name.split("::")[0]
        expected = {
            "case": name, "cwd": "rust/engine", "features": [], "kind": "lib",
            "lock": "rust/engine/Cargo.lock", "manifest": "rust/engine/Cargo.toml",
            "package": "ironhorse-snapshot", "suite": "ironhorse_snapshot",
            "source": f"rust/engine/ironhorse-snapshot/src/{module}.rs",
            "target_source": "rust/engine/ironhorse-snapshot/src/lib.rs",
        }
        if name == ATTACHMENT_MEMBERSHIP_CASE:
            expected["helpers"] = [SELECTIVE_FREE_CONTRACT]
    elif suite == "native_publication":
        expected = {
            "case": name, "cwd": "rust/engine", "features": [],
            "lock": "rust/engine/Cargo.lock", "manifest": "rust/engine/Cargo.toml",
            "package": "ironhorse-snapshot",
            "source": "rust/engine/ironhorse-snapshot/tests/native_publication.rs",
            "suite": suite,
        }
    elif suite == "native_aot_indexed_child":
        expected = {
            "case": name, "features": ["ironhorse-vm/consensus", "ironhorse-vm/native-view-harden"],
            "helpers": SHARED_CHILD_COLLECTION_HELPERS.copy(), "lock": "Cargo.lock",
            "manifest": "Cargo.toml", "package": "ironhorse-store-sqlite",
            "source": f"{SQLITE}/tests/{suite}.rs", "suite": suite,
        }
        if name == SHARED_CHILD_PRUNING:
            expected["helpers"].extend([
                f"{SQLITE}/src/mutable_map.rs", f"{SQLITE}/src/lib.rs",
                "rust/engine/spec/registries/native-retired-map-reclamation.md",
            ])
        if name == SHARED_CHILD_ALLOCATOR:
            expected["helpers"].extend([
                f"{VM}/src/interp/persist.rs", f"{VM}/src/value.rs",
                "rust/engine/ironhorse-snapshot/src/snapshot_roster.rs", SELECTIVE_FREE_CONTRACT,
            ])
    elif suite in ("ironhorse_mutable", "ironhorse_collection",
                   "ironhorse_reclamation", "ironhorse_reclamation_crash"):
        expected = {
            "case": name, "features": ["native-delivery"],
            "lock": "Cargo.lock", "manifest": "Cargo.toml", "package": "endo",
            "source": f"rust/endo/tests/{suite}.rs", "suite": suite,
        }
        if name in ("mutable_writer_failure_reply_loss_and_process_exit",
                    "owner_retirement_and_slot_reuse_survive_writer_failures",
                    "maintenance_process_exit_preserves_publication_and_recovers_whole_slices"):
            expected["features"].append("publication-test-hooks")
    elif suite in ("ironhorse_indexed_wake", "ironhorse_mutable_scale", "ironhorse_reference_wake"):
        expected = {
            "case": name, "features": ["native-delivery"],
            "lock": "Cargo.lock", "manifest": "Cargo.toml", "package": "endo",
            "source": f"rust/endo/tests/{suite}.rs", "suite": suite,
        }
        if name != GUEST_ROOT_SMALL:
            expected.update(ignored=True, release=True)
    elif suite in ("publication-unit", "mutable-unit", "indexed-array-unit", "array-owner-proof-unit"):
        module = {
            "publication-unit": "publication",
            "mutable-unit": "mutable_map",
            "indexed-array-unit": "indexed_array",
            "array-owner-proof-unit": "array_owner_proof",
        }[suite]
        expected = {
            "case": name, "features": ["ironhorse-vm/consensus"], "kind": "lib",
            "helpers": [f"{SQLITE}/tests/common/mod.rs"], "lock": "Cargo.lock",
            "manifest": "Cargo.toml", "package": "ironhorse-store-sqlite",
            "source": f"{SQLITE}/src/{module}.rs", "suite": "ironhorse_store_sqlite",
            "target_source": f"{SQLITE}/src/lib.rs",
        }
    elif suite == "ironhorse_delivery":
        expected = {
            "case": name, "features": ["native-delivery"],
            "helpers": [DELIVERY_TEST, "rust/endo/tests/ironhorse_delivery/checks.rs",
                        "rust/engine/targets/native/fixtures/native-indexed-publication/checks.rs"],
            "lock": "Cargo.lock", "manifest": "Cargo.toml", "package": "endo",
            "source": "rust/endo/tests/ironhorse_delivery/indexed.rs",
            "suite": suite, "target_source": DELIVERY_TEST,
        }
        if name.startswith("reference::"):
            expected["source"] = "rust/endo/tests/ironhorse_delivery/reference.rs"
            expected["helpers"][-1] = (
                "rust/engine/targets/native/fixtures/native-map-reference/checks.rs"
            )
            if name == "reference::lost_ack_keeps_identity_and_batch":
                expected["features"].append("publication-test-hooks")
        if name.startswith("cursor::"):
            expected["source"] = "rust/endo/tests/ironhorse_delivery/cursor.rs"
            expected["helpers"][-1] = (
                "rust/engine/targets/native/fixtures/native-map-cursor/checks.rs"
            )
            if name == "cursor::lost_ack_keeps_cursor_and_batch":
                expected["features"].append("publication-test-hooks")
        if name.startswith("indexed_reconcile::"):
            expected["source"] = "rust/endo/tests/ironhorse_delivery/indexed_reconcile.rs"
            expected["helpers"] = [DELIVERY_TEST]
    elif suite.endswith(".rs"):
        expected = {
            "case": name, "cwd": "rust/engine", "features": ["consensus"], "kind": "lib",
            "lock": "rust/engine/Cargo.lock", "manifest": "rust/engine/Cargo.toml",
            "package": "ironhorse-vm", "source": f"{VM}/src/{suite}",
            "suite": "ironhorse_vm", "target_source": f"{VM}/src/lib.rs",
        }
        if name in LARGE_GC_FIXTURES:
            expected["source"] = f"{VM}/tests/fixtures/native_collection_{LARGE_GC_FIXTURES[name]}.rs"
            expected["helpers"] = [f"{VM}/src/{suite}", LARGE_COLLECTION_CONTRACT]
        elif name in CHUNK_SUMMARY_UNITS:
            expected["helpers"] = [f"{VM}/src/value.rs", CHUNK_SUMMARY_CONTRACT]
        elif name in SPARSE_RANGE_UNITS:
            expected["helpers"] = SPARSE_CHUNK_HELPERS
        elif name in SPARSE_STORAGE_UNITS:
            expected["helpers"] = [path for path in SPARSE_CHUNK_HELPERS
                                   if path != expected["source"]]
        elif name in CHUNK_DIRTY_CASES:
            expected["helpers"] = [CHUNK_SUMMARY_CONTRACT]
    elif suite == "current-v38-reader":
        target = V38_READER_CONTROLS[name]
        fixture = "converted.sqlite" if target == "trial_map_session" else "ordinary.sqlite"
        expected = {
            "case": name, "features": ["ironhorse-vm/consensus"],
            "helpers": [f"{SQLITE}/tests/common/mod.rs",
                        f"{V38_FIXTURES}/README.md", f"{V38_FIXTURES}/generate.rs",
                        f"{V38_FIXTURES}/{fixture}"],
            "lock": "Cargo.lock", "manifest": "Cargo.toml",
            "package": "ironhorse-store-sqlite",
            "source": f"{SQLITE}/tests/{target}.rs", "suite": target,
        }
    else:
        expected = {
            "case": name, "features": ["ironhorse-vm/consensus"],
            "helpers": [f"{SQLITE}/tests/common/mod.rs"], "lock": "Cargo.lock",
            "manifest": "Cargo.toml", "package": "ironhorse-store-sqlite",
            "source": f"{SQLITE}/tests/{suite}.rs", "suite": suite,
        }
    if name == SPARSE_SLOT_PATCH_CASE:
        expected["features"].append("publication-test-hooks")
    if suite in V38_SUITES:
        expected["revision"] = V38_REVISION
    require(witness == expected, f"{name}: Map control configuration changed")


@cache
def historical_blob(revision, path):
    return subprocess.check_output(["git", "show", f"{revision}:{path}"], cwd=ROOT)


def authorized_child_witness(name):
    module, nested, _ = name.rpartition("::")
    if module == "registered_weak":
        source = AUTHORIZED_CHILD_REGISTERED_WEAK
    else:
        source = AUTHORIZED_CHILD_MODULES[module] if nested else AUTHORIZED_CHILD_SOURCE
    suite_sources = [AUTHORIZED_CHILD_SOURCE, *AUTHORIZED_CHILD_MODULES.values()]
    helpers = AUTHORIZED_CHILD_HELPERS + [path for path in suite_sources if path != source]
    if module == "explicit_root_throw" or name == (
        "scale::physical::public_pruning_preserves_populated_root_throw_rejection"
    ):
        helpers += [path for path in EXPLICIT_ROOT_THROW_HELPERS if path not in helpers]
    if module == "registered_weak":
        helpers += [path for path in CHILD_REGISTERED_WEAK_HELPERS if path not in helpers]
    witness = {
        "case": name, "features": ["native-delivery", "publication-test-hooks"],
        "manifest": "Cargo.toml", "lock": "Cargo.lock", "package": "endo",
        "source": source, "suite": AUTHORIZED_CHILD_SUITE, "helpers": helpers,
    }
    if nested:
        witness["target_source"] = AUTHORIZED_CHILD_SOURCE
    return witness


def explicit_root_throw_vm_witness(name):
    return {
        "case": name, "cwd": "rust/engine",
        "features": ["consensus", "native-view-harden"],
        "manifest": "rust/engine/Cargo.toml", "lock": "rust/engine/Cargo.lock",
        "package": "ironhorse-vm", "source": EXPLICIT_ROOT_THROW_SOURCE,
        "suite": EXPLICIT_ROOT_THROW_SUITE, "helpers": EXPLICIT_ROOT_THROW_HELPERS,
    }


def child_registered_weak_vm_witness(name):
    return {
        "case": name, "cwd": "rust/engine",
        "features": ["consensus", "native-view-harden"],
        "manifest": "rust/engine/Cargo.toml", "lock": "rust/engine/Cargo.lock",
        "package": "ironhorse-vm", "source": CHILD_REGISTERED_WEAK_SOURCE,
        "suite": CHILD_REGISTERED_WEAK_SUITE, "helpers": CHILD_REGISTERED_WEAK_HELPERS,
    }


def audit_witnesses(recipe, mode):
    for name, witness in recipe[mode].items():
        if mode == "map_controls":
            audit_map_control(name, witness)
        else:
            require("revision" not in witness, f"{name}: unexpected historical revision")
        if mode == "delivery":
            require(name == witness["case"], f"{name}: delivery case changed")
            if name.startswith("ironhorse_delivery::"):
                require(witness == {
                    "case": name, "kind": "lib", "source": "rust/endo/src/ironhorse_delivery.rs",
                    "target_source": "rust/endo/src/lib.rs", "manifest": "Cargo.toml",
                    "lock": "Cargo.lock", "package": "endo", "features": ["native-delivery"],
                    "suite": "endo",
                }, f"{name}: Endo unit control changed")
            elif name in ITERATOR_LOOKUP_GUEST or name == ITERATOR_LOOKUP_PROFILE:
                require(witness == {
                    "case": name, "features": ["native-delivery"], "package": "endo",
                    "suite": "ironhorse_iterator_lookup", "source": "rust/endo/tests/ironhorse_iterator_lookup.rs",
                    "manifest": "Cargo.toml", "lock": "Cargo.lock",
                    "helpers": ITERATOR_LOOKUP_HELPERS + ["rust/endo/src/ironhorse_delivery.rs"],
                }, f"{name}: iterator lookup consumer configuration changed")
            elif name in AUTHORIZED_CHILD_CASES:
                require(witness == authorized_child_witness(name),
                        f"{name}: authorized child consumer configuration changed")
            elif name in EXPLICIT_ROOT_THROW_VM_CASES:
                require(witness == explicit_root_throw_vm_witness(name),
                        f"{name}: explicit root throw VM configuration changed")
            elif name in OWNED_ROOT_CASES:
                require(witness == {
                    "case": name, "cwd": "rust/engine",
                    "features": ["consensus", "native-view-harden"],
                    "manifest": "rust/engine/Cargo.toml", "lock": "rust/engine/Cargo.lock",
                    "package": "ironhorse-vm", "source": OWNED_ROOT_SOURCE,
                    "suite": "native_owned_root", "helpers": OWNED_ROOT_HELPERS,
                }, f"{name}: owned root configuration changed")
            elif name in CHILD_REGISTERED_WEAK_VM_CASES:
                require(witness == child_registered_weak_vm_witness(name),
                        f"{name}: registered weak child catalog configuration changed")
            elif name in REGISTERED_WEAK_CASES:
                stored = name == REGISTERED_WEAK_STORED
                expected = {
                    "features": ["native-delivery"], "package": "endo", "manifest": "Cargo.toml",
                    "lock": "Cargo.lock", "suite": "ironhorse_registered_weak_constructor",
                    "source": "rust/endo/tests/ironhorse_registered_weak_constructor.rs",
                } if stored else {
                    "cwd": "rust/engine", "features": ["consensus", "native-view-harden"],
                    "manifest": "rust/engine/Cargo.toml", "lock": "rust/engine/Cargo.lock",
                    "package": "ironhorse-vm", "suite": "native_registered_weak_constructor",
                    "source": f"{VM}/tests/native_registered_weak_constructor.rs",
                }
                require(witness == {"case": name, "helpers": REGISTERED_WEAK_INPUTS, **expected},
                        f"{name}: registered weak constructor configuration changed")
            elif name in COMPUTED_KEY_GUEST:
                require(witness == {
                    "case": name, "features": ["native-delivery"], "package": "endo",
                    "source": "rust/endo/tests/ironhorse_computed_key_readiness.rs",
                    "suite": "ironhorse_computed_key_readiness", "manifest": "Cargo.toml", "lock": "Cargo.lock",
                    "helpers": [*COMPUTED_KEY_HELPERS, f"{VM}/src/interp/link.rs", "rust/endo/src/ironhorse_delivery.rs"],
                }, f"{name}: computed key consumer configuration changed")
            elif name in ITERATOR_LOOKUP_UNITS:
                require(witness == {
                    "case": name, "features": ["consensus", "native-view-harden"], "package": "ironhorse-vm",
                    "suite": "ironhorse_vm", "kind": "lib", "cwd": "rust/engine",
                    "target_source": f"{VM}/src/lib.rs", "source": f"{VM}/tests/fixtures/iterator_lookup_d2.rs",
                    "manifest": "rust/engine/Cargo.toml", "lock": "rust/engine/Cargo.lock",
                    "helpers": ITERATOR_LOOKUP_HELPERS,
                }, f"{name}: iterator lookup VM configuration changed")
            elif name in FUNCTION_RESTORE_CASES:
                require(witness == {
                    "case": name, "cwd": "rust/engine",
                    "features": ["ironhorse-vm/consensus", "ironhorse-vm/native-view-harden"],
                    "helpers": FUNCTION_RESTORE_HELPERS, "lock": "rust/engine/Cargo.lock",
                    "manifest": "rust/engine/Cargo.toml", "package": "ironhorse-snapshot",
                    "source": "rust/engine/ironhorse-snapshot/tests/functions_carry.rs",
                    "suite": "functions_carry",
                }, f"{name}: retained function configuration changed")
            elif name in SHARED_EVALUATOR_CASES:
                require(witness == {
                    "case": name, "cwd": "rust/engine",
                    "features": ["ironhorse-vm/consensus", "ironhorse-vm/native-view-harden"],
                    "helpers": SHARED_EVALUATOR_HELPERS, "lock": "rust/engine/Cargo.lock",
                    "manifest": "rust/engine/Cargo.toml", "package": "ironhorse-snapshot",
                    "source": SHARED_EVALUATOR_SOURCE, "suite": "shared_machine",
                }, f"{name}: shared evaluator configuration changed")
            elif name in RESTORE_RESERVE_REQUIREMENTS:
                require(witness == {
                    "case": name, "features": ["native-delivery"], "helpers": RESTORE_RESERVE_HELPERS,
                    "lock": "Cargo.lock", "manifest": "Cargo.toml", "package": "endo",
                    "source": f"rust/endo/tests/{RESTORE_RESERVE_SUITE}.rs",
                    "suite": RESTORE_RESERVE_SUITE,
                }, f"{name}: recovery reserve configuration changed")
            elif name in BOUNDARY_CASES:
                target = "rust/endo/tests/ironhorse_delivery_boundaries.rs"
                expected = {
                    "case": name, "features": ["native-delivery"], "source": target,
                    "lock": "Cargo.lock", "manifest": "Cargo.toml", "package": "endo",
                    "suite": "ironhorse_delivery_boundaries",
                }
                if name in TRANSACTION_CRASH_CASES:
                    expected.update(features=["native-delivery", "publication-test-hooks"],
                                    helpers=["rust/endo/tests/ironhorse_delivery/boundary.rs"])
                if "::" in name:
                    module = name.split("::")[0]
                    expected.update(target_source=target, helpers=[target],
                                    source=f"rust/endo/tests/ironhorse_delivery/{module}.rs")
                    if module == "sort_s1":
                        expected["helpers"].append(SORT_ORACLE)
                    if module == "typed_sort":
                        expected["helpers"].append(TYPED_SORT_ORACLE)
                    if module == "array_attributes":
                        expected["helpers"].append(ARRAY_ORACLE)
                    if name == RELINK_CONSUMER:
                        expected["helpers"].extend(RELINK_HELPERS)
                    if name == PENDING_JSON_CASE:
                        expected["helpers"].extend(f"{VM}/src/interp/{path}" for path in
                                                   ("boot.rs", "link.rs", "natives/array.rs"))
                    if module == "combined_discovery":
                        expected["helpers"].append("rust/endo/src/ironhorse_delivery.rs")
                        if name == COMBINED_MIXED_CASE:
                            expected["helpers"].extend([
                                *COMBINED_RUNTIME_HELPERS, COMBINED_CAPTURE_SOURCE,
                                SORT_ORACLE, TYPED_SORT_ORACLE, *sorted(COMBINED_DIGESTS),
                            ])
                        else:
                            expected["helpers"].append(f"{VM}/src/interp/delivery.rs")
                            expected["helpers"].append(f"{COMBINED_CONTRACT}.md")
                    if name in REACTION_PACKETS:
                        directory, digests = REACTION_PACKETS[name]
                        expected["helpers"].extend(f"{directory}/{file}" for file in sorted(digests))
                require(witness == expected, f"{name}: delivery boundary configuration changed")
            elif witness["package"] == "endo":
                helpers = [] if name == "harden_with_prefix" else [
                    "rust/endo/tests/ironhorse_delivery/checks.rs",
                ]
                if name == "q1_unpublished_replay":
                    helpers.append("rust/endo/tests/ironhorse_delivery/q1_replay.rs")
                require(witness["source"] == DELIVERY_TEST
                        and witness["suite"] == "ironhorse_delivery"
                        and witness["features"] == ["native-delivery"]
                        and witness["manifest"] == "Cargo.toml"
                        and witness["lock"] == "Cargo.lock"
                        and witness.get("helpers", []) == helpers,
                        f"{name}: Endo delivery configuration changed")
            if name.startswith("interp::natives::array::sort_s1_tests::"):
                require(witness == {
                    "case": name, "kind": "lib", "cwd": "rust/engine",
                    "source": f"{VM}/tests/fixtures/sort_s1.rs",
                    "helpers": [f"{VM}/src/interp/{path}" for path in
                                ("natives/array.rs", "coerce.rs", "delivery.rs")],
                    "target_source": f"{VM}/src/lib.rs", "manifest": "rust/engine/Cargo.toml",
                    "lock": "rust/engine/Cargo.lock", "package": "ironhorse-vm",
                    "features": ["consensus", "native-view-harden"], "suite": "ironhorse_vm",
                }, f"{name}: S1 interruption configuration changed")
            if name in TYPED_SORT_UNIT_SOURCES:
                expected = {
                    "case": name, "kind": "lib", "cwd": "rust/engine",
                    "source": TYPED_SORT_UNIT_SOURCES[name],
                    "target_source": f"{VM}/src/lib.rs", "manifest": "rust/engine/Cargo.toml",
                    "lock": "rust/engine/Cargo.lock", "package": "ironhorse-vm",
                    "features": ["consensus", "native-view-harden"], "suite": "ironhorse_vm",
                }
                if name in TYPED_SORT_UNIT_CASES:
                    expected["helpers"] = TYPED_SORT_UNIT_HELPERS
                require(witness == expected, f"{name}: T1 unit configuration changed")
            if name in INTRINSIC_CASES | COMBINED_VM_CASES | HOST_ADMISSION_CASES | RELINK_CASES | SPARSE_VIEW_CASES:
                if name in SPARSE_VIEW_CASES:
                    source, helpers = SPARSE_VIEW_SOURCE, SPARSE_VIEW_HELPERS
                elif name in HOST_ADMISSION_CASES:
                    source = HOST_ADMISSION_SOURCE
                    helpers = HOST_ADMISSION_HELPERS
                elif name in RELINK_CASES:
                    if name in RELINK_LINK_UNITS:
                        source = f"{VM}/src/interp/link.rs"
                        helpers = [*RELINK_HELPERS[1:], f"{VM}/src/interp/property/keys.rs"]
                    else:
                        source = RELINK_SOURCE
                        helpers = [f"{VM}/src/interp/tests.rs", *RELINK_HELPERS]
                elif name in INTRINSIC_CASES:
                    source = f"{VM}/src/interp/tests/intrinsic_identity.rs"
                    helpers = INTRINSIC_HELPERS
                elif name in COMBINED_GUARD_CASES:
                    source = f"{VM}/tests/fixtures/array_discovery_d1.rs"
                    helpers = [
                        *COMBINED_RUNTIME_HELPERS, f"{VM}/src/property_index.rs",
                        f"{COMBINED_CONTRACT}.md",
                    ]
                else:
                    source = COMBINED_CAPTURE_SOURCE
                    helpers = [
                        *COMBINED_RUNTIME_HELPERS, f"{VM}/src/interp/natives/typed_sort_t1.rs",
                        f"{COMBINED_CONTRACT}.md", f"{COMBINED_CONTRACT}.json",
                    ]
                require(witness == {
                    "case": name, "kind": "lib", "cwd": "rust/engine", "source": source,
                    "helpers": helpers, "target_source": f"{VM}/src/lib.rs",
                    "manifest": "rust/engine/Cargo.toml", "lock": "rust/engine/Cargo.lock",
                    "package": "ironhorse-vm", "features": ["consensus", "native-view-harden"],
                    "suite": "ironhorse_vm",
                }, f"{name}: intrinsic/discovery unit configuration changed")
            if name == ARRAY_INDEX_CASE or name in PENDING_NAME_CASES | PREPARED_ITERATOR_CASES | COMPUTED_KEY_UNITS:
                helpers = PENDING_NAME_HELPERS if name in PENDING_NAME_CASES else [f"{VM}/src/interp/property.rs"]
                source = DUPLICATE_NAME_SOURCES.get(name, f"{VM}/src/interp/tests.rs")
                if name in COMPUTED_KEY_UNITS:
                    source, helpers = f"{VM}/src/interp/link.rs", COMPUTED_KEY_HELPERS
                elif name in PREPARED_ITERATOR_CASES:
                    source = f"{VM}/src/interp/link.rs"
                    helpers = PREPARED_ITERATOR_HELPERS
                elif name in DUPLICATE_NAME_SOURCES:
                    helpers = [path for path in helpers if path != source]
                    helpers += [f"{VM}/src/interp/tests.rs",
                                "rust/engine/spec/registries/native-combined-source-work.md"]
                require(witness == {
                    "case": name, "kind": "lib", "cwd": "rust/engine",
                    "source": source,
                    "helpers": helpers,
                    "target_source": f"{VM}/src/lib.rs", "manifest": "rust/engine/Cargo.toml",
                    "lock": "rust/engine/Cargo.lock", "package": "ironhorse-vm",
                    "features": ["consensus", "native-view-harden"], "suite": "ironhorse_vm",
                }, f"{name}: Array source configuration changed")
            if witness["package"] == "ironhorse-vm":
                require(witness["features"] == ["consensus", "native-view-harden"],
                        f"{name}: VM delivery configuration changed")
        paths = witness_paths(witness) | {witness["manifest"], witness["lock"]}
        if witness.get("revision"):
            blobs = {path: historical_blob(witness["revision"], path) for path in sorted(paths)}
            source = blobs[witness["source"]].decode()
        else:
            for path in sorted(paths):
                require((ROOT / path).is_file(), f"{name}: missing input {path}")
            source = (ROOT / witness["source"]).read_text()
        case = witness["case"].split("::")[-1]
        declaration = rf"\bfn\s+{re.escape(case)}\s*\("
        if mode in ("delivery", "map_controls") and witness["suite"] == "ironhorse_delivery":
            declaration += rf"|^paired!\({re.escape(case)}\);"
        require(re.search(declaration, source, re.MULTILINE),
                f"{name}: named {mode} test missing from source")


def distinct_strings(values):
    return (isinstance(values, list) and bool(values)
            and all(isinstance(value, str) and value.strip() for value in values)
            and len(set(values)) == len(values))


def engine_path(path):
    require(not Path(path).is_absolute(), f"M5 plan path must be relative: {path}")
    canonical = os.path.normpath(f"rust/engine/{path}")
    require(canonical.startswith(("rust/engine/", "rust/endo/"))
            or canonical in BUILD_INPUTS, f"M5 plan path outside owned roots: {path}")
    require(os.path.relpath(canonical, "rust/engine") == path,
            f"M5 plan path is not canonical: {path}")
    return canonical


def read_m5_plans(requirements):
    plans = {}
    for name, cases in M5_PLANS.items():
        file = f"targets/native/recipes/{name}.json"
        plan = read_json(ENGINE / file)
        require(isinstance(plan, dict) and plan.keys() == {
            "id", "state", "activation", "owner", "inherited_revision", "starting_revision",
            "observation_packet", "cases", "reverse_requirements", "areas", "reverse_areas",
            "activation_inputs",
        } and plan["id"] == name and plan["state"] == "provisional"
            and plan["activation"] == "planned", f"{name}: expected a planned-only M5 recipe")
        require(plan["inherited_revision"] == BASELINE
                and isinstance(plan["starting_revision"], str)
                and re.fullmatch(r"[0-9a-f]{40}", plan["starting_revision"])
                and isinstance(plan["owner"], str) and plan["owner"].strip()
                and distinct_strings(plan["observation_packet"])
                and distinct_strings(plan["activation_inputs"]),
                f"{name}: invalid M5 planning metadata")
        require(isinstance(plan["cases"], dict) and plan["cases"].keys() == cases
                and isinstance(plan["areas"], dict), f"{name}: invalid M5 case or area roster")
        by_requirement = {}
        by_area = {}
        for case, entry in plan["cases"].items():
            fields = {"requirements", "areas", "baseline"}
            require(isinstance(entry, dict) and entry.keys() in (fields, fields | {"observation"})
                and entry["baseline"] == "missing"
                and distinct_strings(entry["requirements"])
                and set(entry["requirements"]) <= M5_NODES.keys()
                and distinct_strings(entry["areas"])
                and set(entry["areas"]) <= plan["areas"].keys(),
                f"{name}/{case}: invalid M5 planned case")
            if "observation" in entry:
                observation = entry["observation"]
                require(isinstance(observation, dict) and observation.keys() == {"witness", "evidence"}
                        and all(isinstance(p, str) for p in observation.values())
                        and observation["witness"] in {
                            path for area in entry["areas"] for path in plan["areas"][area]
                        } and observation["evidence"].startswith("targets/native/evidence/")
                        and all((ROOT / engine_path(p)).is_file() for p in observation.values()),
                        f"{name}/{case}: invalid M5 observation")
            for req in entry["requirements"]:
                by_requirement.setdefault(req, []).append(case)
            for area in entry["areas"]:
                by_area.setdefault(area, []).append(case)
        for field, inverse in (("reverse_requirements", by_requirement),
                               ("reverse_areas", by_area)):
            reverse = plan[field]
            require(isinstance(reverse, dict) and reverse.keys() == inverse.keys()
                    and all(distinct_strings(reverse[key]) and
                            set(reverse[key]) == set(values) for key, values in inverse.items()),
                    f"{name}: invalid {field}")
        require(by_area.keys() == plan["areas"].keys()
                and all(distinct_strings(paths) for paths in plan["areas"].values()),
                f"{name}: missing or unused M5 area paths")
        shared = [engine_path(path) for path in [file, *plan["observation_packet"]]]
        area_paths = {
            area: [engine_path(path) for path in paths] for area, paths in plan["areas"].items()
        }
        plans[name] = {
            "recipe": engine_path(file),
            "status": "planned",
            "paths": shared,
            "cases": {
                case: {
                    **entry,
                    "paths": sorted({path for area in entry["areas"] for path in area_paths[area]}),
                }
                for case, entry in plan["cases"].items()
            },
        }
        for req, matching in by_requirement.items():
            obligation = requirements.setdefault(req, {
                "node": M5_NODES[req],
                "pending": "Independent executable M5 qualification remains pending.",
                "m5_plans": {},
            })
            obligation["m5_plans"][name] = {
                "recipe": engine_path(file),
                "status": "planned",
                "cases": {case: plans[name]["cases"][case] for case in matching},
            }
    require(M5_NODES.keys() <= requirements.keys(), "M5 planning requirement missing")
    return plans


def audit_m5_ownership(recipe, mappings):
    expected = {}
    for plan in recipe["m5_plans"].values():
        for case in plan["cases"].values():
            for path in [*plan["paths"], *case["paths"]]:
                expected.setdefault(path, set()).update(case["requirements"])
    actual = {
        path: ids for path, mapping in mappings.items()
        if (ids := set(mapping["requirements"]) & M5_NODES.keys())
    }
    require(actual == expected, "M5 planning paths and ownership mapping disagree")


def native_recipe():
    hardening = read_json(NATIVE / "recipes/uint8array-harden.json")
    delivery = read_json(NATIVE / "recipes/native-delivery.json")
    require(hardening["state"] == delivery["state"] == "provisional",
            "native recipes can only record provisional observations")
    requirements = hardening["requirements"].copy()
    for req, obligation in delivery["requirements"].items():
        inherited = requirements.get(req)
        if inherited is not None:
            require(inherited["node"] == obligation["node"],
                    f"{req}: native recipes disagree on the graph node")
            obligation = {
                **inherited, **obligation,
                "pending": f"{inherited['pending']} {obligation['pending']}",
            }
        requirements[req] = obligation
    plan = read_json(NATIVE / MAP_PLAN)
    require(plan.keys() == {
        "id", "state", "activation", "scope", "observation_packet", "requirements",
        "deferred_requirements", "historical_controls", "registration", "manual_matrix",
    } and plan["id"] == "native-map-numeric-pilot"
        and plan["state"] == "provisional" and plan["activation"] == "planned",
        "native Map recipe must remain a planning recipe until executable registration")
    pilot = plan["requirements"]
    deferred = plan["deferred_requirements"]
    require(pilot.keys() == MAP_PILOT_REQUIREMENTS
            and not (pilot.keys() & deferred.keys() or
                     (pilot.keys() | deferred.keys()) & requirements.keys()),
            "invalid or overlapping native Map planning requirements")
    for section, status in ((pilot, "planned"), (deferred, "deferred")):
        for req, obligation in section.items():
            require(obligation.keys() == {"node", "pending"},
                    f"{req}: native Map planning requirement cannot register a witness")
            requirements[req] = {
                **obligation,
                "map_plan": {
                    "recipe": f"targets/native/{MAP_PLAN}", "status": status,
                    **({"manual_matrix": plan["manual_matrix"]} if status == "planned" else {}),
                },
            }
    controls = read_json(NATIVE / MAP_CONTROL_RECIPE)
    require(controls["state"] == "provisional" and controls["id"] == "native-map-controls"
            and controls["requirements"].keys() <= pilot.keys() | deferred.keys() | RECLAMATION_CASES.keys()
            and RECLAMATION_CASES.keys() <= controls["requirements"].keys(),
            "invalid Map controls recipe")
    for req, obligation in controls["requirements"].items():
        if req in RECLAMATION_CASES:
            require(req not in requirements and obligation.keys() == {"map_controls", "node", "pending"}
                    and obligation["node"] == "native-physical-reclamation"
                    and set(obligation["map_controls"]) == RECLAMATION_CASES[req],
                    f"{req}: invalid physical reclamation mapping")
            requirements[req] = obligation
            continue
        require(obligation.keys() == {"map_controls"}, f"{req}: invalid Map control mapping")
        requirements[req].update(obligation)
    m5_plans = read_m5_plans(requirements)
    return {
        **hardening, "m5_plans": m5_plans, "delivery": delivery["delivery"], "map_controls": controls["map_controls"],
        "requirements": requirements,
    }


def load(witness_modes=MODES):
    audit_sort_packet()
    audit_typed_sort_packet()
    audit_array_packet()
    audit_reaction_packet()
    audit_combined_packet()
    inventory = read_json(NATIVE / "ownership.json")
    recipe = native_recipe()
    audit_inventory(inventory, current_sources())
    audit_recipe(recipe, inventory["owned_paths"], witness_modes, inventory["review_paths"])
    return inventory, recipe


def cargo_test(witness):
    cwd = Path(witness.get("cwd", "."))
    manifest = Path(witness["manifest"]).relative_to(cwd)
    historical = witness.get("revision")
    cargo = ["cargo", f"+{V38_TOOLCHAIN}"] if historical else ["cargo"]
    args = [
        *cargo, "test", "--locked", "--manifest-path", str(manifest),
        "--color", "never", "--message-format=json", "-p", witness["package"],
    ]
    if witness.get("release"):
        args.append("--release")
    if witness["features"]:
        args.extend(["--features", ",".join(witness["features"])])
    if witness.get("kind") == "lib":
        args.append("--lib")
    else:
        args.extend(["--test", witness["suite"]])
    args.extend([witness["case"], "--", "--exact"])
    if witness.get("ignored"):
        args.append("--ignored")
    if witness.get("ignored") or witness.get("show_output"):
        args.append("--show-output")
    return args


def require_indexed_matrix(output):
    cases = {"first", "middle", "last", "sample", "gap", "outside", "plain"}
    expected = {(size, case) for size in (1024, 1_000_000) for case in cases}
    rows = [json.loads(line[5:]) for line in output.splitlines() if line.startswith("M4P1 ")]
    require(len(rows) == len(expected)
            and {(row.get("size"), row.get("case")) for row in rows} == expected,
            "indexed wake requires all 14 distinct child cases")
    for case in cases:
        pair = [r for r in rows if r["case"] == case]
        require(pair[0]["slotReads"] == pair[1]["slotReads"]
                and pair[0]["raw"] == pair[1]["raw"],
                f"{case}: direct slot count or raw receipt changed across scales")


def reference_marker(index):
    # Advance the independent marker stream by composing powers of the affine step.
    a, b, x = 1664525, 1013904223, 0x57ab376d
    steps = index + 1
    while steps:
        if steps & 1:
            x = (a * x + b) & 0xffffffff
        a, b = (a * a) & 0xffffffff, (a * b + b) & 0xffffffff
        steps >>= 1
    return x


def require_reference_matrix(output):
    cases = ("first", "middle", "last", "sample", "miss", "plain", "edit", "alias")
    expected = {(size, case) for size in (1024, 1_000_000) for case in cases}
    rows = [json.loads(line[5:]) for line in output.splitlines() if line.startswith("M4R1 ")]
    by_case = {(row.get("size"), row.get("case")): row for row in rows}
    require(len(rows) == len(expected) and by_case.keys() == expected,
            "reference publication requires all sixteen distinct child cases")
    for case in cases:
        small, large = (by_case[size, case] for size in (1024, 1_000_000))
        for row in (small, large):
            size = row["size"]
            index = {"first": 0, "middle": size // 2, "last": size - 1}.get(case, 0x57461 % size)
            value = case not in ("miss", "plain")
            hit = value and case != "alias"
            counts = dict(keys=int(case not in ("plain", "alias")), rows=int(hit),
                          kindReads=2 * int(hit), kindRows=2 * int(hit), order=0, scans=0,
                          headerWrites=0, entryWrites=0, retire=0, trace=0, puts=0,
                          deletes=0, mapBytes=0, controlWrites=0)
            require(all(type(row.get(k)) is int and row[k] == v for k, v in counts.items())
                    and all(type(row.get(k)) is int and row[k] > 0
                            for k in ("raw", "slotReads", "steps", "logicalBytes")),
                    f"{case}: unexpected reference footprint")
            marker = [0] if case == "miss" else []
            if value:
                n = (reference_marker(index) + int(case in ("edit", "alias"))) & 0xffffffff
                marker = list(n.to_bytes(4, "little"))
            observations = dict(marker=marker, selected=[index] if hit else [],
                                referenceKinds=[4 * index, 4 * index + 2] if hit else [],
                                bodies=[4 * index + 2, 4 * index + 3] if value else [])
            require(all(row.get(k) == v and all(type(i) is int for i in row[k])
                        for k, v in observations.items()),
                    f"{case}: incorrect marker or unrelated reference access")
        require(small["raw"] == large["raw"] and small["slotReads"] == large["slotReads"],
                f"{case}: reference charge or direct slot count changed across scales")


def require_mutable_matrix(output):
    cases = ("replace", "delete", "insert", "clear", "reuse")
    expected = {(size, case) for size in (1024, 1_000_000) for case in cases}
    rows = [json.loads(line[5:]) for line in output.splitlines() if line.startswith("M4P2 ")]
    by_case = {(row.get("size"), row.get("case")): row for row in rows}
    require(len(rows) == len(expected) and by_case.keys() == expected,
            "mutable publication requires all ten distinct child cases")
    for case in cases:
        small, large = (by_case[size, case] for size in (1024, 1_000_000))
        put = int(case in ("replace", "insert", "reuse"))
        delete = int(case == "delete")
        header = int(case != "replace")
        counts = dict(ordered=0, projections=0, traced=0, scans=0,
                      rows=int(case in ("replace", "delete")), keys=int(case != "clear"),
                      puts=put, deletes=delete, entryWrites=put + delete, headerWrites=header,
                      controlWrites=int(case in ("insert", "delete", "reuse")),
                      mapBytes=65 * put + 24 * delete + 32 * header)
        for row in (small, large):
            require(all(type(row.get(k)) is int and row[k] == v for k, v in counts.items())
                    and all(type(row.get(k)) is int and row[k] > 0
                            for k in ("raw", "slotReads", "steps", "logicalBytes")),
                    f"{case}: unexpected point publication footprint")
        surcharge = 8 * (1_000_000 - 1024) if case == "clear" else 0
        require(small["raw"] + surcharge == large["raw"]
                and small["slotReads"] == large["slotReads"],
                f"{case}: unexpected charge or direct slot count across scales")


def require_cursor_matrix(output):
    # Counts include resume, publication, and the proof read in each child.
    cases = {
        #          ordered, projections, keys, rows, writes
        "create": (0, 0, 0, 0, 0),
        "first": (2, 0, 0, 2, 0),
        "delete": (1025, 1024, 512, 513, 512),
        "gap": (1, 0, 0, 1, 0),
        "clear": (0, 0, 0, 0, 1),
        "retired": (1, 0, 0, 1, 0),
        "done": (0, 0, 0, 0, 0),
    }
    rows = [json.loads(line[5:]) for line in output.splitlines() if line.startswith("M4C1 ")]
    expected = {(size, name) for size in (1024, 1_000_000) for name in cases}
    by_case = {(row.get("size"), row.get("case")): row for row in rows}
    require(len(rows) == len(expected) and by_case.keys() == expected,
            "cursor publication requires all fourteen distinct child cases")
    fields = ("ordered", "projections", "keys", "rows", "writes")
    for name, counts in cases.items():
        small, large = (by_case[size, name] for size in (1024, 1_000_000))
        footprint = dict(zip(fields, counts), trace=0, scans=0)
        for row in (small, large):
            require(all(type(row.get(k)) is int and row[k] == v for k, v in footprint.items())
                    and all(type(row.get(k)) is int and row[k] > 0
                            for k in ("raw", "slots", "steps", "logicalBytes")),
                    f"{name}: unexpected cursor footprint")
        surcharge = 8 * (1_000_000 - 1024) if name == "clear" else 0
        require(small["raw"] + surcharge == large["raw"] and small["slots"] == large["slots"],
                f"{name}: cursor charge or direct slot count changed across scales")


def verdict(witness, output, status, source_root=ROOT, retained=None, retain=False):
    case = witness["case"]
    require(status == 0, f"{case}: Cargo exited {status}")
    require(re.findall(r"^running (\d+) tests?$", output, re.MULTILINE) == ["1"],
            f"{case}: expected exactly one test to run")
    require(re.findall(r"^test (.+?) \.\.\. (.+)$", output, re.MULTILINE) == [(case, "ok")],
            f"{case}: exact passing test verdict missing")
    require(re.search(r"^test result: ok\. 1 passed; 0 failed; 0 ignored;", output, re.MULTILINE),
            f"{case}: unexpected test summary")

    if case == "indexed_wake_matrix":
        require_indexed_matrix(output)
    if case == "mutable_point_matrix":
        require_mutable_matrix(output)
    if case == "reference_wake_matrix":
        require_reference_matrix(output)
    if case == "cursor_matrix":
        require_cursor_matrix(output)
    artifacts = []
    features = {}
    legacy_vm_features = set()
    kind = witness.get("kind", "test")
    target_source = witness.get("target_source", witness["source"])
    for line in output.splitlines():
        if not line.startswith("{"):
            continue
        item = json.loads(line)
        if item.get("reason") != "compiler-artifact":
            continue
        package = item["package_id"]
        features.setdefault(package, set()).add(tuple(item["features"]))
        target = item["target"]
        if (witness.get("revision")
                and item["manifest_path"] == str(source_root / VM / "Cargo.toml")):
            legacy_vm_features.add(tuple(sorted(item["features"])))
        if (
            item["executable"]
            and target["kind"] == [kind]
            and item["profile"]["test"]
            and target["name"] == witness["suite"]
            and Path(target["src_path"]).resolve() == source_root / target_source
        ):
            if witness.get("revision"):
                require(item["manifest_path"] == str(source_root / SQLITE / "Cargo.toml")
                        and item["profile"]["opt_level"] == "0"
                        and item["profile"]["debug_assertions"] and item["profile"]["overflow_checks"]
                        and not item["features"],
                        f"{case}: historical SQLite test build profile changed")
            artifacts.append(Path(item["executable"]))
    require(len(artifacts) == 1, f"{case}: exact Cargo test artifact missing or ambiguous")
    executable = artifacts[0]
    if witness.get("revision"):
        require(legacy_vm_features == {("consensus", "default", "deterministic-math")},
                f"{case}: historical VM feature profile changed")
        require(retained is not None and executable.is_relative_to(source_root / "target"),
                f"{case}: historical Cargo test artifact outside the isolated build")
        if retain:
            require(executable.is_file(), f"{case}: historical test executable missing")
            retained.parent.mkdir(exist_ok=True)
            if not retained.exists():
                shutil.copy2(executable, retained)
            require(digest(executable) == digest(retained),
                    f"{case}: historical suite executable changed across cases")
    artifact = retained if retained is not None else executable
    require(artifact.is_file(), f"{case}: Cargo test executable missing: {artifact}")
    return {
        "case": case,
        "result": "ok",
        "executable": str(executable),
        "executable_sha256": digest(artifact),
        "cargo_artifact_features": {key: sorted(value) for key, value in features.items()},
        **({"retained_executable": str(retained)} if retained is not None else {}),
    }


def tracked_inputs():
    inputs = command([
        "git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--",
        *sorted(BUILD_INPUTS), ".cargo", "rust/engine/.cargo", "rust/engine/spec",
        "rust/engine/targets/native", "rust/engine/targets/rust",
        ".github/workflows/ironhorse-spec.yml",
        ":(glob)rust/engine/ironhorse-*/tests/**", "rust/engine/xs-oracle/tests", SQLITE,
        ":(glob)rust/endo/tests/ironhorse_*.rs", ":(glob)rust/endo/tests/ironhorse_*/**",
    ])
    return {path for path in inputs.rstrip("\0").split("\0")
            if "__pycache__" not in Path(path).parts
            and not path.startswith("rust/engine/targets/native/evidence/")}


def fingerprint(output, mode="smoke"):
    paths = current_sources() | tracked_inputs()
    if mode in ("delivery", "map_controls"):
        paths |= DELIVERY_GENERATED | ENDO_LIB_TEST_FIXTURES
        paths |= set(command([
            "git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--",
            "rust/endo/src", "rust/endo/xsnap", "rust/endo_iroh",
            "package.json", "yarn.lock", ".yarnrc.yml", "packages/daemon/scripts",
        ]).split("\0")) - {""}
    require(not any((ROOT / path).is_relative_to(output) for path in paths),
            "observation directory overlaps an input path")
    files = {}
    for path in sorted(paths):
        source = ROOT / path
        require(source.is_file() and not source.is_symlink(), f"input missing: {path}")
        files[path] = digest(source)
    submodule = command(["git", "submodule", "status", "--recursive"])
    require(not any(line.startswith(("+", "-", "U")) for line in submodule.splitlines()),
            f"initialize pinned submodules first: {submodule}")
    require(not command(["git", "status", "--porcelain", "--untracked-files=normal"],
                        cwd=ROOT / "c/moddable"), "Moddable submodule has local changes")
    return {
        "head": command(["git", "rev-parse", "HEAD"]),
        "submodules": submodule,
        "cargo": command(["cargo", "-vV"]),
        "rustc": command(["rustc", "-vV"]),
        "platform": platform.platform(),
        "build_environment": {
            name: os.environ[name] for name in [
                "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET", "CARGO_INCREMENTAL",
                "RUST_MIN_STACK", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS",
                "RUSTUP_TOOLCHAIN", "RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
            ] if name in os.environ
        },
        "files": files,
    }


def historical_identity(witnesses):
    selected = [witness for witness in witnesses if witness.get("revision")]
    if not selected:
        return None
    require(all(witness["revision"] == V38_REVISION for witness in selected),
            "unrecognized historical checkout")
    paths = {*V38_ARCHIVE_INPUTS[:-1], f"{SQLITE}/Cargo.toml", f"{VM}/Cargo.toml"}
    for witness in selected:
        paths |= witness_paths(witness) | {witness["manifest"], witness["lock"]}
    rust_toolchain = tomllib.loads(historical_blob(V38_REVISION, "rust-toolchain.toml").decode())
    require(rust_toolchain["toolchain"]["channel"] == V38_TOOLCHAIN,
            "historical Rust toolchain pin changed")
    return {
        "revision": V38_REVISION,
        "tree": command(["git", "rev-parse", f"{V38_REVISION}^{{tree}}"]),
        "cargo": command(["cargo", f"+{V38_TOOLCHAIN}", "-vV"]),
        "rustc": command(["rustc", f"+{V38_TOOLCHAIN}", "-vV"]),
        "files": {path: hashlib.sha256(historical_blob(V38_REVISION, path)).hexdigest()
                  for path in sorted(paths)},
    }


def materialize_historical(root, identity):
    with tempfile.TemporaryFile() as archive:
        subprocess.run(["git", "archive", "--format=tar", identity["revision"],
                        *V38_ARCHIVE_INPUTS], cwd=ROOT, stdout=archive, check=True)
        archive.seek(0)
        subprocess.run(["tar", "-xf", "-", "-C", str(root)], stdin=archive, check=True)
    require(all(digest(root / path) == expected for path, expected in identity["files"].items()),
            "historical checkout differs from pinned source")


def observation_for(witness, log, status, source_root, output, retain=False):
    retained = (output / "historical-executables" / witness["suite"]
                if witness.get("revision") else None)
    return {
        **verdict(witness, log.read_text(errors="replace"), status, source_root, retained, retain),
        "command": cargo_test(witness), "cwd": witness.get("cwd", "."), "exit": status,
        "log_sha256": digest(log),
        **({"revision": witness["revision"]} if witness.get("revision") else {}),
    }


def run(output, recipe, mode="smoke"):
    require(not output.is_relative_to(ROOT), "place observations outside the repository")
    inputs = fingerprint(output, mode)
    output.mkdir()
    observations = {}
    historical = historical_identity(recipe[mode].values())
    checkout = tempfile.TemporaryDirectory(prefix="ironhorse-v38-") if historical else nullcontext(ROOT)
    with checkout as workspace:
        historical_root = Path(workspace).resolve()
        if historical:
            materialize_historical(historical_root, historical)
            historical["source_root"] = str(historical_root)
        for name, witness in recipe[mode].items():
            source_root = historical_root if witness.get("revision") else ROOT
            env = (dict(os.environ, CARGO_TARGET_DIR=str(source_root / "target"))
                   if witness.get("revision") else None)
            legacy = f" from {witness['revision']}" if witness.get("revision") else ""
            print(f"Running {mode} witness {name}{legacy}", flush=True)
            process = subprocess.run(cargo_test(witness), cwd=source_root / witness.get("cwd", "."),
                                     env=env, stdout=subprocess.PIPE,
                                     stderr=subprocess.STDOUT, check=False)
            log = output / f"{name}.log"
            log.write_bytes(process.stdout)
            observations[name] = observation_for(
                witness, log, process.returncode, source_root, output, retain=True)
        if historical:
            require(all(digest(historical_root / path) == expected
                        for path, expected in historical["files"].items()),
                    "historical inputs changed during run")
    require(inputs == fingerprint(output, mode), f"inputs changed during {mode} run")
    record = {"inputs": inputs, mode: observations}
    if historical:
        record["historical"] = historical
    write_json(output / "observation.json", record)
    print(f"Recorded {len(observations)} {mode} verdicts in {output}")


def verify(output, recipe, mode="smoke"):
    record = read_json(output / "observation.json")
    require(record["inputs"] == fingerprint(output, mode), "observation inputs changed")
    require(record.get(mode, {}).keys() == recipe[mode].keys(), f"{mode} verdicts missing or extra")
    historical = historical_identity(recipe[mode].values())
    observed_history = record.get("historical")
    if historical:
        require(isinstance(observed_history, dict)
                and observed_history.keys() == historical.keys() | {"source_root"}
                and all(observed_history[key] == value for key, value in historical.items()),
                "historical source identity changed")
        historical_root = Path(observed_history["source_root"])
        require(historical_root.is_absolute() and not historical_root.is_relative_to(ROOT),
                "invalid historical source root")
    else:
        require(observed_history is None, "unexpected historical source identity")
    for name, observation in record[mode].items():
        witness = recipe[mode][name]
        source_root = historical_root if witness.get("revision") else ROOT
        log = output / f"{name}.log"
        require(observation["log_sha256"] == digest(log), f"{name}: log digest changed")
        replayed = observation_for(witness, log, observation["exit"], source_root, output)
        # JSON normalizes tuples in Cargo feature sets.
        require(observation == json.loads(json.dumps(replayed)), f"{name}: observation changed")
    print(f"Verified {len(record[mode])} {mode} verdicts")


def impact(query, inventory, recipe):
    owned = inventory["owned_paths"]
    review = inventory["review_paths"]
    requirements = recipe["requirements"]
    cited = {
        req for req, obligation in requirements.items()
        for mode in MODES for name in obligation.get(mode, [])
        if query in witness_paths(recipe[mode][name])
    }
    if query in requirements:
        direct = {query}
    elif query in owned or query in review or cited:
        mapping = owned.get(query, review.get(query, {}))
        direct = set(mapping.get("requirements", [])) | cited
    elif query in inventory["inherited_unmapped"]:
        raise GateError(f"inherited production path has no mapped witness: {query}")
    else:
        raise GateError(f"unknown requirement or mapped path: {query}")

    matching_cases = {
        plan: {
            case: entry for case, entry in data["cases"].items()
            if query in entry["requirements"] or query in entry["paths"] or query in data["paths"]
        }
        for plan, data in recipe["m5_plans"].items()
    }

    affected = set(direct)
    for req in sorted(direct):
        graph = json.loads(command([str(ENGINE / "spec/specgraph"), "impact", req, "--json"]))
        require(
            any(unit["id"] == requirements[req]["node"] and
                any(entry["id"] == req for entry in unit["requirements"])
                for unit in graph["units"]),
            f"pinned graph did not resolve recipe requirement: {req}",
        )
        dependent_nodes = {entry["id"] for entry in graph["dependents"]}
        affected.update(
            candidate for candidate, obligation in requirements.items()
            if obligation["node"] in dependent_nodes
        )

    return {
        "query": query,
        "direct": sorted(direct),
        "dependent": sorted(affected - direct),
        "planned_cases": {plan: pending for plan, cases in matching_cases.items()
                          if (pending := {key: entry for key, entry in cases.items()
                                         if "observation" not in entry})},
        "observed_cases": {plan: observed for plan, cases in matching_cases.items()
                           if (observed := {key: entry["observation"] for key, entry in cases.items()
                                            if "observation" in entry})},
        "requirements": {
            req: {
                "owned_paths": {
                    path: mapping["owner"] for path, mapping in owned.items()
                    if req in mapping["requirements"]
                },
                "inherited_smoke": {
                    name: cargo_test(recipe["smoke"][name])
                    for name in requirements[req].get("smoke", [])
                },
                "pilot_witness": {
                    name: {"cwd": recipe["pilot"][name].get("cwd", "."),
                           "command": cargo_test(recipe["pilot"][name])}
                    for name in requirements[req].get("pilot", [])
                },
                "delivery_witness": {
                    name: {"cwd": recipe["delivery"][name].get("cwd", "."),
                           "command": cargo_test(recipe["delivery"][name]),
                           "paths": sorted(witness_paths(recipe["delivery"][name]))}
                    for name in requirements[req].get("delivery", [])
                },
                "pending_witness": requirements[req]["pending"],
                **({"m5_plans": requirements[req]["m5_plans"]}
                   if "m5_plans" in requirements[req] else {}),
                **({
                    "review_paths": {
                        path: {"owner": mapping["owner"], "scope": mapping["scope"]}
                        for path, mapping in review.items() if req in mapping["requirements"]
                    },
                } if {"map_plan", "map_controls", "m5_plans"} & requirements[req].keys() else {}),
                **({"map_plan": requirements[req]["map_plan"]}
                   if "map_plan" in requirements[req] else {}),
                **({
                    "map_controls": {
                        name: {"cwd": recipe["map_controls"][name].get("cwd", "."),
                               "command": cargo_test(recipe["map_controls"][name]),
                               "paths": sorted(witness_paths(recipe["map_controls"][name])),
                               **({"revision": recipe["map_controls"][name]["revision"]}
                                  if "revision" in recipe["map_controls"][name] else {})}
                        for name in requirements[req].get("map_controls", [])
                    },
                } if {"map_plan", "map_controls"} & requirements[req].keys() else {}),
            }
            for req in sorted(affected)
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("audit")
    commands.add_parser("impact").add_argument("query")
    for action in ("run", "verify"):
        observation = commands.add_parser(action)
        observation.add_argument("output", type=Path)
        modes = observation.add_mutually_exclusive_group()
        modes.add_argument("--pilot", dest="mode", action="store_const", const="pilot")
        modes.add_argument("--m3", dest="mode", action="store_const", const="delivery")
        modes.add_argument("--m4", dest="mode", action="store_const", const="map_controls")
        observation.set_defaults(mode="smoke")
    args = parser.parse_args()
    try:
        witness_modes = MODES if args.action == "audit" else ()
        if args.action in ("run", "verify"):
            witness_modes = (args.mode,)
        inventory, recipe = load(witness_modes)
        if args.action == "audit":
            print(f"Audited {len(inventory['owned_paths'])} owned and "
                  f"{len(inventory['inherited_unmapped'])} inherited production paths")
        elif args.action == "impact":
            print(json.dumps(impact(args.query, inventory, recipe), indent=2, sort_keys=True))
        elif args.action == "run":
            run(args.output.resolve(), recipe, args.mode)
        elif args.action == "verify":
            verify(args.output.resolve(), recipe, args.mode)
    except (GateError, OSError, KeyError, ValueError, subprocess.CalledProcessError) as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
