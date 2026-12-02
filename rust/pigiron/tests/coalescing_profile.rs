//! Admission and checkpoint format are part of the compiled Script identity.
#![forbid(unsafe_code)]

use pigiron::{
    program_wire::{
        compile_artifact_for_profile, install_for_profile, resolve_for_profile, ProgramError,
        ScriptProfile, WireError,
    },
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{create_coalescing_compartment, create_guest_symbols_compartment},
};

#[test]
fn predecessor_and_successor_keep_distinct_grants_for_identical_source() {
    let source = "40 + 2;";
    for (profile, other) in [
        (ScriptProfile::Coalescing, ScriptProfile::GuestSymbols),
        (ScriptProfile::GuestSymbols, ScriptProfile::Coalescing),
    ] {
        let accepted = compile_artifact_for_profile(source, profile).unwrap();
        let alien = compile_artifact_for_profile(source, other).unwrap();
        // The admitted source digest includes the profile. The instruction and
        // constant sections are identical for this inherited Script.
        assert_ne!(accepted.bytes()[24..56], alien.bytes()[24..56]);
        assert_eq!(accepted.bytes()[56..], alien.bytes()[56..]);
        assert_ne!(accepted.identity(), alien.identity());
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        match profile {
            ScriptProfile::Coalescing => create_coalescing_compartment(&mut group, 1, &[]),
            _ => create_guest_symbols_compartment(&mut group, 1, &[]),
        }
        .unwrap();
        for (artifact, requested) in [(&alien, profile), (&alien, other)] {
            assert!(matches!(
                install_for_profile(&mut group, 1, artifact, requested),
                Err(ProgramError::Wire(WireError::Incompatible))
            ));
        }
        assert!(matches!(
            resolve_for_profile(&mut group, 1, source, profile),
            Err(ProgramError::Ungranted)
        ));
        install_for_profile(&mut group, 1, &accepted, profile).unwrap();
        let format_version = group.checkpoint_format().to_owned();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "saved".into(),
                    format_version,
                    consumer: vec![]
                },
                &[]
            ),
            Publication::Committed(_)
        ));
        let mut reopened = store.begin(Some("saved")).unwrap();
        assert_eq!(
            resolve_for_profile(&mut reopened, 1, source, profile)
                .unwrap()
                .identity(),
            Some(accepted.identity())
        );
        assert!(matches!(
            resolve_for_profile(&mut reopened, 1, source, other),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));
        reopened.discard().unwrap();

        #[cfg(feature = "browser-cli")]
        {
            use pigiron::store::transfer::LogicalCheckpoint;
            let mut image = store.export_checkpoint("profile").unwrap().to_json();
            LogicalCheckpoint::from_json(&image, "profile").unwrap();
            let foreign = if profile == ScriptProfile::Coalescing {
                "19"
            } else {
                "20"
            };
            image["head"]["formatVersion"] = foreign.into();
            image["history"][0]["head"]["formatVersion"] = foreign.into();
            assert!(LogicalCheckpoint::from_json(&image, "profile").is_err());
        }
    }
}
