//! The native profile 43 tuple and its isolation from profile 42.

use pigiron::{
    program_wire::{
        compile_artifact, compile_artifact_for_profile, install_for_profile, load_artifact,
        ProgramError, ScriptProfile, WireError,
    },
    store::{MemoryStore, NextHead, Publication, Store, StoreErrorKind, StoreGroup},
    vm::{
        create_assignment_patterns_compartment, create_regexp_compartment,
        initialize_consumer_for_profile, open_consumer, run_delivery, DeliveryProgress, Endowment,
        Lineage, REGEXP_CONSUMER_INVOKE_SCHEDULE,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::RegExp43;
const PREDECESSOR: ScriptProfile = ScriptProfile::AssignmentPatterns;
const HEADER: [u8; 12] = [2, 0, 43, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const SOURCE: &str = "let x; ([x] = [43]);";
const REALM_SOURCE: &str = "out(new Uint8Array([typeof RegExp === 'function' ? 43 : 42]));";
fn out() -> [Endowment; 1] {
    [Endowment {
        name: "out".into(),
        tag: 43,
    }]
}

#[test]
fn profile_header_is_explicit_and_cumulative() {
    assert_eq!(ScriptProfile::from_id(43), Some(PROFILE));
    assert_eq!(ScriptProfile::from_id(u16::MAX), None);
    assert!(PROFILE.has_regexp());
    assert!(PROFILE.supports_assignment_patterns());
    assert!(!PREDECESSOR.has_regexp());
    assert_eq!(PROFILE.schedule(), "pigiron-script-work-43");
    assert_eq!(
        REGEXP_CONSUMER_INVOKE_SCHEDULE,
        "pigiron-script-work-43+consumer-invoke-1"
    );

    let artifact = compile_artifact_for_profile(SOURCE, PROFILE).unwrap();
    assert_eq!(artifact.bytes()[8..20], HEADER);
    assert_eq!(load_artifact(artifact.bytes()).unwrap().profile(), PROFILE);
    let mut wrong_version = artifact.bytes().to_vec();
    wrong_version[8] = 1;
    assert!(matches!(
        load_artifact(&wrong_version),
        Err(WireError::Incompatible)
    ));

    let default = compile_artifact("1;").unwrap();
    assert_eq!(
        load_artifact(default.bytes()).unwrap().profile(),
        ScriptProfile::Core
    );
}

fn check_base(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    assert_eq!(group.checkpoint_format(), "1");
    create_regexp_compartment(&mut group, 1, &out()).unwrap();
    assert_eq!(group.checkpoint_format(), "43");
    let artifact = compile_artifact_for_profile(SOURCE, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    let realm = compile_artifact_for_profile(REALM_SOURCE, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &realm, PROFILE).unwrap();
    let prior_artifact = compile_artifact_for_profile(SOURCE, PREDECESSOR).unwrap();
    assert!(matches!(
        install_for_profile(&mut group, 1, &prior_artifact, PREDECESSOR),
        Err(ProgramError::Wire(WireError::Incompatible))
    ));
    assert_eq!(
        group.enable_assignment_patterns_format().unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );

    let format_version = group.checkpoint_format().to_owned();
    let next = NextHead {
        revision: "base".into(),
        format_version,
        consumer: vec![],
    };
    assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
}

fn check_reopened_base(store: &impl Store) {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, "43");
    let group = store.begin(Some(&head.revision)).unwrap();
    check_realm(store, group, PROFILE, 43);
}

fn check_realm(
    store: &impl Store,
    mut group: impl StoreGroup,
    profile: ScriptProfile,
    expected: u8,
) {
    let result = run_delivery(&mut group, 1, REALM_SOURCE, 100_000).unwrap();
    assert!(matches!(
        result,
        DeliveryProgress::Quiescent { fuel } if fuel.schedule == profile.schedule()
    ));
    let next = NextHead {
        revision: "realm".into(),
        format_version: group.checkpoint_format().into(),
        consumer: vec![],
    };
    assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
    let head = store.snapshot().unwrap().unwrap();
    let outputs = store.batch(&head, "realm").unwrap().unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].payload, [expected]);
}

fn check_consumer(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    let lineage = Lineage::new([43; 32]);
    initialize_consumer_for_profile(&mut group, lineage, PROFILE).unwrap();
    assert_eq!(group.checkpoint_format(), "43+consumer-invoke-1");
    create_regexp_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(SOURCE, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    let next = NextHead {
        revision: "consumer".into(),
        format_version: "43+consumer-invoke-1".into(),
        consumer: vec![],
    };
    assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
}

fn check_reopened_consumer(store: &impl Store) {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, "43+consumer-invoke-1");
    open_consumer(store, &head, Lineage::new([43; 32])).unwrap();
}

#[test]
fn memory_routes_both_formats_and_keeps_profile_42_isolated() {
    let base = MemoryStore::new();
    check_base(&base);
    check_reopened_base(&base);
    let consumer = MemoryStore::new();
    check_consumer(&consumer);
    check_reopened_consumer(&consumer);

    let prior = MemoryStore::new();
    let mut group = prior.begin(None).unwrap();
    create_assignment_patterns_compartment(&mut group, 1, &out()).unwrap();
    assert_eq!(group.checkpoint_format(), "42");
    let artifact = compile_artifact_for_profile(SOURCE, PROFILE).unwrap();
    assert!(matches!(
        install_for_profile(&mut group, 1, &artifact, PROFILE),
        Err(ProgramError::Wire(WireError::Incompatible))
    ));
    let realm = compile_artifact_for_profile(REALM_SOURCE, PREDECESSOR).unwrap();
    install_for_profile(&mut group, 1, &realm, PREDECESSOR).unwrap();
    check_realm(&prior, group, PREDECESSOR, 42);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_reopens_both_formats() {
    use pigiron::sqlite::SqliteStore;

    let file = cold::Fixture::new();
    check_base(&SqliteStore::open(file.path()).unwrap());
    check_reopened_base(&SqliteStore::open(file.path()).unwrap());

    let file = cold::Fixture::new();
    check_consumer(&SqliteStore::open(file.path()).unwrap());
    check_reopened_consumer(&SqliteStore::open(file.path()).unwrap());
}

#[test]
fn lookahead_tuple_is_selected_by_the_header_and_the_compartment_grant() {
    use pigiron::vm::create_regexp_lookahead_compartment;
    let next = ScriptProfile::RegExpLookahead44;
    let incumbent = compile_artifact_for_profile("1;", PROFILE).unwrap();
    let lookahead =
        compile_artifact_for_profile(r"function dormant() { return /(?=(a))\1/; }", next).unwrap();
    assert_eq!(
        &lookahead.bytes()[8..20],
        &[2, 0, 44, 0, 1, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(load_artifact(lookahead.bytes()).unwrap().profile(), next);
    let mut relabeled = lookahead.bytes().to_vec();
    relabeled[10] = 43;
    assert_eq!(
        load_artifact(&relabeled).unwrap_err(),
        WireError::Incompatible
    );
    for selected in [PROFILE, next] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        if selected == PROFILE {
            create_regexp_compartment(&mut group, 1, &[]).unwrap();
        } else {
            create_regexp_lookahead_compartment(&mut group, 1, &[]).unwrap();
        }
        let (wrong, right) = if selected == PROFILE {
            (&lookahead, &incumbent)
        } else {
            (&incumbent, &lookahead)
        };
        assert!(matches!(
            install_for_profile(&mut group, 1, wrong, selected),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));
        install_for_profile(&mut group, 1, right, selected).unwrap();
        if selected == PROFILE {
            assert_eq!(
                group.enable_regexp_lookahead_format().unwrap_err().kind,
                StoreErrorKind::UnsupportedFormat
            );
        } else {
            assert_eq!(
                group.enable_regexp_format().unwrap_err().kind,
                StoreErrorKind::UnsupportedFormat
            );
        }
    }
}
