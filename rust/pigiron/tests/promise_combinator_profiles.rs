#![forbid(unsafe_code)]

use pigiron::{
    program_wire::{
        compile_artifact_for_profile, install_for_profile, load_artifact, resolve_for_profile,
        ScriptProfile,
    },
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{create_generators_compartment, create_promise_combinators_compartment},
};

#[test]
fn same_generator_source_requires_its_exact_tuple_and_compartment_grant() {
    let source = "function* f() { yield 42; } f().next().value;";
    let old = ScriptProfile::Generators;
    let new = ScriptProfile::PromiseCombinators;
    let older = compile_artifact_for_profile(source, old).unwrap();
    let newer = compile_artifact_for_profile(source, new).unwrap();
    assert_ne!(older.identity(), newer.identity());
    assert_eq!(
        &older.bytes()[8..20],
        &[1, 0, 28, 0, 1, 0, 0, 0, 255, 255, 255, 15]
    );
    assert_eq!(
        &newer.bytes()[8..20],
        &[1, 0, 29, 0, 1, 0, 0, 0, 255, 255, 255, 31]
    );
    for (artifact, profile_byte) in [(&older, 29), (&newer, 28)] {
        let mut mixed = artifact.bytes().to_vec();
        mixed[10] = profile_byte;
        assert!(load_artifact(&mixed).is_err());
    }

    for (profile, admitted, incompatible, format) in
        [(old, &older, &newer, "28"), (new, &newer, &older, "29")]
    {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        for compartment in [1, 2] {
            if profile == new {
                create_promise_combinators_compartment(&mut group, compartment, &[]).unwrap();
            } else {
                create_generators_compartment(&mut group, compartment, &[]).unwrap();
            }
        }
        assert_eq!(group.checkpoint_format(), format);
        assert!(install_for_profile(&mut group, 1, incompatible, profile).is_err());
        install_for_profile(&mut group, 1, admitted, profile).unwrap();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "ready".into(),
                    format_version: format.into(),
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
