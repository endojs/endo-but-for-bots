use super::*;
use crate::store::{MemoryStore, Store, BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT};
use crate::vm::{create_boxed_scalars_compartment, initialize_consumer_for_profile, Lineage};

const PROFILE: ScriptProfile = ScriptProfile::BoxedScalars;
const SOURCE: &str = "const n = new Number(-0);";

#[test]
fn boxed_scalar_artifact_header_and_grant_require_exact_profile() {
    let artifact = compile_artifact_for_profile(SOURCE, PROFILE).unwrap();
    let predecessor = compile_artifact_for_profile(SOURCE, ScriptProfile::Bitwise).unwrap();
    assert_eq!(
        &artifact.bytes()[8..20],
        &[1, 0, 23, 0, 1, 0, 0, 0, 255, 255, 127, 0]
    );
    assert_eq!(load_artifact(artifact.bytes()).unwrap().profile(), PROFILE);
    assert_eq!(
        load_for_profile(artifact.bytes(), ScriptProfile::Bitwise),
        Err(WireError::Incompatible)
    );

    let mut bytes = artifact.bytes().to_vec();
    bytes[18] = 63;
    assert_eq!(load_artifact(&bytes), Err(WireError::Incompatible));
    bytes[18] = 127;
    bytes[10] = 22;
    assert_eq!(load_artifact(&bytes), Err(WireError::Incompatible));

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_boxed_scalars_compartment(&mut group, 1, &[]).unwrap();
    assert_eq!(group.checkpoint_format(), BOXED_SCALARS_FORMAT);
    assert!(install_for_profile(&mut group, 1, &predecessor, PROFILE).is_err());
    assert!(install_for_profile(&mut group, 1, &artifact, ScriptProfile::Bitwise).is_err());
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    assert!(initialize_profile(&mut group, ScriptProfile::Bitwise).is_err());
}

#[test]
fn boxed_scalar_consumer_tuple_preserves_script_profile_and_uses_distinct_schedule() {
    for invalid in ["023", "23+consumer-invoke-2", "23+consumer-invoke-1 "] {
        assert!(profile_for_format(invalid).is_none());
    }

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, Lineage::new([57; 32]), PROFILE).unwrap();
    assert_eq!(
        group.checkpoint_format(),
        BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT
    );
    assert_eq!(execution_profile(&mut group).unwrap(), PROFILE);
    assert_eq!(
        crate::store::consumer_format(group.checkpoint_format())
            .unwrap()
            .schedule,
        "pigiron-script-work-23+consumer-invoke-1"
    );
    create_boxed_scalars_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(SOURCE, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
}
