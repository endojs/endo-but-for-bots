#![forbid(unsafe_code)]

use pigiron::{
    program_wire::{
        compile_artifact_for_profile, install_for_profile, load_artifact, resolve_for_profile,
        ScriptProfile,
    },
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{
        create_base_classes_compartment, create_generators_compartment,
        create_promise_combinators_compartment, create_template_literals_compartment,
        create_uint8array_iteration_compartment,
    },
};

#[test]
fn same_generator_source_requires_its_exact_tuple_and_compartment_grant() {
    check_profile_pair(
        "function* f() { yield 42; } f().next().value;",
        (ScriptProfile::Generators, 28, 15),
        (ScriptProfile::PromiseCombinators, 29, 31),
    );
}

#[test]
fn typed_iteration_requires_its_exact_tuple_and_compartment_grant() {
    check_profile_pair(
        "new Uint8Array([4, 2]).values().next().value;",
        (ScriptProfile::TemplateLiterals, 30, 63),
        (ScriptProfile::Uint8ArrayIteration, 31, 127),
    );
}

#[test]
fn a_shared_manifest_does_not_confer_another_profiles_source_grants() {
    check_profile_pair(
        "function make() { return new Uint8Array([42]); } make()[0];",
        (ScriptProfile::Uint8ArrayIteration, 31, 127),
        (ScriptProfile::BaseClasses, 32, 255),
    );
}

fn check_profile_pair(
    source: &str,
    (old, old_id, old_mask): (ScriptProfile, u8, u8),
    (new, new_id, new_mask): (ScriptProfile, u8, u8),
) {
    let older = compile_artifact_for_profile(source, old).unwrap();
    let newer = compile_artifact_for_profile(source, new).unwrap();
    assert_ne!(older.identity(), newer.identity());
    assert_eq!(
        &older.bytes()[8..20],
        &[1, 0, old_id, 0, 1, 0, 0, 0, 255, 255, 255, old_mask]
    );
    assert_eq!(
        &newer.bytes()[8..20],
        &[1, 0, new_id, 0, 1, 0, 0, 0, 255, 255, 255, new_mask]
    );
    for (artifact, profile_byte) in [(&older, new_id), (&newer, old_id)] {
        let mut mixed = artifact.bytes().to_vec();
        mixed[10] = profile_byte;
        assert!(load_artifact(&mixed).is_err());
    }

    for (profile, admitted, incompatible, format) in [
        (old, &older, &newer, old_id.to_string()),
        (new, &newer, &older, new_id.to_string()),
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        for compartment in [1, 2] {
            match profile {
                ScriptProfile::Generators => {
                    create_generators_compartment(&mut group, compartment, &[])
                }
                ScriptProfile::PromiseCombinators => {
                    create_promise_combinators_compartment(&mut group, compartment, &[])
                }
                ScriptProfile::TemplateLiterals => {
                    create_template_literals_compartment(&mut group, compartment, &[])
                }
                ScriptProfile::Uint8ArrayIteration => {
                    create_uint8array_iteration_compartment(&mut group, compartment, &[])
                }
                ScriptProfile::BaseClasses => {
                    create_base_classes_compartment(&mut group, compartment, &[])
                }
                other => panic!("no fixture for {other:?}"),
            }
            .unwrap();
        }
        assert_eq!(group.checkpoint_format(), format);
        assert!(install_for_profile(&mut group, 1, incompatible, profile).is_err());
        install_for_profile(&mut group, 1, admitted, profile).unwrap();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "ready".into(),
                    format_version: format,
                    consumer: vec![],
                },
                &[]
            ),
            Publication::Committed(_)
        ));

        let mut reopened = store.begin(Some("ready")).unwrap();
        assert!(resolve_for_profile(&mut reopened, 1, source, profile).is_ok());
        assert!(resolve_for_profile(&mut reopened, 2, source, profile).is_err());
    }
}
