#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{
        compile_artifact_for_profile, install_for_profile, ProgramError, ScriptProfile,
    },
    store::{
        Change, MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreErrorKind,
        StoreGroup, BINDINGS_FORMAT,
    },
    vm::{admit_guest_compartment, create_bindings_compartment, evaluate, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::Bindings;
const BUDGET: u64 = 20_000;

fn run(group: &mut impl StoreGroup, source: &str) -> Evaluation {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    evaluate(group, 1, source, BUDGET).unwrap().1.unwrap()
}

fn commit(group: impl StoreGroup, revision: &str) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: BINDINGS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

#[test]
fn host_admission_uses_a_genuine_own_data_reference_after_reopening() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    // A legacy numeric admission can predate the creation of its intended
    // compartment. A guest compartment with that number must not inherit it.
    let artifact = compile_artifact_for_profile("41 + 1;", PROFILE).unwrap();
    install_for_profile(&mut group, u64::MAX, &artifact, PROFILE).unwrap();
    assert!(matches!(
        run(
            &mut group,
            "var receiver = new Compartment(), sibling = new Compartment();
             var saved = receiver.globalThis.Compartment;
             var forged = Object.create(Compartment.prototype);
             var entered = 0;
             Object.defineProperty(globalThis, 'trap', {
                 get: function () { entered += 1; return receiver; }
             });
             var denied = false;
             try { receiver.evaluate('41 + 1;'); }
             catch (e) { denied = e instanceof SyntaxError; }
             denied;",
        ),
        Evaluation::Completed(Value::Bool(true))
    ));
    commit(group, "created");

    let mut group = store.begin(Some("created")).unwrap();
    for binding in ["forged", "trap", "absent"] {
        let error = admit_guest_compartment(&mut group, 1, binding, &artifact).unwrap_err();
        assert!(matches!(
            error,
            ProgramError::Store(error) if error.kind == StoreErrorKind::Conflict
        ));
    }
    assert!(matches!(
        install_for_profile(&mut group, u64::MAX, &artifact, PROFILE),
        Err(ProgramError::Store(error)) if error.kind == StoreErrorKind::Conflict
    ));
    admit_guest_compartment(&mut group, 1, "receiver", &artifact).unwrap();
    commit(group, "admitted");

    let mut group = store.begin(Some("admitted")).unwrap();
    assert!(matches!(
        run(
            &mut group,
            "var siblingDenied = false, fresh = new saved();
             try { sibling.evaluate('41 + 1;'); }
             catch (e) { siblingDenied = e instanceof SyntaxError; }
             receiver.evaluate('41 + 1;') === 42 && siblingDenied && entered === 0
                 && receiver.globalThis.Compartment === saved && Object.isFrozen(saved)
                 && fresh.globalThis.Compartment !== saved
                 && fresh.globalThis.Compartment.prototype === saved.prototype;",
        ),
        Evaluation::Completed(Value::Bool(true))
    ));
}

#[test]
fn administrative_admission_rejects_a_mismatched_receiver_index() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert!(matches!(
        run(&mut group, "var receiver = new Compartment(); true;"),
        Evaluation::Completed(Value::Bool(true))
    ));
    group
        .stage_group(&[Change::Delete(PointKey {
            space: Space::Root,
            key: [b"script-guest/".as_slice(), &u64::MAX.to_be_bytes()].concat(),
        })])
        .unwrap();
    let artifact = compile_artifact_for_profile("2;", PROFILE).unwrap();
    assert!(matches!(
        admit_guest_compartment(&mut group, 1, "receiver", &artifact),
        Err(ProgramError::Store(error)) if error.kind == StoreErrorKind::Corrupt
    ));
}

#[test]
fn guest_number_allocation_leaves_existing_high_host_identity_usable() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    create_bindings_compartment(&mut group, u64::MAX, &[]).unwrap();
    let source = "17;";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, u64::MAX, &artifact, PROFILE).unwrap();
    assert!(matches!(
        run(&mut group, "var receiver = new Compartment(); true;"),
        Evaluation::Completed(Value::Bool(true))
    ));
    admit_guest_compartment(&mut group, 1, "receiver", &artifact).unwrap();
    assert!(matches!(
        evaluate(&mut group, u64::MAX, source, BUDGET).unwrap().1,
        Some(Evaluation::Completed(Value::Number(17.0)))
    ));
    assert!(matches!(
        run(&mut group, "receiver.evaluate('17;');"),
        Evaluation::Completed(Value::Number(17.0))
    ));
}
