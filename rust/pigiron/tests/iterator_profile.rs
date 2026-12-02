#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{
        compile_artifact_for_profile, install_for_profile, load_artifact, ProgramError,
        ScriptProfile, WireError,
    },
    store::{MemoryStore, NextHead, Publication, Store, StoreErrorKind, StoreGroup},
    vm::{
        admit_guest_compartment, create_bindings_compartment, create_iterator_compartment,
        evaluate, Endowment, Evaluation,
    },
};

const BINDINGS: ScriptProfile = ScriptProfile::Bindings;
const ITERATORS: ScriptProfile = ScriptProfile::Iterators;

#[test]
fn artifact_profiles_require_exact_header_and_matching_checkpoint() {
    let source = "let x = 1; x++; x;";
    let bindings = compile_artifact_for_profile(source, BINDINGS).unwrap();
    let iterators = compile_artifact_for_profile(source, ITERATORS).unwrap();
    assert_eq!(
        &iterators.bytes()[8..20],
        &[1, 0, 6, 0, 1, 0, 0, 0, 63, 0, 0, 0]
    );
    assert_eq!(
        load_artifact(iterators.bytes()).unwrap().ops(),
        load_artifact(bindings.bytes()).unwrap().ops(),
    );
    let mut bad = iterators.bytes().to_vec();
    bad[16] = 31;
    assert!(matches!(load_artifact(&bad), Err(WireError::Incompatible)));

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_iterator_compartment(&mut group, 1, &[]).unwrap();
    assert!(matches!(
        install_for_profile(&mut group, 1, &bindings, ITERATORS),
        Err(ProgramError::Wire(WireError::Incompatible))
    ));
    assert!(matches!(
        install_for_profile(&mut group, 1, &iterators, BINDINGS),
        Err(ProgramError::Wire(WireError::Incompatible))
    ));
    install_for_profile(&mut group, 1, &iterators, ITERATORS).unwrap();
}

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, source: &str) {
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(group, 1, &artifact, profile).unwrap();
}

fn assert_true(group: &mut impl StoreGroup, source: &str) {
    let (_, completion) = evaluate(group, 1, source, 20_000).unwrap();
    assert!(
        matches!(completion, Some(Evaluation::Completed(Value::Bool(true)))),
        "{completion:?}"
    );
}

#[test]
fn earlier_bindings_keep_v1_globals_descriptors_and_endowment_names() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    let source = "typeof Iterator === 'undefined' && typeof Array.prototype.values === 'undefined'
        && typeof Promise.resolve === 'undefined';";
    install(&mut group, BINDINGS, source);
    assert_true(&mut group, source);
    create_bindings_compartment(
        &mut group,
        2,
        &[Endowment {
            name: "Iterator".into(),
            tag: 5,
        }],
    )
    .unwrap();
}

#[test]
fn iterator_profile_reopens_with_manifest_identity_and_guest_grants() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let error = create_iterator_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "Iterator".into(),
            tag: 5,
        }],
    )
    .unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Conflict);
    create_iterator_compartment(&mut group, 1, &[]).unwrap();

    let setup = "var child = new Compartment(); var saved = Array.prototype.values;
        saved === Array.prototype[Symbol.iterator] && child.globalThis.Iterator === Iterator;";
    let child = "typeof Promise.resolve === 'function';";
    let verify = "saved === Array.prototype.values && child.evaluate(\"typeof Promise.resolve === 'function';\");";
    install(&mut group, ITERATORS, setup);
    install(&mut group, ITERATORS, verify);
    assert_true(&mut group, setup);
    let incompatible = compile_artifact_for_profile(child, BINDINGS).unwrap();
    assert!(matches!(
        admit_guest_compartment(&mut group, 1, "child", &incompatible),
        Err(ProgramError::Wire(WireError::Incompatible))
    ));
    let artifact = compile_artifact_for_profile(child, ITERATORS).unwrap();
    admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "one".into(),
                format_version: "6".into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));

    let mut group = store.begin(Some("one")).unwrap();
    assert_eq!(group.checkpoint_format(), "6");
    assert_eq!(
        create_bindings_compartment(&mut group, 2, &[])
            .unwrap_err()
            .kind,
        StoreErrorKind::UnsupportedFormat
    );
    assert_true(&mut group, verify);
}

#[cfg(feature = "browser-cli")]
#[test]
fn logical_transfer_verifies_iterator_profile_and_guest_grants() {
    use pigiron::store::transfer::LogicalCheckpoint;
    use serde_json::json;

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_iterator_compartment(&mut group, 1, &[]).unwrap();
    let setup = "var child = new Compartment(); typeof child.globalThis.Iterator === 'function';";
    let verify = "child.evaluate('typeof Iterator === \"function\";');";
    install(&mut group, ITERATORS, setup);
    install(&mut group, ITERATORS, verify);
    assert_true(&mut group, setup);
    let artifact =
        compile_artifact_for_profile("typeof Iterator === \"function\";", ITERATORS).unwrap();
    admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "one".into(),
                format_version: "6".into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));

    let image = store.export_checkpoint("iterator").unwrap().to_json();
    let imported = LogicalCheckpoint::from_json(&image, "iterator").unwrap();
    let reopened = MemoryStore::from_checkpoint(imported);
    let mut group = reopened.begin(Some("one")).unwrap();
    assert_true(&mut group, verify);

    let mut mixed_history = image.clone();
    mixed_history["history"][0]["head"]["formatVersion"] = json!("5");
    assert!(LogicalCheckpoint::from_json(&mixed_history, "iterator").is_err());
    let mut wrong_profile = mixed_history;
    wrong_profile["head"]["formatVersion"] = json!("5");
    assert!(LogicalCheckpoint::from_json(&wrong_profile, "iterator").is_err());
    let mut wrong_grant = image;
    let points = wrong_grant["points"].as_array_mut().unwrap();
    let guest_grant = points
        .iter_mut()
        .find(|entry| {
            entry[0][0] == 3
                && entry[0][1].as_array().is_some_and(|key| {
                    key.iter()
                        .zip(b"admit-guest:")
                        .all(|(unit, expected)| unit.as_u64() == Some(u64::from(*expected)))
                        && key.len() == 52
                })
        })
        .unwrap();
    guest_grant[1] = json!([0]);
    assert!(LogicalCheckpoint::from_json(&wrong_grant, "iterator").is_err());
}
