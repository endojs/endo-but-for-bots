//! Native child catalog checks driven by independent offline compiler output.

use ironhorse_compile::{aot_producer::envelope, compile_atoms_goal, Goal};
use ironhorse_vm::aot::{
    compiled_rooted_metadata, mapped_script_lookup_raw, mapped_script_source_digest,
    rooted_source_digest, ChildCatalogArtifact, ChildGrant, NativeChildCatalog, Refusal,
    SourceBinding, VerifiedRootedScript, MAPPED_SCRIPT_CONTEXT, MAX_ARTIFACT_BYTES, MAX_GRANTS,
    MAX_SOURCE_UNITS, MAX_VERIFIER_SCRATCH, MAX_VERIFIER_WORK, ROOTED_PROFILE,
    TRUSTED_SCRIPT_CONTEXT,
};

struct Artifact {
    wire: Vec<u8>,
    source: Vec<u16>,
    id: [u8; 32],
    context: u16,
    work: usize,
}

impl Artifact {
    fn compile(text: &str, context: u16) -> Self {
        let (code, symbols) = compile_atoms_goal(text, Goal::Script, true).unwrap();
        let source: Vec<_> = text.encode_utf16().collect();
        let digest = match context {
            MAPPED_SCRIPT_CONTEXT => mapped_script_source_digest(&source).unwrap(),
            TRUSTED_SCRIPT_CONTEXT => rooted_source_digest(&source).unwrap(),
            _ => panic!("invalid fixture context"),
        };
        let metadata = compiled_rooted_metadata(&code, &symbols)
            .unwrap_or_else(|error| panic!("{text}: {error:?}"));
        let wire = envelope(ROOTED_PROFILE, digest, &code, &symbols, &metadata);
        let (verified, usage) = VerifiedRootedScript::verify_with_limits(
            &wire,
            MAX_VERIFIER_WORK,
            MAX_VERIFIER_SCRATCH,
        )
        .unwrap();
        Self {
            id: *verified.artifact_id(),
            wire,
            source,
            context,
            work: usage.work,
        }
    }

    fn input(&self) -> ChildCatalogArtifact<'_> {
        ChildCatalogArtifact {
            wire: &self.wire,
            binding: SourceBinding {
                artifact_id: self.id,
                context: self.context,
                entry: 0,
                source: &self.source,
            },
        }
    }

    fn grant(&self, child: u32) -> ChildGrant {
        ChildGrant {
            child,
            artifact_id: self.id,
        }
    }
}

#[test]
fn mapped_context_is_bound_to_the_verified_artifact() {
    let root = Artifact::compile("globalThis.home;", TRUSTED_SCRIPT_CONTEXT);
    let mapped = Artifact::compile("globalThis.home;", MAPPED_SCRIPT_CONTEXT);

    let mut mislabelled_root = root.input();
    mislabelled_root.binding.context = MAPPED_SCRIPT_CONTEXT;
    assert_eq!(
        NativeChildCatalog::new(&[mislabelled_root], &[root.grant(1)]).unwrap_err(),
        Refusal::Authority,
    );

    let mut mislabelled_mapped = mapped.input();
    mislabelled_mapped.binding.context = TRUSTED_SCRIPT_CONTEXT;
    assert_eq!(
        NativeChildCatalog::new(&[mislabelled_mapped], &[mapped.grant(1)]).unwrap_err(),
        Refusal::Authority,
    );

    let mut wrong_entry = mapped.input();
    wrong_entry.binding.entry = 1;
    assert_eq!(
        NativeChildCatalog::new(&[wrong_entry], &[mapped.grant(1)]).unwrap_err(),
        Refusal::Authority,
    );

    let changed_source: Vec<_> = "globalThis.homE;".encode_utf16().collect();
    let mut mismatched_source = mapped.input();
    mismatched_source.binding.source = &changed_source;
    assert_eq!(
        NativeChildCatalog::new(&[mismatched_source], &[mapped.grant(1)]).unwrap_err(),
        Refusal::Authority,
    );
}

#[test]
fn canonical_order_preserves_exact_source_and_child_grants() {
    let home = Artifact::compile("globalThis.home;", MAPPED_SCRIPT_CONTEXT);
    let other = Artifact::compile("globalThis.homE;", MAPPED_SCRIPT_CONTEXT);
    let first = NativeChildCatalog::new(
        &[home.input(), other.input()],
        &[home.grant(1), other.grant(2), other.grant(1)],
    )
    .unwrap();
    let second = NativeChildCatalog::new(
        &[other.input(), home.input()],
        &[other.grant(1), other.grant(2), home.grant(1)],
    )
    .unwrap();
    assert_eq!(first.digest(), second.digest());
    for catalog in [&first, &second] {
        assert_eq!(
            catalog.lookup(1, &home.source).unwrap().artifact_id,
            home.id,
        );
        assert_eq!(
            catalog.lookup(2, &other.source).unwrap().artifact_id,
            other.id,
        );
        assert!(catalog.lookup(2, &home.source).is_none());
        assert!(catalog.lookup(0, &home.source).is_none());
        assert_eq!(mapped_script_lookup_raw(home.source.len()), Ok(272));
    }

    let extra_grant = NativeChildCatalog::new(
        &[home.input(), other.input()],
        &[home.grant(1), other.grant(2), other.grant(1), home.grant(2)],
    )
    .unwrap();
    assert_ne!(first.digest(), extra_grant.digest());
    assert_eq!(
        extra_grant.lookup(2, &home.source).unwrap().artifact_id,
        home.id,
    );
    assert_eq!(
        NativeChildCatalog::new(&[home.input()], &[home.grant(1), home.grant(1)]).unwrap_err(),
        Refusal::Authority,
    );
    assert_eq!(
        NativeChildCatalog::new(&[home.input()], &[other.grant(1)]).unwrap_err(),
        Refusal::Authority,
    );
    assert_eq!(mapped_script_lookup_raw(MAX_SOURCE_UNITS), Ok(65_552));
    assert_eq!(
        mapped_script_lookup_raw(MAX_SOURCE_UNITS + 1),
        Err(Refusal::Limit),
    );
}

#[test]
fn cold_catalog_preflights_aggregate_envelope_bytes_and_counts() {
    let home = Artifact::compile("globalThis.home;", MAPPED_SCRIPT_CONTEXT);
    let too_many: Vec<_> = (0..=MAX_GRANTS).map(|_| home.input()).collect();
    assert_eq!(
        NativeChildCatalog::new(&too_many, &[]).unwrap_err(),
        Refusal::Limit,
    );
    assert_eq!(
        NativeChildCatalog::new(&[home.input()], &vec![home.grant(1); MAX_GRANTS + 1]).unwrap_err(),
        Refusal::Limit,
    );
    let bytes = vec![0; MAX_ARTIFACT_BYTES / 2];
    let oversized = || ChildCatalogArtifact {
        wire: &bytes,
        ..home.input()
    };
    // Byte preflight runs before parsing either non-envelope buffer.
    assert_eq!(
        NativeChildCatalog::new(&[oversized(), oversized(), home.input()], &[]).unwrap_err(),
        Refusal::Limit,
    );
}

#[test]
fn cold_catalog_uses_one_verifier_work_budget() {
    let declarations = (0..185)
        .map(|i| format!("abcdefghijklmnop{i:03};"))
        .collect::<String>();
    let first = Artifact::compile(&format!("{declarations}1;"), MAPPED_SCRIPT_CONTEXT);
    let second = Artifact::compile(&format!("{declarations}2;"), MAPPED_SCRIPT_CONTEXT);
    assert!(first.wire.len() + second.wire.len() < MAX_ARTIFACT_BYTES);
    assert!(first.work + second.work > MAX_VERIFIER_WORK);
    for artifact in [&first, &second] {
        assert!(NativeChildCatalog::new(&[artifact.input()], &[artifact.grant(1)]).is_ok());
    }
    assert_eq!(
        NativeChildCatalog::new(
            &[first.input(), second.input()],
            &[first.grant(1), second.grant(1)],
        )
        .unwrap_err(),
        Refusal::Limit,
    );
}

#[test]
fn cold_open_charges_root_and_mapped_verification_to_the_same_limit() {
    use ironhorse_vm::aot::{
        compiled_root_driver_metadata, root_driver_source_digest, ColdVerificationBudget,
        VerifiedRootDriver, ROOT_DRIVER_PROFILE,
    };
    let catalog_artifact = Artifact::compile("globalThis.home;", MAPPED_SCRIPT_CONTEXT);
    let source = "1;";
    let (code, symbols) = compile_atoms_goal(source, Goal::Script, true).unwrap();
    let units: Vec<_> = source.encode_utf16().collect();
    let root = envelope(
        ROOT_DRIVER_PROFILE,
        root_driver_source_digest(&units).unwrap(),
        &code,
        &symbols,
        &compiled_root_driver_metadata(&code, &symbols).unwrap(),
    );
    let (_, usage) =
        VerifiedRootDriver::verify_with_limits(&root, MAX_VERIFIER_WORK, MAX_VERIFIER_SCRATCH)
            .unwrap();
    let mut budget = ColdVerificationBudget::default();
    let catalog = NativeChildCatalog::new_with_budget(
        &[catalog_artifact.input()],
        &[catalog_artifact.grant(1)],
        &mut budget,
    )
    .unwrap();
    budget.verify_rooted_script(&catalog_artifact.wire).unwrap();
    let count = ((MAX_ARTIFACT_BYTES - 2 * catalog_artifact.wire.len()) / root.len())
        .min((MAX_VERIFIER_WORK - 2 * catalog_artifact.work) / usage.work);
    let fresh_count = (MAX_ARTIFACT_BYTES / root.len()).min(MAX_VERIFIER_WORK / usage.work);
    assert!(count < fresh_count);
    for _ in 0..count {
        budget.verify_root_driver(&root).unwrap();
    }
    assert!(matches!(
        budget.verify_root_driver(&root),
        Err(Refusal::Limit)
    ));
    assert!(catalog.lookup(1, &catalog_artifact.source).is_some());
}

#[cfg(feature = "deterministic-math")]
mod registered_weak_constructors {
    use super::*;
    use ironhorse_vm::{
        parse_symbols, DeliveryControl, DeliveryError, DeliveryLimits, Halt, Interp,
    };
    use std::rc::Rc;

    const MAP: &str = "new WeakMap(globalThis.mapEntries);";
    const SET: &str = "new WeakSet(globalThis.setEntries);";
    const LIMITS: DeliveryLimits = DeliveryLimits {
        fuel: 1_000_000,
        max_output_records: 10,
        max_output_bytes: 1024,
    };

    fn catalog() -> Rc<NativeChildCatalog> {
        let artifacts = [MAP, SET].map(|source| Artifact::compile(source, MAPPED_SCRIPT_CONTEXT));
        let inputs = artifacts.each_ref().map(Artifact::input);
        let grants = artifacts.each_ref().map(|artifact| artifact.grant(1));
        Rc::new(NativeChildCatalog::new(&inputs, &grants).unwrap())
    }

    fn run(
        vm: &mut Interp,
        catalog: &Rc<NativeChildCatalog>,
        source: &str,
    ) -> Result<ironhorse_vm::DeliveryOutcome, DeliveryError> {
        let (code, symbols) = compile_atoms_goal(source, Goal::Script, true).unwrap();
        let code = vm
            .relink_native_delivery(&code, &parse_symbols(&symbols))
            .unwrap()
            .into();
        vm.run_native_child_delivery_controlled(
            code,
            LIMITS,
            DeliveryControl::default(),
            catalog.clone(),
        )
    }

    fn boot(catalog: &Rc<NativeChildCatalog>) -> Interp {
        let mut vm = Interp::new_native_child_delivery();
        vm.install_native_child_delivery_emit(7).unwrap();
        vm.initialize_native_child_history(catalog).unwrap();
        let source = r#"
            void [].values().next;
            const key = Symbol.for('mapped-weak-key');
            globalThis.child = new Compartment({ __options__: true, globals: {
                mapEntries: [[{}, 0], [key, 1]],
                setEntries: [{}, key],
            } });
        "#;
        run(&mut vm, catalog, source).unwrap();
        vm
    }

    fn catch(source: &str) -> String {
        format!(
            r#"
            const trace = [0];
            try {{
                child.evaluate({source:?});
                trace.push(9);
            }} catch (error) {{
                trace.push(error instanceof TypeError ? 1 : 8);
            }} finally {{
                trace.push(2);
            }}
            trace.push(3);
            emit(new Uint8Array(trace));
        "#
        )
    }

    #[test]
    fn rooted_v1_refuses_dense_weak_constructors_in_mapped_child() {
        let catalog = catalog();
        assert_eq!(
            ironhorse_vm::sha256::hex(&catalog.digest()),
            "1cd23a35cb0785185a37a22bd3bbd41f2c7bc2db301f589dc9b55baf7ae3a9a7",
        );
        for source in [MAP, SET] {
            let result = run(&mut boot(&catalog), &catalog, &catch(source));
            assert!(
                matches!(
                    result,
                    Err(DeliveryError::Operational(Halt::Refused(
                        "collection-constructor:weak-symbol-oracle-version"
                    )))
                ),
                "{source}: {result:?}"
            );
        }
    }
}
