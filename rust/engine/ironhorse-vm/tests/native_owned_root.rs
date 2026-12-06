//! Owned root entries keep the authorization and linkage of a borrowed entry.
#![cfg(feature = "deterministic-math")]

use ironhorse_compile::{aot_producer::envelope, compile_atoms_goal, Goal};
use ironhorse_vm::{
    aot::{
        combined_source_digest, compiled_combined_metadata, ChildCatalogArtifact, ChildGrant,
        ColdVerificationBudget, NativeChildCatalog, Refusal, SourceBinding, COMBINED_PROFILE,
        MAPPED_SCRIPT_CONTEXT, TRUSTED_SCRIPT_CONTEXT,
    },
    DeliveryControl, DeliveryError, DeliveryLimits, Interp,
};
use std::rc::Rc;

fn machine(catalog: &NativeChildCatalog) -> Interp {
    let mut vm = Interp::new_native_child_delivery();
    vm.install_native_child_delivery_emit(7).unwrap();
    vm.initialize_native_child_history(catalog).unwrap();
    vm
}

#[test]
fn owned_root_matches_borrowed_relink_output_and_fuel_boundaries() {
    let text = "globalThis.ownedRootMarker = 41; emit(new Uint8Array([ownedRootMarker + 1]));";
    let source: Vec<_> = text.encode_utf16().collect();
    let (code, symbols) = compile_atoms_goal(text, Goal::Script, true).unwrap();
    let metadata = compiled_combined_metadata(&code, &symbols).unwrap();
    let wire = envelope(
        COMBINED_PROFILE,
        combined_source_digest(TRUSTED_SCRIPT_CONTEXT, &source).unwrap(),
        &code,
        &symbols,
        &metadata,
    );
    let mut budget = ColdVerificationBudget::default();
    let catalog =
        Rc::new(NativeChildCatalog::new_combined_with_budget(&[], &[], &mut budget).unwrap());
    assert!(catalog.has_combined_profile());
    assert_eq!(catalog.max_linkage_bytes_per_lookup_raw(), 0);
    let verified = budget.verify_combined_script(&wire).unwrap();
    let binding = SourceBinding {
        artifact_id: *verified.artifact_id(),
        context: TRUSTED_SCRIPT_CONTEXT,
        entry: 0,
        source: &source,
    };
    let substituted: Vec<_> = text.replace("41", "42").encode_utf16().collect();
    let wrong_source = SourceBinding {
        source: &substituted,
        ..binding
    };
    assert!(matches!(
        verified.authorize_root(&wrong_source, &substituted),
        Err(Refusal::Authority)
    ));
    let borrowed = verified.authorize_root(&binding, &source).unwrap();
    let owned = borrowed.to_owned_entry();
    assert_eq!(owned.artifact_id(), verified.artifact_id());
    assert_eq!(owned.linkage_bytes(), code.len() + symbols.len());

    let limits = |fuel| DeliveryLimits {
        fuel,
        max_output_records: 1,
        max_output_bytes: 1,
    };
    let compare = |fuel| {
        let mut left = machine(&catalog);
        let mut right = machine(&catalog);
        let expected = borrowed.run_child_delivery_controlled(
            &mut left,
            limits(fuel),
            DeliveryControl::default(),
            catalog.clone(),
        );
        let actual = owned.run_child_delivery_controlled(
            &mut right,
            limits(fuel),
            DeliveryControl::default(),
            catalog.clone(),
        );
        assert_eq!(actual, expected);
        assert_eq!(right.program_symbol_names(), left.program_symbol_names());
        actual
    };
    let funded = compare(1_000_000).unwrap();
    assert_eq!(funded.outputs.len(), 1);
    assert_eq!(funded.outputs[0].tag, 7);
    assert_eq!(funded.outputs[0].bytes, [42]);
    let exact = compare(funded.receipt.whole).unwrap();
    assert_eq!(exact.receipt.raw, funded.receipt.raw);
    assert_eq!(exact.receipt.remaining, 0);
    assert!(matches!(
        compare(funded.receipt.whole - 1),
        Err(DeliveryError::Fuel { .. })
    ));

    drop(wire);
    drop(source);
    let mut reopened = machine(&catalog);
    assert_eq!(
        owned
            .run_child_delivery_controlled(
                &mut reopened,
                limits(funded.receipt.whole),
                DeliveryControl::default(),
                catalog,
            )
            .unwrap(),
        exact
    );
}

#[test]
fn mapped_grants_and_mismatched_sources_cannot_confer_root_authority() {
    let text = "globalThis.mappedMarker;";
    let source: Vec<_> = text.encode_utf16().collect();
    let (code, symbols) = compile_atoms_goal(text, Goal::Script, true).unwrap();
    let metadata = compiled_combined_metadata(&code, &symbols).unwrap();
    let wire = envelope(
        COMBINED_PROFILE,
        combined_source_digest(MAPPED_SCRIPT_CONTEXT, &source).unwrap(),
        &code,
        &symbols,
        &metadata,
    );
    let verified = ColdVerificationBudget::default()
        .verify_combined_script(&wire)
        .unwrap();
    let artifact_id = *verified.artifact_id();
    let binding = |context| SourceBinding {
        artifact_id,
        context,
        entry: 0,
        source: &source,
    };
    let input = || ChildCatalogArtifact {
        wire: &wire,
        binding: binding(MAPPED_SCRIPT_CONTEXT),
    };
    let catalog = NativeChildCatalog::new_combined_with_budget(
        &[input()],
        &[ChildGrant {
            artifact_id,
            child: 1,
        }],
        &mut ColdVerificationBudget::default(),
    )
    .unwrap();
    assert!(catalog.lookup(1, &source).is_some());
    assert!(catalog.lookup(2, &source).is_none());
    assert_eq!(
        catalog.max_linkage_bytes_per_lookup_raw(),
        (code.len() + symbols.len()).div_ceil(16 + 16 * source.len())
    );
    let profile = catalog.digest();
    let spoofed_grant = ChildGrant {
        artifact_id: [0xff; 32],
        child: 1,
    };
    assert_eq!(
        NativeChildCatalog::new_combined_with_budget(
            &[input()],
            &[spoofed_grant],
            &mut ColdVerificationBudget::default(),
        )
        .unwrap_err(),
        Refusal::Authority
    );
    assert!(matches!(
        verified.authorize_root(&binding(TRUSTED_SCRIPT_CONTEXT), &source),
        Err(Refusal::Authority)
    ));
    assert!(matches!(
        verified.authorize_root(&binding(TRUSTED_SCRIPT_CONTEXT), &[]),
        Err(Refusal::Authority)
    ));
    assert_eq!(catalog.digest(), profile);

    let root_wire = envelope(
        COMBINED_PROFILE,
        combined_source_digest(TRUSTED_SCRIPT_CONTEXT, &source).unwrap(),
        &code,
        &symbols,
        &metadata,
    );
    let root = ColdVerificationBudget::default()
        .verify_combined_script(&root_wire)
        .unwrap();
    let owned = root
        .authorize_root(
            &SourceBinding {
                artifact_id: *root.artifact_id(),
                ..binding(TRUSTED_SCRIPT_CONTEXT)
            },
            &source,
        )
        .unwrap()
        .to_owned_entry();
    let prior = NativeChildCatalog::new_combined_with_budget(
        &[],
        &[],
        &mut ColdVerificationBudget::default(),
    )
    .unwrap();
    let mut vm = machine(&prior);
    let dispatches = vm.dispatch_count();
    let names = vm.program_symbol_names().to_vec();
    assert!(matches!(
        owned.run_child_delivery_controlled(
            &mut vm,
            DeliveryLimits {
                fuel: 1_000_000,
                max_output_records: 0,
                max_output_bytes: 0,
            },
            DeliveryControl::default(),
            Rc::new(catalog),
        ),
        Err(DeliveryError::UnchangedAdmission(_))
    ));
    assert_eq!(vm.dispatch_count(), dispatches);
    assert_eq!(vm.program_symbol_names(), names);
    vm.validate_native_child_history(&prior).unwrap();
}
