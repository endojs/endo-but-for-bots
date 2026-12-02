use super::*;
use crate::store::{MemoryStore, Store, DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT};
use crate::vm::{create_durable_set_compartment, initialize_consumer_for_profile, Lineage};

#[test]
fn durable_set_uses_exact_header_grant_and_consumer_tuple() {
    let profile = ScriptProfile::DurableSet;
    let predecessor = ScriptProfile::BoxedScalars;
    let source = "new Set([42]).has(42);";
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    let old = compile_artifact_for_profile(source, predecessor).unwrap();
    assert_eq!(
        &artifact.bytes()[8..20],
        &[1, 0, 24, 0, 1, 0, 0, 0, 255, 255, 255, 0]
    );
    assert_eq!(load_artifact(artifact.bytes()).unwrap().profile(), profile);
    assert_eq!(
        load_for_profile(artifact.bytes(), predecessor),
        Err(WireError::Incompatible)
    );
    let mut changed = artifact.bytes().to_vec();
    for (offset, value) in [(10, 23), (12, 2), (18, 127), (19, 1)] {
        changed[offset] = value;
        assert_eq!(load_artifact(&changed), Err(WireError::Incompatible));
        changed[offset] = artifact.bytes()[offset];
    }
    for spelling in [
        "024",
        "24 ",
        "24+consumer-invoke-2",
        "24+consumer-invoke-1 ",
    ] {
        assert!(profile_for_format(spelling).is_none());
    }
    for format in [
        DURABLE_SET_FORMAT,
        DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        if format == DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT {
            initialize_consumer_for_profile(&mut group, Lineage::new([24; 32]), profile).unwrap();
            assert_eq!(
                crate::store::consumer_format(format).unwrap().schedule,
                "pigiron-script-work-24+consumer-invoke-1"
            );
        }
        create_durable_set_compartment(&mut group, 1, &[]).unwrap();
        assert_eq!(group.checkpoint_format(), format);
        assert_eq!(execution_profile(&mut group).unwrap(), profile);
        assert!(install_for_profile(&mut group, 1, &old, profile).is_err());
        assert!(install_for_profile(&mut group, 1, &artifact, predecessor).is_err());
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        assert!(initialize_profile(&mut group, predecessor).is_err());
    }
}
